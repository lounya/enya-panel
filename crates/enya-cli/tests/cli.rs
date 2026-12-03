use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use clap::Parser;
use enya_cli::{Cli, Command as CliCommand};
use enya_client::wire::{read_message, write_message};
use enya_client::{
    API_VERSION, ApiErrorCode, ApiErrorDetails, ApiRequest, ApiResponse, ApiValue,
    CapabilityActions, CapabilityValue, CapabilityView, ClientMessage, DeviceInfo, DeviceSelector,
    DeviceSummary, FactoryPresetDevice, FactoryPresetSummary, FactoryRestoreResult,
    LibraryImportResult, LibraryPreset, LibraryPresetSummary, PresetPushResult, ProfileSource,
    ServerMessage, StateIssue, StateIssueReason,
};
use enya_core::{
    Capability, CapabilityBinding, CapabilityId, CapabilityKind, CloneEqState, DeviceIdentity,
    DeviceState, DistState, EqState, GlobalSettings, MixerChannels, ParamPath, ProfileId,
    SafetyLevel, SoundConsoleState, StatePath, ToneNameState, ToneSetState, ToneState, ToolsState,
    VersionInfo, VisibleWhen, WirelessPairState,
};
use tempfile::TempDir;
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

fn enya(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_enya"))
        .args(args)
        .output()
        .expect("run enya")
}

fn enya_with_env(args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_enya"));
    command.args(args);
    for (key, value) in envs {
        command.env(key, value);
    }
    command.output().expect("run enya")
}

fn json_output(output: &Output) -> serde_json::Value {
    serde_json::from_slice(&output.stdout).expect("json stdout")
}

fn factory_restores(daemon: &FakeDaemon) -> Vec<(u8, u8)> {
    daemon
        .requests()
        .iter()
        .filter_map(|request| match request {
            ApiRequest::FactoryRestore { bank, preset, .. } => Some((*bank, *preset)),
            _ => None,
        })
        .collect()
}

fn summary() -> DeviceSummary {
    DeviceSummary {
        id: "mock-nexg-se".into(),
        name: Some("NEXG SE System".into()),
        rssi: Some(-50),
        supported: true,
    }
}

fn device_info() -> DeviceInfo {
    DeviceInfo {
        version: VersionInfo {
            device_name: "NEXG SE".into(),
            boot_version: "1.0.0".into(),
            app_version: "4.3.1".into(),
            device_version: "2.0.0".into(),
            run_mode: "normal".into(),
        },
        active_state: Some(1),
        identity: DeviceIdentity {
            device_level: 2,
            device_id: "0102030405060708".into(),
        },
        global: GlobalSettings {
            battery: 75,
            master_volume: 40,
            ..GlobalSettings::default()
        },
    }
}

fn tone_state() -> ToneState {
    ToneState {
        guitar_eq: Some(EqState {
            switch: 1,
            kind: 0,
            bands: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
            level: 60,
        }),
        dist: Some(DistState {
            switch: 1,
            level: 20,
            gain: 30,
            tone: 40,
            mix: 50,
        }),
        ..ToneState::default()
    }
}

fn tools_state() -> ToolsState {
    ToolsState {
        drum_follow: 1,
        drum_switch: 1,
        drum_style: 0,
        bpm: 80,
        loop_volume: 12,
        drum_volume: 14,
        ft_status: 0,
    }
}

fn clone_eq_state() -> CloneEqState {
    let mut freqs = [0u16; 20];
    let mut gains = [0u16; 20];
    for (index, freq) in freqs.iter_mut().enumerate() {
        *freq = 20 + index as u16 * 100;
    }
    for (index, gain) in gains.iter_mut().enumerate() {
        *gain = index as u16;
    }
    CloneEqState {
        switch: 1,
        kind: 0,
        freqs,
        gains,
    }
}

fn library_summary(index: u32) -> LibraryPresetSummary {
    LibraryPresetSummary {
        id: format!("id-{index}"),
        name: format!("Preset {index}"),
        source: None,
        captured_at: None,
        updated_at: "2026-11-29T12:00:00Z".into(),
    }
}

fn library_preset(id: &str) -> LibraryPreset {
    LibraryPreset {
        id: id.into(),
        name: "Solo".into(),
        tone: tone_state(),
        source: None,
        captured_at: None,
        created_at: "2026-11-29T12:00:00Z".into(),
        updated_at: "2026-11-29T12:00:00Z".into(),
    }
}

const FACTORY_NAMES: [[&str; 5]; 4] = [
    ["Dread", "Auditorium", "Jumbo", "Finger", "Jazz"],
    ["Solo", "Crunch", "Riff", "Country", "Endless"],
    ["R&B", "Depth", "Wah", "Breath", "Reverse"],
    ["Ambience", "Funk", "Photo", "Up Down", "Pad"],
];

fn factory_device() -> FactoryPresetDevice {
    FactoryPresetDevice {
        model: "ENYA_NEXG_SE".into(),
        firmware: "V0.0.5".into(),
        boot: "V1.0.0".into(),
        app: "V1.0.4".into(),
        captured_at: "2026-11-27T00:00:00Z".into(),
    }
}

fn factory_summaries() -> Vec<FactoryPresetSummary> {
    (0u8..=3)
        .flat_map(|bank| {
            (0u8..=4).map(move |preset| FactoryPresetSummary {
                bank,
                preset,
                name: FACTORY_NAMES[bank as usize][preset as usize].into(),
            })
        })
        .collect()
}

fn factory_name(bank: u8, preset: u8) -> String {
    FACTORY_NAMES[bank as usize][preset as usize].into()
}

fn factory_tone_set(bank: u8, preset: u8) -> ToneSetState {
    let mut presets = [0u8; 4];
    presets[bank as usize] = preset;
    ToneSetState { bank, presets }
}

fn factory_info() -> DeviceInfo {
    DeviceInfo {
        version: VersionInfo {
            device_name: "ENYA_NEXG_SE".into(),
            boot_version: "V1.0.0".into(),
            app_version: "V1.0.4".into(),
            device_version: "V0.0.5".into(),
            run_mode: "normal".into(),
        },
        active_state: Some(1),
        identity: DeviceIdentity {
            device_level: 2,
            device_id: "0102030405060708".into(),
        },
        global: GlobalSettings {
            battery: 75,
            master_volume: 40,
            ..GlobalSettings::default()
        },
    }
}

