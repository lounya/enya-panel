use std::path::PathBuf;
use std::process::{Command, Output};

use enya_client::wire::{read_message, write_message};
use enya_client::{
    API_VERSION, ApiErrorCode, ApiRequest, ApiResponse, ApiValue, ClientMessage, DeviceInfo,
    DeviceSummary, ServerMessage,
};
use enya_core::{DeviceIdentity, GlobalSettings, SoundConsoleState, VersionInfo};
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

struct FakeDaemon {
    socket: PathBuf,
    stop: Option<oneshot::Sender<()>>,
    task: JoinHandle<()>,
    _dir: TempDir,
}

impl FakeDaemon {
    fn start(dir: TempDir) -> Self {
        let socket = dir.path().join("enya.sock");
        let listener = UnixListener::bind(&socket).expect("bind fake socket");
        let (stop, mut stop_rx) = oneshot::channel();
        let socket_path = socket.clone();
        let task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut stop_rx => break,
                    accepted = listener.accept() => {
                        let Ok((stream, _)) = accepted else { break };
                        tokio::spawn(serve(stream, socket_path.clone()));
                    }
                }
            }
        });
        Self {
            socket,
            stop: Some(stop),
            task,
            _dir: dir,
        }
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

async fn serve(stream: UnixStream, socket: PathBuf) {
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
                info: device_info(),
            },
            ApiRequest::Get { .. } => ApiResponse::Value {
                value: ApiValue::SoundConsole(SoundConsoleState {
                    switch: 1,
                    kind: 2,
                    gt_in: 3,
                    channels: None,
                }),
            },
            ApiRequest::Shutdown => ApiResponse::Ok,
            ApiRequest::Disconnect => ApiResponse::Ok,
            ApiRequest::Capabilities
            | ApiRequest::State
            | ApiRequest::Presets
            | ApiRequest::SetCapability { .. }
            | ApiRequest::PresetSelect { .. }
            | ApiRequest::PresetRename { .. } => ApiResponse::Error {
                code: ApiErrorCode::Unsupported,
                message: "not implemented yet".into(),
                details: None,
            },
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