fn capability(id: &str, kind: CapabilityKind) -> CapabilityView {
    CapabilityView {
        capability: Capability {
            id: CapabilityId(id.into()),
            kind,
            label_key: format!("capability.{id}"),
            binding: CapabilityBinding::Scalar {
                state_path: StatePath(format!("{id}.value")),
                param: ParamPath(id.into()),
                set: None,
            },
            visible_when: VisibleWhen::Always,
            read_only: false,
            safety: SafetyLevel::StateChanging,
            default: None,
        },
        required_state_paths: Vec::new(),
        actions: CapabilityActions {
            set: None,
            select: None,
            rename: None,
        },
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum FactoryTestError {
    #[default]
    Slot,
    Timeout,
    TransferInProgress,
}

#[derive(Clone, Default)]
struct FakeControl {
    requests: Arc<Mutex<Vec<ApiRequest>>>,
    fail_rename: Arc<AtomicBool>,
    factory_fail_at: Arc<Mutex<Option<(u8, u8)>>>,
    factory_failure: Arc<Mutex<FactoryTestError>>,
    factory_identity: Arc<AtomicBool>,
    factory_unverified: Arc<AtomicBool>,
    factory_catalog_error: Arc<AtomicBool>,
}

struct FakeDaemon {
    socket: PathBuf,
    stop: Option<oneshot::Sender<()>>,
    task: JoinHandle<()>,
    control: FakeControl,
    _dir: TempDir,
}

impl FakeDaemon {
    fn start(dir: TempDir) -> Self {
        Self::start_with(dir, false)
    }

    fn start_with_rename_error(dir: TempDir) -> Self {
        Self::start_with(dir, true)
    }

    fn start_with(dir: TempDir, fail_rename: bool) -> Self {
        let socket = dir.path().join("enya.sock");
        let listener = UnixListener::bind(&socket).expect("bind fake socket");
        let (stop, mut stop_rx) = oneshot::channel();
        let socket_path = socket.clone();
        let control = FakeControl::default();
        control.fail_rename.store(fail_rename, Ordering::SeqCst);
        let task_control = control.clone();
        let task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut stop_rx => break,
                    accepted = listener.accept() => {
                        let Ok((stream, _)) = accepted else { break };
                        let control = task_control.clone();
                        tokio::spawn(serve(stream, socket_path.clone(), control));
                    }
                }
            }
        });
        Self {
            socket,
            stop: Some(stop),
            task,
            control,
            _dir: dir,
        }
    }

    fn requests(&self) -> Vec<ApiRequest> {
        self.control.requests.lock().unwrap().clone()
    }
}

impl Drop for FakeDaemon {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        self.task.abort();
    }
}

async fn serve(stream: UnixStream, socket: PathBuf, control: FakeControl) {
    let (mut reader, mut writer) = stream.into_split();
    loop {
        let message: ClientMessage = match read_message(&mut reader).await {
            Ok(message) => message,
            Err(_) => return,
        };
        let ClientMessage::Request {
            request_id,
            request,
        } = message;
        control.requests.lock().unwrap().push(request.clone());
        let shutdown = matches!(request, ApiRequest::Shutdown);
        let response = match request {
            ApiRequest::Hello { .. } => ApiResponse::Hello {
                version: API_VERSION,
                daemon_version: "test".into(),
            },
            ApiRequest::Status => ApiResponse::Status {
                pid: 4242,
                connected: false,
                device: None,
            },
            ApiRequest::Scan { .. } => ApiResponse::Devices {
                devices: vec![summary()],
            },
            ApiRequest::Connect { .. } => ApiResponse::Connected { device: summary() },
            ApiRequest::Info => ApiResponse::Info {
                info: if control.factory_identity.load(Ordering::SeqCst) {
                    factory_info()
                } else {
                    device_info()
                },
            },
            ApiRequest::Get { path, .. } => ApiResponse::Value {
                value: match path.as_str() {
                    "device.reset_status" => ApiValue::ResetStatus(1),
                    "device.wireless_pair" => ApiValue::WirelessPair(WirelessPairState {
                        fs_status: 2,
                        mic_status: 0,
                    }),
                    _ => ApiValue::SoundConsole(SoundConsoleState {
                        switch: 1,
                        kind: 2,
                        gt_in: 3,
                        channels: None,
                    }),
                },
            },
            ApiRequest::Capabilities => ApiResponse::Capabilities {
                profile_id: ProfileId("nexg2/0".into()),
                hardware_verified: !control.factory_unverified.load(Ordering::SeqCst),
                capabilities: vec![
                    capability("mixer.switch", CapabilityKind::Toggle),
                    capability(
                        "mixer.line_out",
                        CapabilityKind::Slider {
                            min: 0,
                            max: 100,
                            step: 1,
                            unit: None,
                        },
                    ),
                ],
            },
            ApiRequest::State => ApiResponse::State {
                state: DeviceState {
                    active_state: Some(1),
                    mixer: Some(SoundConsoleState {
                        switch: 1,
                        kind: 2,
                        gt_in: 3,
                        channels: Some(MixerChannels {
                            line_out: 50,
                            line_in: 60,
                            otg: 70,
                            mic: 80,
                            hp: 90,
                            bt: 40,
                            gt: 30,
                        }),
                    }),
                    ..DeviceState::default()
                },
                missing: Vec::new(),
            },
            ApiRequest::Tone => ApiResponse::Tone {
                tone: tone_state(),
                missing: vec![StateIssue {
                    paths: vec![StatePath("tone.fx".into())],
                    reason: StateIssueReason::Timeout,
                }],
            },
            ApiRequest::Tools => ApiResponse::Tools {
                tools: tools_state(),
                missing: Vec::new(),
            },
            ApiRequest::CloneEq => ApiResponse::CloneEq {
                clone_eq: clone_eq_state(),
                missing: Vec::new(),
            },
            ApiRequest::Presets => ApiResponse::Presets {
                names: vec![ToneNameState {
                    bank: 0,
                    preset: 0,
                    name: "Tone 0-0".into(),
                }],
            },
            ApiRequest::ToneScreen => ApiResponse::Error {
                code: ApiErrorCode::Unsupported,
                message: "tone_screen".into(),
                details: None,
            },
            ApiRequest::SetCapability { id, value, .. } => {
                if id.0 == "mixer.line_out" {
                    ApiResponse::Error {
                        code: ApiErrorCode::Unavailable,
                        message: "unavailable: effect_verified".into(),
                        details: None,
                    }
                } else {
                    ApiResponse::Value {
                        value: ApiValue::Capability(value),
                    }
                }
            }
            ApiRequest::PresetSelect { bank, .. } => ApiResponse::Value {
                value: ApiValue::ToneSet(ToneSetState {
                    bank,
                    presets: [1, 3, 3, 4],
                }),
            },
            ApiRequest::PresetRename {
                bank,
                preset,
                name,
                allow_destructive,
            } => {
                if !allow_destructive {
                    ApiResponse::Error {
                        code: ApiErrorCode::ConfirmationRequired,
                        message: "confirmation required".into(),
                        details: None,
                    }
                } else if control.fail_rename.load(Ordering::SeqCst) {
                    ApiResponse::Error {
                        code: ApiErrorCode::EffectNotApplied,
                        message: "effect not applied".into(),
                        details: Some(ApiErrorDetails::ToneName {
                            expected: ToneNameState { bank, preset, name },
                            actual: ToneNameState {
                                bank,
                                preset,
                                name: "Tone 0-0".into(),
                            },
                        }),
                    }
                } else {
                    ApiResponse::Value {
                        value: ApiValue::ToneName(ToneNameState { bank, preset, name }),
                    }
                }
            }
            ApiRequest::Shutdown => ApiResponse::Ok,
            ApiRequest::Disconnect => ApiResponse::Ok,
            ApiRequest::LibraryList { offset, limit } => {
                let total = 501u32;
                let start = offset.min(total);
                let end = offset.saturating_add(limit).min(total);
                let presets = (start..end).map(library_summary).collect();
                ApiResponse::LibraryList { presets, total }
            }
            ApiRequest::LibraryGet { id } if id == "missing" => ApiResponse::Error {
                code: ApiErrorCode::Library,
                message: "preset not found".into(),
                details: Some(ApiErrorDetails::Reason {
                    reason: "library.not_found".into(),
                }),
            },
            ApiRequest::LibraryGet { id } => ApiResponse::LibraryPreset {
                preset: library_preset(&id),
            },
            ApiRequest::LibraryRename { id, name } => {
                let mut summary = library_summary(0);
                summary.id = id;
                summary.name = name;
                ApiResponse::LibraryRename { preset: summary }
            }
            ApiRequest::LibraryCopy { id } => {
                let mut summary = library_summary(1);
                summary.id = format!("{id}-copy");
                ApiResponse::LibraryCopy { preset: summary }
            }
            ApiRequest::LibraryDelete {
                allow_destructive, ..
            } => {
                if allow_destructive {
                    ApiResponse::Ok
                } else {
                    ApiResponse::Error {
                        code: ApiErrorCode::ConfirmationRequired,
                        message: "confirmation required".into(),
                        details: None,
                    }
                }
            }
            ApiRequest::LibraryImport { .. } => ApiResponse::LibraryImport {
                result: LibraryImportResult {
                    imported: 2,
                    renamed: 1,
                },
            },
            ApiRequest::LibraryExport {
                path, overwrite, ..
            } => {
                if !overwrite && Path::new(&path).exists() {
                    ApiResponse::Error {
                        code: ApiErrorCode::Library,
                        message: "file exists".into(),
                        details: Some(ApiErrorDetails::Reason {
                            reason: "library.file_exists".into(),
                        }),
                    }
                } else {
                    ApiResponse::LibraryExport { exported: 1 }
                }
            }
            ApiRequest::LibraryCapabilities { .. } => ApiResponse::LibraryCapabilities {
                profile_id: ProfileId("nexg2/0".into()),
                hardware_verified: true,
                profile_source: ProfileSource::Default,
                capabilities: vec![],
                neutral_tone: tone_state(),
            },
            ApiRequest::LibraryCreate { name, tone } => {
                let mut preset = library_preset("id-create");
                preset.name = name;
                preset.tone = tone.unwrap_or_else(tone_state);
                ApiResponse::LibraryPreset { preset }
            }
            ApiRequest::LibraryUpdate { id, tone, .. } => {
                let mut preset = library_preset(&id);
                preset.tone = tone;
                ApiResponse::LibraryPreset { preset }
            }
            ApiRequest::PresetPull { .. } => ApiResponse::PresetPull {
                preset: library_preset("id-pull"),
            },
            ApiRequest::PresetPush {
                id,
                bank,
                preset,
                allow_destructive,
            } => {
                if !allow_destructive {
                    ApiResponse::Error {
                        code: ApiErrorCode::ConfirmationRequired,
                        message: "confirmation required".into(),
                        details: None,
                    }
                } else if id == "fail-push" {
                    ApiResponse::Error {
                        code: ApiErrorCode::EffectNotApplied,
                        message: "effect not applied".into(),
                        details: Some(ApiErrorDetails::ToneBlock {
                            block: "comp".into(),
                            reason: "mismatch".into(),
                        }),
                    }
                } else {
                    ApiResponse::PresetPush {
                        result: PresetPushResult {
                            bank,
                            preset,
                            name: "Solo".into(),
                            tone: tone_state(),
                        },
                    }
                }
            }
            ApiRequest::FactoryPresets => {
                if control.factory_catalog_error.load(Ordering::SeqCst) {
                    ApiResponse::Error {
                        code: ApiErrorCode::Unavailable,
                        message: "factory catalog unavailable".into(),
                        details: Some(ApiErrorDetails::Reason {
                            reason: "factory_catalog_invalid".into(),
                        }),
                    }
                } else {
                    ApiResponse::FactoryPresets {
                        device: factory_device(),
                        presets: factory_summaries(),
                        writes_verified: true,
                    }
                }
            }
            ApiRequest::FactoryRestore {
                bank,
                preset,
                allow_destructive,
            } => {
                let fail_at = *control.factory_fail_at.lock().unwrap();
                let failure = *control.factory_failure.lock().unwrap();
                if !allow_destructive {
                    ApiResponse::Error {
                        code: ApiErrorCode::ConfirmationRequired,
                        message: "confirmation required".into(),
                        details: None,
                    }
                } else if fail_at == Some((bank, preset)) {
                    match failure {
                        FactoryTestError::Slot => ApiResponse::Error {
                            code: ApiErrorCode::Internal,
                            message: "slot write failed".into(),
                            details: None,
                        },
                        FactoryTestError::Timeout => ApiResponse::Error {
                            code: ApiErrorCode::Timeout,
                            message: "request timed out".into(),
                            details: None,
                        },
                        FactoryTestError::TransferInProgress => ApiResponse::Error {
                            code: ApiErrorCode::Library,
                            message: "transfer in progress".into(),
                            details: Some(ApiErrorDetails::Reason {
                                reason: "library.transfer_in_progress".into(),
                            }),
                        },
                    }
                } else {
                    ApiResponse::FactoryRestore {
                        result: FactoryRestoreResult {
                            bank,
                            preset,
                            name: factory_name(bank, preset),
                            tone: tone_state(),
                            tone_set: factory_tone_set(bank, preset),
                        },
                    }
                }
            }
        };
        let message = ServerMessage::Response {
            request_id,
            response,
        };
        if write_message(&mut writer, &message).await.is_err() {
            return;
        }
        if shutdown {
            let _ = std::fs::remove_file(&socket);
            return;
        }
    }
}

#[test]
fn parses_state_presets_and_capabilities() {
    assert!(matches!(
        Cli::try_parse_from(["enya", "state"]).unwrap().command,
        CliCommand::State
    ));
    assert!(matches!(
        Cli::try_parse_from(["enya", "presets"]).unwrap().command,
        CliCommand::Presets { .. }
    ));
    assert!(matches!(
        Cli::try_parse_from(["enya", "capabilities"])
            .unwrap()
            .command,
        CliCommand::Capabilities
    ));
}

#[test]
fn parses_set_and_preset_commands() {
    let set = Cli::try_parse_from(["enya", "set", "mixer.line_out", "51"]).unwrap();
    assert!(matches!(set.command, CliCommand::Set { .. }));
    let select =
        Cli::try_parse_from(["enya", "preset", "select", "--bank", "1", "--preset", "3"]).unwrap();
    assert!(matches!(select.command, CliCommand::Preset { .. }));
    let rename = Cli::try_parse_from([
        "enya",
        "preset",
        "rename",
        "--bank",
        "0",
        "--preset",
        "0",
        "--name",
        "Clean",
        "--allow-destructive",
    ])
    .unwrap();
    assert!(matches!(rename.command, CliCommand::Preset { .. }));
}

#[test]
fn parses_stage3_commands() {
    assert!(Cli::try_parse_from(["enya", "tone"]).is_ok());
    assert!(Cli::try_parse_from(["enya", "tools"]).is_ok());
    assert!(Cli::try_parse_from(["enya", "clone-eq"]).is_ok());
}

#[test]
fn usage_error_exits_2() {
    let output = enya(&["get"]);
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn status_without_daemon_exits_3() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("missing.sock");
    let output = enya(&[
        "--socket-path",
        socket.to_str().unwrap(),
        "daemon",
        "status",
    ]);
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "not running"
    );
}

#[test]
fn stop_without_daemon_exits_0() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("missing.sock");
    let output = enya(&["--socket-path", socket.to_str().unwrap(), "daemon", "stop"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "not running"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn status_running_exits_0() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let output = enya(&[
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "daemon",
        "status",
    ]);
    assert_eq!(output.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&output.stdout).contains("running at"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn start_reports_already_running() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let output = enya(&[
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "daemon",
        "start",
    ]);
    assert_eq!(output.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&output.stdout).contains("already running at"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn scan_json_is_valid() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let output = enya(&[
        "--json",
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "scan",
    ]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(parsed["type"], "devices");
    let devices = parsed["data"]["devices"].as_array().unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0]["name"], "NEXG SE System");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn info_and_get_with_fake_daemon() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let socket = daemon.socket.to_str().unwrap();

    let output = enya(&["--json", "--socket-path", socket, "info"]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(parsed["data"]["info"]["global"]["battery"], 75);

    let output = enya(&["--json", "--socket-path", socket, "get", "mixer.console"]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(parsed["data"]["value"]["type"], "sound_console");

    let output = enya(&["--socket-path", socket, "get", "mixer.console"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("channels: short"),
        "a short mixer read must be shown, not fabricated"
    );

    let output = enya(&[
        "--json",
        "--socket-path",
        socket,
        "get",
        "device.reset_status",
    ]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(parsed["data"]["value"]["type"], "reset_status");

    let output = enya(&[
        "--json",
        "--socket-path",
        socket,
        "get",
        "device.wireless_pair",
    ]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(parsed["data"]["value"]["type"], "wireless_pair");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn state_and_capabilities_json() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let socket = daemon.socket.to_str().unwrap();

    let output = enya(&["--json", "--socket-path", socket, "state"]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(parsed["type"], "state");
    assert_eq!(parsed["data"]["state"]["active_state"], 1);
    assert_eq!(parsed["data"]["missing"].as_array().unwrap().len(), 0);

    let output = enya(&["--json", "--socket-path", socket, "capabilities"]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(parsed["type"], "capabilities");
    assert_eq!(parsed["data"]["hardware_verified"], true);
    assert_eq!(
        parsed["data"]["capabilities"][0]["capability"]["id"],
        "mixer.switch"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn set_toggle_sends_a_boolean() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let output = enya(&[
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "set",
        "mixer.switch",
        "on",
    ]);
    assert_eq!(output.status.code(), Some(0));
    assert!(
        daemon.requests().iter().any(|request| matches!(
            request,
            ApiRequest::SetCapability {
                id,
                value: CapabilityValue::Boolean(true),
                allow_destructive: false,
            } if id.0 == "mixer.switch"
        )),
        "the CLI must send a boolean for a toggle"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disabled_capability_surfaces_the_service_error() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let output = enya(&[
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "set",
        "mixer.line_out",
        "51",
    ]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("effect_verified"), "{stderr}");
    assert!(
        !String::from_utf8_lossy(&output.stdout).contains("value:"),
        "a disabled capability must not print a fake success"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn preset_rename_prints_the_value_envelope() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let output = enya(&[
        "--json",
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "preset",
        "rename",
        "--bank",
        "0",
        "--preset",
        "0",
        "--name",
        "Clean Tone",
        "--allow-destructive",
    ]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(parsed["type"], "value");
    assert_eq!(parsed["data"]["value"]["type"], "tone_name");
    assert_eq!(parsed["data"]["value"]["data"]["name"], "Clean Tone");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn preset_rename_error_prints_expected_and_actual() {
    let daemon = FakeDaemon::start_with_rename_error(tempfile::tempdir().unwrap());
    let output = enya(&[
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "preset",
        "rename",
        "--bank",
        "0",
        "--preset",
        "0",
        "--name",
        "Clean Tone",
        "--allow-destructive",
    ]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Clean Tone"), "{stderr}");
    assert!(stderr.contains("Tone 0-0"), "{stderr}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn preset_rename_without_confirmation_exits_1() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let output = enya(&[
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "preset",
        "rename",
        "--bank",
        "0",
        "--preset",
        "0",
        "--name",
        "Clean Tone",
    ]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("confirmation required"), "{stderr}");
    assert!(
        daemon.requests().iter().any(|request| matches!(
            request,
            ApiRequest::PresetRename {
                allow_destructive: false,
                ..
            }
        )),
        "the CLI must forward allow_destructive: false when the flag is absent"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tone_prints_plain_fields_and_missing() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let output = enya(&["--socket-path", daemon.socket.to_str().unwrap(), "tone"]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("tone.guitar_eq.switch 1"), "{stdout}");
    assert!(stdout.contains("tone.guitar_eq.level 60"), "{stdout}");
    assert!(stdout.contains("tone.dist.gain 30"), "{stdout}");
    assert!(stdout.contains("missing: tone.fx (Timeout)"), "{stdout}");
    assert!(
        daemon.requests().contains(&ApiRequest::Tone),
        "the CLI must request the tone snapshot"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tools_prints_the_ui_bpm() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let output = enya(&["--socket-path", daemon.socket.to_str().unwrap(), "tools"]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("tools.bpm 80 (120 BPM)"), "{stdout}");
    assert!(stdout.contains("tools.drum_style 0"), "{stdout}");
    assert!(
        daemon.requests().contains(&ApiRequest::Tools),
        "the CLI must request the tools snapshot"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn clone_eq_prints_twenty_pairs() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let output = enya(&["--socket-path", daemon.socket.to_str().unwrap(), "clone-eq"]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("clone_eq.switch 1"), "{stdout}");
    assert!(stdout.contains("20: 0"), "{stdout}");
    assert!(stdout.contains("1920: 19"), "{stdout}");
    let pairs = stdout
        .lines()
        .filter(|line| !line.starts_with("clone_eq.") && !line.starts_with("missing:"))
        .count();
    assert_eq!(pairs, 20, "{stdout}");
    assert!(
        daemon.requests().contains(&ApiRequest::CloneEq),
        "the CLI must request the clone eq snapshot"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tone_tools_and_clone_eq_json() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let socket = daemon.socket.to_str().unwrap();

    let output = enya(&["--json", "--socket-path", socket, "tone"]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(parsed["type"], "tone");
    assert_eq!(parsed["data"]["tone"]["guitar_eq"]["level"], 60);
    assert_eq!(parsed["data"]["missing"][0]["paths"][0], "tone.fx");
    assert_eq!(parsed["data"]["missing"][0]["reason"], "timeout");

    let output = enya(&["--json", "--socket-path", socket, "tools"]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(parsed["type"], "tools");
    assert_eq!(parsed["data"]["tools"]["bpm"], 80);
    assert_eq!(parsed["data"]["tools"]["ft_status"], 0);

    let output = enya(&["--json", "--socket-path", socket, "clone-eq"]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(parsed["type"], "clone_eq");
    assert_eq!(parsed["data"]["clone_eq"]["freqs"][19], 1920);
    assert_eq!(parsed["data"]["clone_eq"]["gains"][19], 19);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stop_stops_fake_daemon() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let output = enya(&[
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "daemon",
        "stop",
    ]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "stopped");
    assert!(!daemon.socket.exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn library_list_pages_until_total() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let output = enya(&[
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "--json",
        "library",
        "list",
    ]);
    assert_eq!(output.status.code(), Some(0));
    let response: ApiResponse = serde_json::from_slice(&output.stdout).unwrap();
    match response {
        ApiResponse::LibraryList { presets, total } => {
            assert_eq!(total, 501);
            assert_eq!(presets.len(), 501);
        }
        other => panic!("unexpected response: {other:?}"),
    }
    let requests = daemon.requests();
    let offsets: Vec<u32> = requests
        .iter()
        .filter_map(|request| match request {
            ApiRequest::LibraryList { offset, limit } => {
                assert_eq!(*limit, 500);
                Some(*offset)
            }
            _ => None,
        })
        .collect();
    assert_eq!(offsets, vec![0, 500]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn library_list_with_limit_makes_one_request() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let output = enya(&[
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "library",
        "list",
        "--offset",
        "10",
        "--limit",
        "25",
    ]);
    assert_eq!(output.status.code(), Some(0));
    let requests = daemon.requests();
    assert!(requests.iter().any(|request| matches!(
        request,
        ApiRequest::LibraryList {
            offset: 10,
            limit: 25
        }
    )));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn library_get_rename_copy_and_delete_round_trip() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let socket = daemon.socket.to_str().unwrap();

    let get = enya(&["--socket-path", socket, "library", "get", "id-1"]);
    assert_eq!(get.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&get.stdout);
    assert!(stdout.contains("name: Solo"), "{stdout}");

    let rename = enya(&["--socket-path", socket, "library", "rename", "id-1", "Lead"]);
    assert_eq!(rename.status.code(), Some(0));

    let copy = enya(&["--socket-path", socket, "library", "copy", "id-1"]);
    assert_eq!(copy.status.code(), Some(0));

    let delete = enya(&[
        "--socket-path",
        socket,
        "library",
        "delete",
        "id-1",
        "--allow-destructive",
    ]);
    assert_eq!(delete.status.code(), Some(0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn library_delete_without_confirmation_exits_1() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let output = enya(&[
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "library",
        "delete",
        "id-1",
    ]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("confirmation required"), "{stderr}");
    assert!(daemon.requests().iter().any(|request| matches!(
        request,
        ApiRequest::LibraryDelete {
            allow_destructive: false,
            ..
        }
    )));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn library_import_sends_an_absolute_path() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let output = enya(&[
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "library",
        "import",
        "relative.json",
    ]);
    assert_eq!(output.status.code(), Some(0));
    let requests = daemon.requests();
    let path = requests
        .iter()
        .find_map(|request| match request {
            ApiRequest::LibraryImport { path } => Some(path.clone()),
            _ => None,
        })
        .expect("import request");
    assert!(Path::new(&path).is_absolute(), "{path}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn library_export_passes_overwrite_from_the_force_flag() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("out.json");
    std::fs::write(&target, "{}").unwrap();
    let socket = daemon.socket.to_str().unwrap();
    let target = target.to_str().unwrap();

    let refused = enya(&["--socket-path", socket, "library", "export", target]);
    assert_eq!(refused.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(stderr.contains("library.file_exists"), "{stderr}");

    let forced = enya(&[
        "--socket-path",
        socket,
        "library",
        "export",
        target,
        "--force",
    ]);
    assert_eq!(forced.status.code(), Some(0));
    assert!(
        daemon.requests().iter().any(|request| matches!(
            request,
            ApiRequest::LibraryExport {
                overwrite: true,
                ..
            }
        )),
        "the force flag must set overwrite"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn library_export_creates_a_missing_file_without_force() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("new.json");
    let output = enya(&[
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "library",
        "export",
        target.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(0));
    assert!(
        daemon.requests().iter().any(|request| matches!(
            request,
            ApiRequest::LibraryExport {
                overwrite: false,
                ..
            }
        )),
        "a missing file must not require --force"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn library_import_keeps_a_symlink_path_for_the_daemon_to_reject() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real.json");
    std::fs::write(&real, "{}").unwrap();
    let link = dir.path().join("link.json");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let output = enya(&[
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "library",
        "import",
        link.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(0));
    let sent = daemon
        .requests()
        .iter()
        .find_map(|request| match request {
            ApiRequest::LibraryImport { path } => Some(path.clone()),
            _ => None,
        })
        .expect("import request");
    assert_eq!(sent, link.to_str().unwrap());
    assert_ne!(
        sent,
        real.to_str().unwrap(),
        "the CLI must not canonicalize"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn preset_pull_warns_about_the_slot_switch() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let output = enya(&[
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "preset",
        "pull",
        "--bank",
        "1",
        "--preset",
        "0",
    ]);
    assert_eq!(output.status.code(), Some(0));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("switch"), "{stderr}");
    assert!(
        daemon
            .requests()
            .iter()
            .any(|request| matches!(request, ApiRequest::PresetPull { bank: 1, preset: 0 }))
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn preset_push_requires_confirmation_and_names_the_failed_block() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let socket = daemon.socket.to_str().unwrap();

    let refused = enya(&[
        "--socket-path",
        socket,
        "preset",
        "push",
        "--id",
        "id-1",
        "--bank",
        "1",
        "--preset",
        "2",
    ]);
    assert_eq!(refused.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(stderr.contains("confirmation required"), "{stderr}");

    let failed = enya(&[
        "--socket-path",
        socket,
        "preset",
        "push",
        "--id",
        "fail-push",
        "--bank",
        "1",
        "--preset",
        "2",
        "--allow-destructive",
    ]);
    assert_eq!(failed.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&failed.stderr);
    assert!(stderr.contains("comp"), "{stderr}");
    assert!(stderr.contains("mismatch"), "{stderr}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn library_reason_error_prints_the_code_and_reason() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let output = enya(&[
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "library",
        "get",
        "missing",
    ]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("library"), "{stderr}");
    assert!(stderr.contains("library.not_found"), "{stderr}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn library_create_and_update_round_trip() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let socket = daemon.socket.to_str().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let tone_path = dir.path().join("tone.json");
    std::fs::write(&tone_path, serde_json::to_string(&tone_state()).unwrap()).unwrap();

    let create = enya(&[
        "--socket-path",
        socket,
        "--json",
        "library",
        "create",
        "--name",
        "New",
        "--tone",
        tone_path.to_str().unwrap(),
    ]);
    assert_eq!(create.status.code(), Some(0));
    let response: ApiResponse = serde_json::from_slice(&create.stdout).unwrap();
    assert!(matches!(response, ApiResponse::LibraryPreset { .. }));

    let update = enya(&[
        "--socket-path",
        socket,
        "--json",
        "library",
        "update",
        "id-1",
        "--tone",
        tone_path.to_str().unwrap(),
        "--expected-updated-at",
        "2026-11-29T12:00:00Z",
    ]);
    assert_eq!(update.status.code(), Some(0));

    let requests = daemon.requests();
    assert!(requests.iter().any(|request| matches!(
        request,
        ApiRequest::LibraryCreate { name, tone: Some(_) } if name == "New"
    )));
    assert!(requests.iter().any(|request| matches!(
        request,
        ApiRequest::LibraryUpdate {
            id,
            expected_updated_at: Some(timestamp),
            ..
        } if id == "id-1" && timestamp == "2026-11-29T12:00:00Z"
    )));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn device_selector_reaches_tone_and_presets() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let socket = daemon.socket.to_str().unwrap();
    let output = enya(&["--json", "--socket-path", socket, "tone", "--device", "abc"]);
    assert_eq!(output.status.code(), Some(0));
    let output = enya(&[
        "--json",
        "--socket-path",
        socket,
        "presets",
        "--device",
        "abc",
    ]);
    assert_eq!(output.status.code(), Some(0));
    let connected = daemon
        .requests()
        .iter()
        .filter(|request| {
            matches!(
                request,
                ApiRequest::Connect {
                    selector: DeviceSelector::Id { id }
                } if id == "abc"
            )
        })
        .count();
    assert_eq!(connected, 2, "both commands must connect by device id");

    let requests = daemon.requests();
    let snapshots: Vec<usize> = requests
        .iter()
        .enumerate()
        .filter(|(_, request)| matches!(request, ApiRequest::Tone | ApiRequest::Presets))
        .map(|(index, _)| index)
        .collect();
    assert_eq!(snapshots.len(), 2);
    for index in snapshots {
        assert!(
            requests[..index].iter().any(|request| matches!(
                request,
                ApiRequest::Connect {
                    selector: DeviceSelector::Id { id }
                } if id == "abc"
            )),
            "the device connect must arrive before the snapshot request"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn factory_list_does_not_connect() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let output = enya(&[
        "--json",
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "factory",
        "list",
    ]);
    assert_eq!(output.status.code(), Some(0));
    let parsed = json_output(&output);
    assert_eq!(parsed["presets"].as_array().unwrap().len(), 20);
    assert_eq!(parsed["writes_verified"], true);
    let requests = daemon.requests();
    assert!(requests.contains(&ApiRequest::FactoryPresets));
    assert!(
        !requests
            .iter()
            .any(|request| matches!(request, ApiRequest::Connect { .. })),
        "factory list must not connect to the guitar"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn factory_restore_requires_confirmation() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let output = enya(&[
        "--json",
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "factory",
        "restore",
        "--bank",
        "1",
    ]);
    assert_eq!(output.status.code(), Some(1));
    let parsed = json_output(&output);
    assert_eq!(parsed["restored"].as_array().unwrap().len(), 0);
    assert_eq!(parsed["failed"]["stage"], "preflight");
    assert!(parsed["failed"]["bank"].is_null());
    assert!(parsed["failed"]["preset"].is_null());
    assert!(
        parsed["failed"]["error"]
            .as_str()
            .unwrap()
            .contains("--allow-destructive")
    );
    assert!(
        daemon.requests().is_empty(),
        "confirmation must be refused before connecting"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn factory_restore_bank_restores_five_in_order() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    daemon
        .control
        .factory_identity
        .store(true, Ordering::SeqCst);
    let output = enya(&[
        "--json",
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "factory",
        "restore",
        "--bank",
        "1",
        "--allow-destructive",
    ]);
    assert_eq!(output.status.code(), Some(0));
    let parsed = json_output(&output);
    let restored = parsed["restored"].as_array().unwrap();
    assert_eq!(restored.len(), 5);
    let slots: Vec<(u8, u8)> = restored
        .iter()
        .map(|result| {
            (
                result["bank"].as_u64().unwrap() as u8,
                result["preset"].as_u64().unwrap() as u8,
            )
        })
        .collect();
    assert_eq!(slots, vec![(1, 0), (1, 1), (1, 2), (1, 3), (1, 4)]);
    assert_eq!(restored[0]["name"], "Solo");
    assert_eq!(restored[4]["name"], "Endless");
    assert_eq!(restored[4]["tone_set"]["bank"], 1);
    assert_eq!(restored[4]["tone_set"]["presets"][1], 4);
    assert!(parsed["failed"].is_null());

    let requests = daemon.requests();
    let first_restore = requests
        .iter()
        .position(|request| matches!(request, ApiRequest::FactoryRestore { .. }))
        .expect("a restore request");
    for expected in [
        ApiRequest::FactoryPresets,
        ApiRequest::Capabilities,
        ApiRequest::Info,
    ] {
        let position = requests
            .iter()
            .position(|request| request == &expected)
            .expect("preflight request");
        assert!(
            position < first_restore,
            "preflight must complete before the first restore"
        );
    }
    assert_eq!(factory_restores(&daemon), slots);

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("restoring 1/5: Solo (2:1)"), "{stderr}");
    assert!(stderr.contains("restoring 5/5: Endless (2:5)"), "{stderr}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn factory_restore_all_restores_twenty_in_order() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    daemon
        .control
        .factory_identity
        .store(true, Ordering::SeqCst);
    let output = enya(&[
        "--json",
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "factory",
        "restore",
        "--all",
        "--allow-destructive",
    ]);
    assert_eq!(output.status.code(), Some(0));
    let parsed = json_output(&output);
    let restored = parsed["restored"].as_array().unwrap();
    assert_eq!(restored.len(), 20);
    let expected: Vec<(u8, u8)> = (0u8..=3)
        .flat_map(|bank| (0u8..=4).map(move |preset| (bank, preset)))
        .collect();
    assert_eq!(factory_restores(&daemon), expected);
    assert_eq!(restored[0]["name"], "Dread");
    assert_eq!(restored[19]["name"], "Pad");
    assert!(parsed["failed"].is_null());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn factory_restore_stops_on_error_and_prints_slot() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    daemon
        .control
        .factory_identity
        .store(true, Ordering::SeqCst);
    *daemon.control.factory_fail_at.lock().unwrap() = Some((1, 2));
    let output = enya(&[
        "--json",
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "factory",
        "restore",
        "--bank",
        "1",
        "--allow-destructive",
    ]);
    assert_eq!(output.status.code(), Some(1));
    let parsed = json_output(&output);
    assert_eq!(parsed["restored"].as_array().unwrap().len(), 2);
    assert_eq!(parsed["failed"]["stage"], "slot");
    assert_eq!(parsed["failed"]["bank"], 1);
    assert_eq!(parsed["failed"]["preset"], 2);
    assert!(
        parsed["failed"]["error"]
            .as_str()
            .unwrap()
            .contains("slot write failed")
    );
    assert_eq!(
        factory_restores(&daemon),
        vec![(1, 0), (1, 1), (1, 2)],
        "the batch must stop at the failed slot without retrying"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("restoring 3/5"), "{stderr}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn factory_restore_stops_on_timeout_error_and_does_not_retry() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    daemon
        .control
        .factory_identity
        .store(true, Ordering::SeqCst);
    *daemon.control.factory_fail_at.lock().unwrap() = Some((0, 0));
    *daemon.control.factory_failure.lock().unwrap() = FactoryTestError::Timeout;
    let output = enya(&[
        "--json",
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "factory",
        "restore",
        "--bank",
        "0",
        "--allow-destructive",
    ]);
    assert_eq!(output.status.code(), Some(1));
    let parsed = json_output(&output);
    assert_eq!(parsed["failed"]["stage"], "slot");
    assert_eq!(parsed["failed"]["bank"], 0);
    assert_eq!(parsed["failed"]["preset"], 0);
    assert!(
        parsed["failed"]["error"]
            .as_str()
            .unwrap()
            .contains("may still be writing this slot")
    );
    assert_eq!(
        factory_restores(&daemon),
        vec![(0, 0)],
        "a timeout must not be retried"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn factory_restore_stops_on_transfer_in_progress() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    daemon
        .control
        .factory_identity
        .store(true, Ordering::SeqCst);
    *daemon.control.factory_fail_at.lock().unwrap() = Some((0, 0));
    *daemon.control.factory_failure.lock().unwrap() = FactoryTestError::TransferInProgress;
    let output = enya(&[
        "--json",
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "factory",
        "restore",
        "--bank",
        "0",
        "--allow-destructive",
    ]);
    assert_eq!(output.status.code(), Some(1));
    let parsed = json_output(&output);
    assert_eq!(parsed["failed"]["stage"], "slot");
    assert_eq!(parsed["failed"]["bank"], 0);
    assert_eq!(parsed["failed"]["preset"], 0);
    assert!(
        parsed["failed"]["error"]
            .as_str()
            .unwrap()
            .contains("still writing the previous slot")
    );
    assert_eq!(
        factory_restores(&daemon),
        vec![(0, 0)],
        "transfer_in_progress must not be retried"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn factory_restore_preflight_error_has_null_slot() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("enya.sock");
    let missing_daemon = dir.path().join("missing-enya-daemon");
    let output = enya_with_env(
        &[
            "--json",
            "--socket-path",
            socket.to_str().unwrap(),
            "factory",
            "restore",
            "--bank",
            "0",
            "--allow-destructive",
        ],
        &[
            ("ENYA_DAEMON_PATH", missing_daemon.to_str().unwrap()),
            ("XDG_RUNTIME_DIR", dir.path().to_str().unwrap()),
        ],
    );
    assert_eq!(output.status.code(), Some(3));
    let parsed = json_output(&output);
    assert_eq!(parsed["failed"]["stage"], "preflight");
    assert!(parsed["failed"]["bank"].is_null());
    assert!(parsed["failed"]["preset"].is_null());
    assert_eq!(parsed["restored"].as_array().unwrap().len(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn factory_restore_list_failure_is_preflight() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    daemon
        .control
        .factory_catalog_error
        .store(true, Ordering::SeqCst);
    let output = enya(&[
        "--json",
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "factory",
        "restore",
        "--all",
        "--allow-destructive",
    ]);
    assert_eq!(output.status.code(), Some(1));
    let parsed = json_output(&output);
    assert_eq!(parsed["failed"]["stage"], "preflight");
    assert!(parsed["failed"]["bank"].is_null());
    assert!(parsed["failed"]["preset"].is_null());
    assert_eq!(parsed["restored"].as_array().unwrap().len(), 0);
    assert!(
        factory_restores(&daemon).is_empty(),
        "a catalog failure must stop before any slot"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn factory_restore_profile_or_device_mismatch_is_preflight() {
    let unverified = FakeDaemon::start(tempfile::tempdir().unwrap());
    unverified
        .control
        .factory_identity
        .store(true, Ordering::SeqCst);
    unverified
        .control
        .factory_unverified
        .store(true, Ordering::SeqCst);
    let output = enya(&[
        "--json",
        "--socket-path",
        unverified.socket.to_str().unwrap(),
        "factory",
        "restore",
        "--bank",
        "0",
        "--allow-destructive",
    ]);
    assert_eq!(output.status.code(), Some(1));
    let parsed = json_output(&output);
    assert_eq!(parsed["failed"]["stage"], "preflight");
    assert!(parsed["failed"]["bank"].is_null());
    assert!(parsed["failed"]["preset"].is_null());
    assert!(
        parsed["failed"]["error"]
            .as_str()
            .unwrap()
            .contains("hardware")
    );

    let mismatch = FakeDaemon::start(tempfile::tempdir().unwrap());
    let output = enya(&[
        "--json",
        "--socket-path",
        mismatch.socket.to_str().unwrap(),
        "factory",
        "restore",
        "--bank",
        "0",
        "--allow-destructive",
    ]);
    assert_eq!(output.status.code(), Some(1));
    let parsed = json_output(&output);
    assert_eq!(parsed["failed"]["stage"], "preflight");
    assert!(parsed["failed"]["bank"].is_null());
    assert!(parsed["failed"]["preset"].is_null());
    assert!(
        parsed["failed"]["error"]
            .as_str()
            .unwrap()
            .contains("match")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn factory_restore_propagates_device_selector() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    daemon
        .control
        .factory_identity
        .store(true, Ordering::SeqCst);
    let output = enya(&[
        "--json",
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "factory",
        "restore",
        "--bank",
        "0",
        "--preset",
        "0",
        "--allow-destructive",
        "--ble-name",
        "NEXG SE System",
    ]);
    assert_eq!(output.status.code(), Some(0));
    assert!(
        daemon.requests().iter().any(|request| matches!(
            request,
            ApiRequest::Connect {
                selector: DeviceSelector::BleName { name }
            } if name == "NEXG SE System"
        )),
        "the CLI must connect with the requested BLE name"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn factory_list_json_has_device_presets_and_writes_verified() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let output = enya(&[
        "--json",
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "factory",
        "list",
    ]);
    assert_eq!(output.status.code(), Some(0));
    let parsed = json_output(&output);
    assert!(parsed.get("type").is_none(), "the list is a plain object");
    assert_eq!(parsed["device"]["model"], "ENYA_NEXG_SE");
    assert_eq!(parsed["device"]["firmware"], "V0.0.5");
    assert_eq!(parsed["writes_verified"], true);
    let presets = parsed["presets"].as_array().unwrap();
    assert_eq!(presets.len(), 20);
    assert_eq!(presets[0]["bank"], 0);
    assert_eq!(presets[0]["preset"], 0);
    assert_eq!(presets[0]["name"], "Dread");
    assert_eq!(presets[19]["bank"], 3);
    assert_eq!(presets[19]["preset"], 4);
    assert_eq!(presets[19]["name"], "Pad");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn factory_list_human_uses_one_based_slots() {
    let daemon = FakeDaemon::start(tempfile::tempdir().unwrap());
    let output = enya(&[
        "--socket-path",
        daemon.socket.to_str().unwrap(),
        "factory",
        "list",
    ]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("bank 1 preset 1: Dread"), "{stdout}");
    assert!(stdout.contains("bank 4 preset 5: Pad"), "{stdout}");
    assert!(!stdout.contains("bank 0 preset 0"), "{stdout}");
}
