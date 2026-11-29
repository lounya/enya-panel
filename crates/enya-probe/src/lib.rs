use clap::{Parser, Subcommand};
use enya_ble::BtleplugTransport;
use enya_ble_api::chunk::{ChunkError, chunk_frame};
use enya_ble_api::{
    BleError, BleEvent, BleTransport, CharacteristicId, DeviceId, ScanEvent, ScanFilter, WriteMode,
};
use enya_client::{ApiValue, DeviceSelector};
use enya_core::{
    Command, CommandId, CommandParams, DeviceProfile, Event, MixerChannels, ProfileStore,
    SoundConsoleState, ToneNameState, ToneSetState,
};
use enya_protocol::codec::nexg2::Nexg2Codec;
use enya_protocol::command_map::nexg2::Nexg2CommandMap;
use enya_protocol::command_map::{CommandMap, CommandMapError, ToneMode};
use enya_protocol::executor::{Executor, ExecutorConfig, PlanExecutor};
use enya_protocol::frame::{DecodeError, EncodeError, Frame, FrameCodec, RawFrame};
use enya_protocol::link::{LinkConfig, LinkHandle, LinkTask};
use enya_protocol::plan::{CommandPlan, PlanError, PlanOutcome, PlanStep};
use enya_service::{Service, ServiceConfig, ServiceError};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast;

#[derive(Debug, Parser)]
#[command(name = "enya-probe", version, about = "Enya BLE protocol probe")]
pub struct Cli {
    #[command(subcommand)]
    pub command: CliCommand,
}

#[derive(Debug, Subcommand)]
pub enum CliCommand {
    Scan {
        #[arg(long, default_value_t = 3000)]
        timeout_ms: u64,
    },
    Probe {
        #[arg(long)]
        name: String,
    },
    Info {
        #[arg(long)]
        name: String,
    },
    Get {
        path: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        bank: Option<u8>,
        #[arg(long)]
        preset: Option<u8>,
        #[arg(long)]
        json: bool,
    },
    Dump {
        #[arg(long)]
        name: String,
        #[arg(long)]
        out: std::path::PathBuf,
    },
    Experiment {
        #[arg(long)]
        name: String,
        #[command(subcommand)]
        experiment: ExperimentCommand,
    },
    Set {
        path: String,
        value: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        allow_destructive: bool,
    },
    WriteRaw {
        #[arg(long)]
        opcode: String,
        #[arg(long, default_value = "")]
        payload: String,
        #[arg(long)]
        name: String,
        #[arg(long, default_value_t = 2000)]
        wait_ms: u64,
        #[arg(long)]
        allow_destructive: bool,
    },
    Replay {
        path: std::path::PathBuf,
    },
}

#[derive(Debug, Subcommand)]
pub enum ExperimentCommand {
    StateReads,
    Mixer,
    ToneSet,
}

#[derive(Debug, thiserror::Error)]
pub enum ProbeError {
    #[error("profile not found: {0}")]
    ProfileNotFound(String),
    #[error("profile error: {0}")]
    Profile(#[from] enya_core::ProfileError),
    #[error("command map error: {0}")]
    CommandMap(#[from] CommandMapError),
    #[error("plan error: {0}")]
    Plan(#[from] PlanError),
    #[error("ble error: {0}")]
    Ble(#[from] BleError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("hex error: {0}")]
    Hex(#[from] hex::FromHexError),
    #[error("decode error: {0}")]
    Decode(#[from] DecodeError),
    #[error("encode error: {0}")]
    Encode(#[from] EncodeError),
    #[error("chunk error: {0}")]
    Chunk(#[from] ChunkError),
    #[error("unknown response opcode: 0x{0:04X}")]
    UnknownResponse(u16),
    #[error("unknown path: {0}")]
    UnknownPath(String),
    #[error("invalid value: {0}")]
    InvalidValue(String),
    #[error("timed out waiting for {0}")]
    Timeout(String),
    #[error("service error: {0}")]
    Service(#[from] ServiceError),
    #[error("incomplete dump: a required field or payload is missing")]
    IncompleteDump,
    #[error("the device disconnected during the observation")]
    Disconnected,
    #[error("the mixer read-back pair is ambiguous")]
    AmbiguousMixer,
    #[error("the guitar is not active; the tone-set write was skipped")]
    ToneSetInactive,
    #[error("the baseline tone set could not be restored")]
    ToneSetRestoreFailed,
}

#[derive(Debug, Serialize)]
pub struct DumpJson {
    pub tone_set: Option<ToneSetState>,
    pub active_state: Option<u8>,
    pub mixer: Option<SoundConsoleState>,
    pub names: Vec<ToneNameState>,
}

#[derive(Debug, Clone, Default)]
pub struct ReplayOutput {
    pub events: Vec<Event>,
    pub expected: Vec<BTreeMap<String, String>>,
}

impl ReplayOutput {
    pub fn into_state(self) -> enya_core::DeviceState {
        let mut state = enya_core::DeviceState::default();
        for event in &self.events {
            state.apply(event);
        }
        state
    }
}

#[derive(Debug, Deserialize)]
struct ReplayRecord {
    #[serde(default, rename = "ts")]
    _ts: Option<serde_json::Value>,
    direction: String,
    bytes: String,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    expected_ui_values: Option<BTreeMap<String, String>>,
}

pub fn run_replay(path: &Path) -> Result<ReplayOutput, ProbeError> {
    let map = command_map()?;
    let mut codec = Nexg2Codec::default();
    let mut output = ReplayOutput::default();
    for line in BufReader::new(std::fs::File::open(path)?).lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let record: ReplayRecord = serde_json::from_str(&line)?;
        if record.direction != "in" {
            continue;
        }
        if let Some(expected) = record.expected_ui_values {
            output.expected.push(expected);
        }
        for frame in codec.decode(&hex::decode(&record.bytes)?)? {
            let ids = match record.id.as_deref() {
                Some(id) => vec![serde_json::from_str::<CommandId>(&format!("\"{id}\""))?],
                None => map.ids_for_response_opcode(frame.opcode),
            };
            if ids.is_empty() {
                return Err(ProbeError::UnknownResponse(frame.opcode));
            }
            let mut decoded = None;
            let mut last_error = None;
            for id in ids {
                match map.decode(id, &frame) {
                    Ok(events) => {
                        decoded = Some(events);
                        break;
                    }
                    Err(error) => last_error = Some(error),
                }
            }
            match decoded {
                Some(events) => output.events.extend(events),
                None => {
                    return Err(last_error
                        .map(ProbeError::Decode)
                        .unwrap_or(ProbeError::UnknownResponse(frame.opcode)));
                }
            }
        }
    }
    Ok(output)
}

fn command_map() -> Result<Nexg2CommandMap, ProbeError> {
    Nexg2CommandMap::from_toml(include_str!("../../../docs/protocols/nexg2/commands.toml"))
        .map_err(Into::into)
}

fn profile_store() -> Result<ProfileStore, ProbeError> {
    ProfileStore::from_toml(include_str!("../../../docs/protocols/models.toml")).map_err(Into::into)
}

fn step(id: CommandId, params: CommandParams) -> PlanStep {
    PlanStep {
        command: Command { id, params },
        timeout: None,
        requires_fresh_state: false,
    }
}

async fn connect_service(name: &str) -> Result<Service, ProbeError> {
    let transport = Arc::new(BtleplugTransport::new().await?);
    let config = ServiceConfig {
        db_path: Some(std::path::PathBuf::from(":memory:")),
        ..ServiceConfig::embedded()
    };
    let service = Service::new(transport, config)?;
    service
        .connect(DeviceSelector::BleName { name: name.into() })
        .await?;
    Ok(service)
}

pub async fn run_scan(timeout_ms: u64) -> Result<(), ProbeError> {
    let transport = Arc::new(BtleplugTransport::new().await?);
    let config = ServiceConfig {
        db_path: Some(std::path::PathBuf::from(":memory:")),
        ..ServiceConfig::embedded()
    };
    let service = Service::new(transport, config)?;
    let result = service.scan(Duration::from_millis(timeout_ms)).await;
    if let Ok(devices) = &result {
        for device in devices {
            println!("{} {:?} {:?}", device.id, device.name, device.rssi);
        }
    }
    service.shutdown().await;
    result?;
    Ok(())
}

struct Connection {
    transport: Arc<BtleplugTransport>,
    device: DeviceId,
    write: CharacteristicId,
    notify: CharacteristicId,
    profile: DeviceProfile,
}

async fn connect_transport(name: &str) -> Result<Connection, ProbeError> {
    let store = profile_store()?;
    let profile = store
        .find_by_ble_name(name)
        .cloned()
        .ok_or_else(|| ProbeError::ProfileNotFound(name.into()))?;
    let transport = Arc::new(BtleplugTransport::new().await?);
    let mut events = transport.events();
    transport
        .scan(ScanFilter {
            name_prefix: Some(name.into()),
            ..Default::default()
        })
        .await?;
    let device = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match events.recv().await {
                Ok(BleEvent::Scan(ScanEvent::Discovered {
                    id,
                    name: Some(found),
                    ..
                })) if found == name => return Ok(id),
                Ok(_) => {}
                Err(_) => return Err(ProbeError::Timeout(name.into())),
            }
        }
    })
    .await
    .map_err(|_| ProbeError::Timeout(name.into()))??;
    transport.stop_scan().await?;
    transport.connect(&device).await?;
    let characteristics = transport.discover(&device).await?;
    let write = characteristics
        .iter()
        .find(|info| info.id.0 == profile.write_uuid)
        .map(|info| info.id)
        .ok_or_else(|| ProbeError::ProfileNotFound(format!("write characteristic for {name}")))?;
    let notify = characteristics
        .iter()
        .find(|info| info.id.0 == profile.notify_uuid)
        .map(|info| info.id)
        .ok_or_else(|| ProbeError::ProfileNotFound(format!("notify characteristic for {name}")))?;
    transport.subscribe(&device, notify).await?;
    Ok(Connection {
        transport,
        device,
        write,
        notify,
        profile,
    })
}

async fn connect_link(name: &str) -> Result<LinkHandle, ProbeError> {
    let connection = connect_transport(name).await?;
    let map = Arc::new(command_map()?);
    let (link, _events) = LinkTask::spawn(
        connection.transport,
        connection.device,
        connection.write,
        connection.notify,
        Box::new(Nexg2Codec::default()),
        map,
        LinkConfig {
            chunk_size: connection.profile.chunk_size,
            ..Default::default()
        },
    );
    Ok(link)
}

fn print_events(events: &[Event]) {
    for event in events {
        match event {
            Event::VersionInfo(info) => println!(
                "firmware: {} boot: {} app: {} name: {} run_mode: {}",
                info.device_version,
                info.boot_version,
                info.app_version,
                info.device_name,
                info.run_mode
            ),
            Event::ActiveState(state) => println!("active_state: {state}"),
            Event::DeviceIdentity(identity) => println!(
                "device_id: {} device_level: {}",
                identity.device_id, identity.device_level
            ),
            Event::GlobalSettings(settings) => println!(
                "battery: {} master_volume: {}",
                settings.battery, settings.master_volume
            ),
            other => println!("{other:?}"),
        }
    }
}

async fn execute_plan(name: &str, plan: CommandPlan) -> Result<(), ProbeError> {
    let link = connect_link(name).await?;
    let map = Arc::new(command_map()?);
    let executor = Executor::new(link, map, ExecutorConfig::default());
    match executor.execute(&plan).await? {
        PlanOutcome::Completed { events } => print_events(&events),
    }
    Ok(())
}

pub async fn run_probe(name: &str) -> Result<(), ProbeError> {
    execute_plan(
        name,
        CommandPlan {
            steps: vec![
                step(CommandId::GetVersion, CommandParams::None),
                step(CommandId::GetActiveState, CommandParams::None),
            ],
            allow_destructive: false,
        },
    )
    .await
}

pub async fn run_info(name: &str) -> Result<(), ProbeError> {
    let service = connect_service(name).await?;
    let result = service.info().await;
    if let Ok(info) = &result {
        let active_state = info
            .active_state
            .map(|value| value.to_string())
            .unwrap_or_else(|| "-".to_string());
        println!(
            "firmware: {} boot: {} app: {} name: {} run_mode: {}",
            info.version.device_version,
            info.version.boot_version,
            info.version.app_version,
            info.version.device_name,
            info.version.run_mode,
        );
        println!("active_state: {active_state}");
        println!(
            "device_id: {} device_level: {}",
            info.identity.device_id, info.identity.device_level,
        );
        println!(
            "battery: {} master_volume: {}",
            info.global.battery, info.global.master_volume,
        );
    }
    service.shutdown().await;
    result?;
    Ok(())
}

pub async fn run_get(
    path: &str,
    name: &str,
    bank: Option<u8>,
    preset: Option<u8>,
    json: bool,
) -> Result<(), ProbeError> {
    let service = connect_service(name).await?;
    let result = service.get(path, bank, preset).await;
    if json {
        if let Ok(value) = &result {
            println!("{}", serde_json::to_string(value)?);
        }
        service.shutdown().await;
        result?;
        return Ok(());
    }
    if let Ok(value) = &result {
        match value {
            ApiValue::VersionInfo(info) => println!(
                "firmware: {} boot: {} app: {} name: {} run_mode: {}",
                info.device_version,
                info.boot_version,
                info.app_version,
                info.device_name,
                info.run_mode,
            ),
            ApiValue::ActiveState(state) => println!("active_state: {state}"),
            ApiValue::DeviceIdentity(identity) => println!(
                "device_id: {} device_level: {}",
                identity.device_id, identity.device_level,
            ),
            ApiValue::GlobalSettings(settings) => println!(
                "battery: {} master_volume: {}",
                settings.battery, settings.master_volume,
            ),
            ApiValue::SoundConsole(console) => println!(
                "switch: {} kind: {} gt_in: {}",
                console.switch, console.kind, console.gt_in,
            ),
            ApiValue::ToneSet(set) => println!(
                "bank: {} presets: [{}, {}, {}, {}]",
                set.bank, set.presets[0], set.presets[1], set.presets[2], set.presets[3],
            ),
            ApiValue::ToneName(name) => println!(
                "bank: {} preset: {} name: {}",
                name.bank, name.preset, name.name,
            ),
            ApiValue::ResetStatus(status) => println!("reset_status: {status}"),
            ApiValue::WirelessPair(pair) => println!(
                "fs_status: {} mic_status: {}",
                pair.fs_status, pair.mic_status,
            ),
            ApiValue::Capability(value) => println!("{value:?}"),
            // stage 3 render lands in Task 7
            ApiValue::Tone(value) => println!("{value:?}"),
            ApiValue::Tools(value) => println!("{value:?}"),
            ApiValue::CloneEq(value) => println!("{value:?}"),
            ApiValue::Lamp(value) => println!("{value:?}"),
        }
    }
    service.shutdown().await;
    result?;
    Ok(())
}

pub async fn run_dump(name: &str, out: &Path) -> Result<(), ProbeError> {
    let service = connect_service(name).await?;
    let mut dump = DumpJson {
        tone_set: None,
        active_state: None,
        mixer: None,
        names: Vec::new(),
    };
    match service.get("preset.tone_set", None, None).await {
        Ok(ApiValue::ToneSet(set)) => dump.tone_set = Some(set),
        Ok(other) => eprintln!("tone_set: unexpected value {other:?}"),
        Err(error) => eprintln!("tone_set: {error}"),
    }
    match service.get("device.active_state", None, None).await {
        Ok(ApiValue::ActiveState(state)) => dump.active_state = Some(state),
        Ok(other) => eprintln!("active_state: unexpected value {other:?}"),
        Err(error) => eprintln!("active_state: {error}"),
    }
    match service.get("mixer.console", None, None).await {
        Ok(ApiValue::SoundConsole(console)) => dump.mixer = Some(console),
        Ok(other) => eprintln!("mixer: unexpected value {other:?}"),
        Err(error) => eprintln!(
            "mixer: {error}; record the raw 0x2020 payload in \
             docs/protocols/nexg2/mixer-proof.md and keep the mixer read-only"
        ),
    }
    for bank in 0..4u8 {
        for preset in 0..5u8 {
            match service
                .get("preset.tone_name", Some(bank), Some(preset))
                .await
            {
                Ok(ApiValue::ToneName(state)) => dump.names.push(state),
                Ok(other) => eprintln!("tone_name {bank}/{preset}: unexpected value {other:?}"),
                Err(error) => eprintln!("tone_name {bank}/{preset}: {error}"),
            }
        }
    }
    let json = serde_json::to_string_pretty(&dump)?;
    std::fs::write(out, format!("{json}\n"))?;
    println!("wrote {}", out.display());
    service.shutdown().await;
    Ok(())
}

pub async fn run_set(
    path: &str,
    value: &str,
    name: &str,
    allow_destructive: bool,
) -> Result<(), ProbeError> {
    let (id, params) = parse_set(path, value)?;
    if command_map()?.spec(id).is_none() {
        return Err(ProbeError::Plan(PlanError::UnsupportedCommand(id)));
    }
    execute_plan(
        name,
        CommandPlan {
            steps: vec![step(id, params)],
            allow_destructive,
        },
    )
    .await
}

pub async fn run_write_raw(
    opcode: &str,
    payload: &str,
    name: &str,
    wait_ms: u64,
    allow_destructive: bool,
) -> Result<(), ProbeError> {
    let opcode = parse_opcode(opcode)?;
    let payload = parse_payload(payload)?;
    if !allow_destructive && opcode & 0xFF00 != 0x1000 && opcode != 0x0000 {
        return Err(ProbeError::InvalidValue(
            "write-raw requires --allow-destructive".into(),
        ));
    }
    let connection = connect_transport(name).await?;
    let mut codec = Nexg2Codec::default();
    let bytes = codec.encode(&Frame { opcode, payload })?;
    println!("tx: {}", hex::encode(&bytes));

    let mut events = connection.transport.events();
    for chunk in chunk_frame(&bytes, connection.profile.chunk_size)? {
        connection
            .transport
            .write_chunk(
                &connection.device,
                connection.write,
                chunk,
                WriteMode::WithResponse,
            )
            .await?;
    }

    let deadline = tokio::time::Instant::now() + Duration::from_millis(wait_ms);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        match tokio::time::timeout(remaining, events.recv()).await {
            Ok(Ok(BleEvent::Notification { device, bytes, .. })) if device == connection.device => {
                println!("rx: {}", hex::encode(&bytes));
                match codec.decode(&bytes) {
                    Ok(frames) => {
                        for frame in frames {
                            println!(
                                "frame: opcode=0x{:04X} payload={}",
                                frame.opcode,
                                hex::encode(&frame.payload)
                            );
                        }
                    }
                    Err(error) => println!("decode error: {error}"),
                }
            }
            Ok(Ok(BleEvent::Disconnected { device })) if device == connection.device => {
                println!("disconnected");
                break;
            }
            Ok(Ok(_)) => {}
            Ok(Err(_)) => break,
            Err(_) => break,
        }
    }

    connection.transport.disconnect(&connection.device).await?;
    Ok(())
}

fn parse_opcode(value: &str) -> Result<u16, ProbeError> {
    let trimmed = value.trim();
    let digits = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    u16::from_str_radix(digits, 16).map_err(|_| ProbeError::InvalidValue(value.into()))
}

fn parse_payload(value: &str) -> Result<Vec<u8>, ProbeError> {
    let digits: String = value
        .chars()
        .filter(|ch| !ch.is_ascii_whitespace() && *ch != ':' && *ch != '_')
        .collect();
    if digits.is_empty() {
        return Ok(Vec::new());
    }
    hex::decode(digits).map_err(Into::into)
}

fn parse_set(path: &str, value: &str) -> Result<(CommandId, CommandParams), ProbeError> {
    let parts: Vec<&str> = value.split(':').collect();
    let invalid = || ProbeError::InvalidValue(value.into());
    let u8_at = |index: usize| -> Result<u8, ProbeError> {
        parts
            .get(index)
            .ok_or_else(&invalid)?
            .parse()
            .map_err(|_| invalid())
    };
    let u16_at = |index: usize| -> Result<u16, ProbeError> {
        parts
            .get(index)
            .ok_or_else(&invalid)?
            .parse()
            .map_err(|_| invalid())
    };
    Ok(match path {
        "mixer.console" => {
            let switch = u8_at(0)?;
            let kind = u8_at(1)?;
            let gt_in = u16_at(2)?;
            // The 3-field form is parse-only compatibility; the 18-byte encoder
            // rejects channels: None, so writes must use the 10-field form.
            let channels = if parts.len() >= 10 {
                Some(MixerChannels {
                    line_out: u16_at(3)?,
                    line_in: u16_at(4)?,
                    otg: u16_at(5)?,
                    mic: u16_at(6)?,
                    hp: u16_at(7)?,
                    bt: u16_at(8)?,
                    gt: u16_at(9)?,
                })
            } else {
                None
            };
            (
                CommandId::SetSoundConsole,
                CommandParams::SoundConsole {
                    switch,
                    kind,
                    gt_in,
                    channels,
                },
            )
        }
        "settings.global" => (
            CommandId::SetGlobalSettings,
            CommandParams::GlobalSettings {
                master_volume: u8_at(0)?,
                screen_light: u8_at(1)?,
                auto_close_time: u8_at(2)?,
                language: u8_at(3)?,
                tuner_sound: u8_at(4)?,
            },
        ),
        "preset.tone_set" => (
            CommandId::SetToneSet,
            CommandParams::ToneSet {
                bank: u8_at(0)?,
                presets: [u8_at(1)?, u8_at(2)?, u8_at(3)?, u8_at(4)?],
            },
        ),
        "preset.tone_name" => (
            CommandId::SaveToneName,
            CommandParams::SaveToneName {
                bank: u8_at(0)?,
                preset: u8_at(1)?,
                name: parts.get(2..).unwrap_or_default().join(":"),
            },
        ),
        "device.active_state" => (
            CommandId::SetActiveState,
            CommandParams::ActiveState(matches!(value, "on" | "1" | "true")),
        ),
        other => return Err(ProbeError::UnknownPath(other.into())),
    })
}

const TONE_MODES: [u8; 3] = [0, 2, 5];

const KNOWN_READ_RESPONSES: [u16; 8] = [
    0x2020, 0x2021, 0x2004, 0x2005, 0x2029, 0x2024, 0x2031, 0x2032,
];

#[derive(Default)]
pub struct FrameReader {
    codec: Nexg2Codec,
    pending: VecDeque<RawFrame>,
}

impl FrameReader {
    pub fn push_bytes(&mut self, bytes: &[u8]) -> Result<(), ProbeError> {
        for frame in self.codec.decode(bytes)? {
            self.pending.push_back(frame);
        }
        Ok(())
    }

    pub fn take(&mut self, expected_response: Option<u16>) -> Option<RawFrame> {
        match expected_response {
            None => self.pending.pop_front(),
            Some(opcode) => {
                let index = self
                    .pending
                    .iter()
                    .position(|frame| frame.opcode == opcode)?;
                self.pending.remove(index)
            }
        }
    }
}

async fn wait_for_frame(
    connection: &Connection,
    reader: &mut FrameReader,
    events: &mut broadcast::Receiver<BleEvent>,
    expected_response: Option<u16>,
    wait_ms: u64,
) -> Result<Option<RawFrame>, ProbeError> {
    if let Some(frame) = reader.take(expected_response) {
        return Ok(Some(frame));
    }
    let deadline = tokio::time::Instant::now() + Duration::from_millis(wait_ms);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Ok(None);
        }
        match tokio::time::timeout(remaining, events.recv()).await {
            Ok(Ok(BleEvent::Notification {
                device,
                characteristic,
                bytes,
            })) if device == connection.device && characteristic == connection.notify => {
                reader.push_bytes(&bytes)?;
                if let Some(frame) = reader.take(expected_response) {
                    return Ok(Some(frame));
                }
            }
            Ok(Ok(BleEvent::Disconnected { device })) if device == connection.device => {
                return Err(ProbeError::Disconnected);
            }
            Ok(Ok(_)) => {}
            Ok(Err(broadcast::error::RecvError::Lagged(_))) => {
                return Err(ProbeError::Timeout("notification stream lagged".into()));
            }
            Ok(Err(broadcast::error::RecvError::Closed)) => {
                return Err(ProbeError::Disconnected);
            }
            Err(_) => return Ok(None),
        }
    }
}

async fn observe_write(
    connection: &Connection,
    reader: &mut FrameReader,
    events: &mut broadcast::Receiver<BleEvent>,
    request_opcode: u16,
    payload: &[u8],
    expected_response: Option<u16>,
    wait_ms: u64,
) -> Result<Option<RawFrame>, ProbeError> {
    let bytes = reader.codec.encode(&Frame {
        opcode: request_opcode,
        payload: payload.to_vec(),
    })?;
    for chunk in chunk_frame(&bytes, connection.profile.chunk_size)? {
        connection
            .transport
            .write_chunk(
                &connection.device,
                connection.write,
                chunk,
                WriteMode::WithResponse,
            )
            .await?;
    }
    wait_for_frame(connection, reader, events, expected_response, wait_ms).await
}

async fn drain_pending(
    connection: &Connection,
    reader: &mut FrameReader,
    events: &mut broadcast::Receiver<BleEvent>,
    quiet_ms: u64,
) -> Result<(), ProbeError> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(1);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err(ProbeError::Timeout(
                "notification stream did not go quiet".into(),
            ));
        }
        let window = remaining.min(Duration::from_millis(quiet_ms));
        let window_ms = u64::try_from(window.as_millis()).unwrap_or(u64::MAX);
        if wait_for_frame(connection, reader, events, None, window_ms)
            .await?
            .is_none()
        {
            return Ok(());
        }
    }
}

fn decode_active_state(frame: Option<RawFrame>) -> Result<u8, ProbeError> {
    let frame = frame.ok_or_else(|| ProbeError::Timeout("active_state read".into()))?;
    let [value] = frame.payload.as_slice() else {
        return Err(ProbeError::IncompleteDump);
    };
    if *value != 1 {
        return Err(ProbeError::ToneSetInactive);
    }
    Ok(*value)
}

async fn require_active(
    connection: &Connection,
    reader: &mut FrameReader,
    events: &mut broadcast::Receiver<BleEvent>,
) -> Result<(), ProbeError> {
    let frame = observe_write(connection, reader, events, 0x1004, &[], Some(0x2004), 1000).await?;
    decode_active_state(frame).map(|_| ())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MixerField {
    Switch,
    LineOut,
    LineIn,
    Otg,
    Mic,
    Hp,
    Bt,
    Gt,
}

impl MixerField {
    fn offset(self) -> usize {
        match self {
            MixerField::Switch => 0,
            MixerField::LineOut => 4,
            MixerField::LineIn => 6,
            MixerField::Otg => 8,
            MixerField::Mic => 10,
            MixerField::Hp => 12,
            MixerField::Bt => 14,
            MixerField::Gt => 16,
        }
    }
}

fn build_mixer_write(
    original: &[u8],
    channel: MixerField,
    value: u16,
) -> Result<Vec<u8>, ProbeError> {
    let mut payload = original.to_vec();
    if payload.len() != 18 {
        return Err(ProbeError::IncompleteDump);
    }
    let offset = channel.offset();
    match channel {
        MixerField::Switch => {
            payload[offset] =
                u8::try_from(value).map_err(|_| ProbeError::InvalidValue(value.to_string()))?;
        }
        _ => payload[offset..offset + 2].copy_from_slice(&value.to_be_bytes()),
    }
    Ok(payload)
}

fn build_tone_set_write(bank: u8, presets: [u8; 4]) -> Vec<u8> {
    vec![bank, presets[0], presets[1], presets[2], presets[3]]
}

fn summarize_tone_modes(no_mode_works: bool, results: &[[Option<u8>; 4]; 3]) -> ToneMode {
    if no_mode_works {
        return ToneMode::None;
    }
    let mut working: [Option<u8>; 4] = [None; 4];
    for (bank, slot) in working.iter_mut().enumerate() {
        *slot = results.iter().find_map(|attempt| attempt[bank]);
    }
    let found = working.iter().filter(|mode| mode.is_some()).count();
    if found == 0 {
        return ToneMode::Unsupported;
    }
    if found < 4 {
        return ToneMode::Partial {
            modes: working.map(|mode| mode.map_or(-1, i16::from)),
        };
    }
    let modes: [u8; 4] = working.map(|mode| mode.unwrap_or_default());
    if modes.iter().all(|mode| *mode == modes[0]) {
        ToneMode::Single { mode: modes[0] }
    } else {
        ToneMode::PerBank { modes }
    }
}

fn mixer_payload(frame: &RawFrame) -> Result<[u8; 18], ProbeError> {
    frame
        .payload
        .as_slice()
        .try_into()
        .map_err(|_| ProbeError::IncompleteDump)
}

async fn read_mixer_once(
    connection: &Connection,
    reader: &mut FrameReader,
    events: &mut broadcast::Receiver<BleEvent>,
) -> Result<RawFrame, ProbeError> {
    observe_write(connection, reader, events, 0x1020, &[], Some(0x2020), 1000)
        .await?
        .ok_or_else(|| ProbeError::Timeout("mixer read".into()))
}

async fn verify_mixer(
    connection: &Connection,
    reader: &mut FrameReader,
    events: &mut broadcast::Receiver<BleEvent>,
    expected: Option<&[u8; 18]>,
) -> Result<[u8; 18], ProbeError> {
    drain_pending(connection, reader, events, 50).await?;
    let first = mixer_payload(&read_mixer_once(connection, reader, events).await?)?;
    let second = mixer_payload(&read_mixer_once(connection, reader, events).await?)?;
    if first != second {
        return Err(ProbeError::AmbiguousMixer);
    }
    if let Some(expected) = expected
        && &first != expected
    {
        return Err(ProbeError::AmbiguousMixer);
    }
    Ok(first)
}

pub async fn run_experiment_state_reads(name: &str) -> Result<(), ProbeError> {
    let connection = connect_transport(name).await?;
    let mut events = connection.transport.events();
    let mut reader = FrameReader::default();
    let map = command_map()?;
    let reads: [(u16, u16, &[u8]); 6] = [
        (0x1021, 0x2021, &[]),
        (0x1005, 0x2005, &[]),
        (0x1004, 0x2004, &[]),
        (0x1029, 0x2029, &[]),
        (0x1024, 0x2024, &[]),
        (0x1032, 0x2032, &[0x01, 0x00, 0x00]),
    ];
    for (request, expected, payload) in reads {
        let frame = observe_write(
            &connection,
            &mut reader,
            &mut events,
            request,
            payload,
            Some(expected),
            1000,
        )
        .await?;
        match frame {
            Some(frame) => {
                println!("0x{request:04X} -> rx: {}", hex::encode(&frame.bytes));
                println!(
                    "0x{request:04X} -> opcode=0x{:04X} payload={}",
                    frame.opcode,
                    hex::encode(&frame.payload)
                );
                let mut decoded = false;
                for id in map.ids_for_response_opcode(frame.opcode) {
                    if let Ok(decoded_events) = map.decode(id, &frame) {
                        print_events(&decoded_events);
                        decoded = true;
                        break;
                    }
                }
                if !decoded {
                    println!("0x{request:04X} -> decoded: none");
                }
            }
            None => println!("0x{request:04X} -> no response"),
        }
    }
    connection.transport.disconnect(&connection.device).await?;
    Ok(())
}

struct MixerExperiment {
    name: String,
    connection: Connection,
    events: broadcast::Receiver<BleEvent>,
    reader: FrameReader,
}

impl MixerExperiment {
    async fn reconnect(&mut self) -> Result<(), ProbeError> {
        let _ = self
            .connection
            .transport
            .disconnect(&self.connection.device)
            .await;
        let name = self.name.clone();
        self.connection = connect_transport(&name).await?;
        self.events = self.connection.transport.events();
        self.reader = FrameReader::default();
        Ok(())
    }

    async fn recover_after_interruption(&mut self, original: &[u8; 18]) -> Result<(), ProbeError> {
        println!("mixer: interrupted by a link drop; effect_unverified");
        println!("original payload: {}", hex::encode(original));
        self.reconnect().await?;
        let read = match read_mixer_once(&self.connection, &mut self.reader, &mut self.events).await
        {
            Ok(frame) => frame,
            Err(error) => {
                println!("mixer: re-read failed after reconnect: {error}");
                println!("restore by hand from the original payload");
                return Ok(());
            }
        };
        if read.payload.len() != 18 {
            println!(
                "mixer: re-read is {} bytes after reconnect, not 18",
                read.payload.len()
            );
            println!("restore by hand from the original payload");
            return Ok(());
        }
        let current = mixer_payload(&read)?;
        if &current != original {
            println!("mixer: restoring the original payload after reconnect");
            match observe_write(
                &self.connection,
                &mut self.reader,
                &mut self.events,
                0x0020,
                original,
                Some(0x2020),
                2000,
            )
            .await
            {
                Ok(_) => {}
                Err(error) => {
                    println!("mixer: restore write failed: {error}");
                    println!("restore by hand from the original payload");
                    return Ok(());
                }
            }
        }
        match verify_mixer(
            &self.connection,
            &mut self.reader,
            &mut self.events,
            Some(original),
        )
        .await
        {
            Ok(_) => println!("mixer: restore verified after reconnect"),
            Err(error) => {
                println!("mixer: restore unverified after reconnect: {error}");
                println!("original payload: {}", hex::encode(original));
            }
        }
        Ok(())
    }

    async fn run(&mut self) -> Result<(), ProbeError> {
        let first =
            match read_mixer_once(&self.connection, &mut self.reader, &mut self.events).await {
                Ok(frame) => frame,
                Err(ProbeError::Timeout(_)) => {
                    println!("mixer read: no response");
                    return Ok(());
                }
                Err(error) => return Err(error),
            };
        match first.payload.len() {
            4 => {
                println!(
                    "mixer read: documented short form (4 bytes) {}",
                    hex::encode(&first.payload)
                );
                println!("mixer: read-only, the write experiment was skipped");
                return Ok(());
            }
            18 => {}
            other => {
                println!(
                    "mixer read: unverified length {other} bytes {}",
                    hex::encode(&first.payload)
                );
                println!(
                    "mixer: record the raw 0x2020 payload in \
                     docs/protocols/nexg2/mixer-proof.md; read-only, no write"
                );
                return Ok(());
            }
        }
        let original =
            match verify_mixer(&self.connection, &mut self.reader, &mut self.events, None).await {
                Ok(pair) => pair,
                Err(error) => {
                    println!("mixer: the two-read gate failed before the write: {error}");
                    return Ok(());
                }
            };
        println!("original: {}", hex::encode(original));
        let line_out = u16::from_be_bytes([original[4], original[5]]);
        let changed_value = if line_out >= 100 {
            line_out - 1
        } else {
            line_out + 1
        };
        let changed = build_mixer_write(&original, MixerField::LineOut, changed_value)?;
        println!("0x0020 write: {}", hex::encode(&changed));

        let mut ack_payload = None;
        let mut quiet_windows = false;
        match observe_write(
            &self.connection,
            &mut self.reader,
            &mut self.events,
            0x0020,
            &changed,
            Some(0x2020),
            2000,
        )
        .await
        {
            Ok(Some(frame)) => ack_payload = Some(frame.payload),
            Ok(None) => {
                match wait_for_frame(
                    &self.connection,
                    &mut self.reader,
                    &mut self.events,
                    Some(0x2020),
                    2000,
                )
                .await
                {
                    Ok(Some(frame)) => ack_payload = Some(frame.payload),
                    Ok(None) => quiet_windows = true,
                    Err(ProbeError::Disconnected) => {
                        return self.recover_after_interruption(&original).await;
                    }
                    Err(error) => return Err(error),
                }
            }
            Err(ProbeError::Disconnected) | Err(ProbeError::Ble(_)) => {
                return self.recover_after_interruption(&original).await;
            }
            Err(error) => return Err(error),
        }
        match &ack_payload {
            Some(payload) => println!("0x0020 response: {}", hex::encode(payload)),
            None => println!("0x0020 response: no response"),
        }
        println!(
            "0x0020 quiet windows: {}",
            if quiet_windows { "yes" } else { "no" }
        );

        let mut result = "effect_unverified";
        let mut write_pair_clean = false;
        let mut restore_pair_clean = false;
        match verify_mixer(&self.connection, &mut self.reader, &mut self.events, None).await {
            Ok(pair) => {
                write_pair_clean = true;
                if pair.as_slice() == changed.as_slice() {
                    result = "preserve";
                } else if original[0] == 0 {
                    let mut forced =
                        build_mixer_write(&original, MixerField::LineOut, changed_value)?;
                    forced[0] = 1;
                    println!("0x0020 retry with switch = 1: {}", hex::encode(&forced));
                    match observe_write(
                        &self.connection,
                        &mut self.reader,
                        &mut self.events,
                        0x0020,
                        &forced,
                        Some(0x2020),
                        2000,
                    )
                    .await
                    {
                        Ok(_) => {}
                        Err(ProbeError::Disconnected) | Err(ProbeError::Ble(_)) => {
                            return self.recover_after_interruption(&original).await;
                        }
                        Err(error) => return Err(error),
                    }
                    match verify_mixer(&self.connection, &mut self.reader, &mut self.events, None)
                        .await
                    {
                        Ok(pair) if pair.as_slice() == forced.as_slice() => result = "force_on",
                        Ok(_) => result = "effect_unverified",
                        Err(ProbeError::Disconnected) => {
                            return self.recover_after_interruption(&original).await;
                        }
                        Err(error) => {
                            println!("mixer: force-on read-back failed: {error}");
                            result = "effect_unverified";
                        }
                    }
                }
            }
            Err(ProbeError::Disconnected) => {
                return self.recover_after_interruption(&original).await;
            }
            Err(error) => println!("mixer: read-back gate failed: {error}"),
        }

        match observe_write(
            &self.connection,
            &mut self.reader,
            &mut self.events,
            0x0020,
            &original,
            Some(0x2020),
            2000,
        )
        .await
        {
            Ok(_) => {}
            Err(ProbeError::Disconnected) | Err(ProbeError::Ble(_)) => {
                return self.recover_after_interruption(&original).await;
            }
            Err(error) => return Err(error),
        }
        match verify_mixer(
            &self.connection,
            &mut self.reader,
            &mut self.events,
            Some(&original),
        )
        .await
        {
            Ok(_) => restore_pair_clean = true,
            Err(ProbeError::Disconnected) => {
                return self.recover_after_interruption(&original).await;
            }
            Err(error) => {
                println!("mixer: restore could not be verified: {error}");
                println!("original payload: {}", hex::encode(original));
            }
        }
        println!("result: {result}");
        println!(
            "0x0020 write pair clean: {}",
            if write_pair_clean { "yes" } else { "no" }
        );
        println!(
            "restore pair clean: {}",
            if restore_pair_clean { "yes" } else { "no" }
        );
        Ok(())
    }
}

pub async fn run_experiment_mixer(name: &str) -> Result<(), ProbeError> {
    let connection = connect_transport(name).await?;
    let mut experiment = MixerExperiment {
        name: name.to_string(),
        events: connection.transport.events(),
        connection,
        reader: FrameReader::default(),
    };
    let outcome = experiment.run().await;
    let _ = experiment
        .connection
        .transport
        .disconnect(&experiment.connection.device)
        .await;
    outcome
}

#[derive(Debug, Clone, Copy)]
struct AttemptOutcome {
    mode: Option<u8>,
    delay_ms: Option<u64>,
}

struct ToneSetExperiment {
    name: String,
    connection: Connection,
    events: broadcast::Receiver<BleEvent>,
    reader: FrameReader,
    baseline_bank: u8,
    baseline: [u8; 4],
}

impl ToneSetExperiment {
    fn print_baseline(&self) {
        println!(
            "baseline: bank={} presets={:?}",
            self.baseline_bank, self.baseline
        );
    }

    async fn reconnect(&mut self) -> Result<(), ProbeError> {
        let _ = self
            .connection
            .transport
            .disconnect(&self.connection.device)
            .await;
        let name = self.name.clone();
        self.connection = connect_transport(&name).await?;
        self.events = self.connection.transport.events();
        self.reader = FrameReader::default();
        Ok(())
    }

    async fn read_tone_set(&mut self) -> Result<Option<[u8; 4]>, ProbeError> {
        let frame = observe_write(
            &self.connection,
            &mut self.reader,
            &mut self.events,
            0x1031,
            &[],
            Some(0x2031),
            1000,
        )
        .await?;
        Ok(frame.and_then(|frame| match frame.payload.as_slice() {
            [_, p0, p1, p2, p3] => Some([*p0, *p1, *p2, *p3]),
            _ => None,
        }))
    }

    async fn write_tone_set(&mut self, bank: u8, presets: [u8; 4]) -> Result<bool, ProbeError> {
        require_active(&self.connection, &mut self.reader, &mut self.events).await?;
        observe_write(
            &self.connection,
            &mut self.reader,
            &mut self.events,
            0x0031,
            &build_tone_set_write(bank, presets),
            Some(0x2031),
            1000,
        )
        .await?;
        // The 0x0031 ack and the 0x1031 read response are both 0x2031, so a late ack must be discarded before the read-back.
        drain_pending(&self.connection, &mut self.reader, &mut self.events, 50).await?;
        Ok(self.read_tone_set().await? == Some(presets))
    }

    async fn send_mode(&mut self, mode: u8, ack: Option<u16>) -> Result<(), ProbeError> {
        drain_pending(&self.connection, &mut self.reader, &mut self.events, 50).await?;
        require_active(&self.connection, &mut self.reader, &mut self.events).await?;
        observe_write(
            &self.connection,
            &mut self.reader,
            &mut self.events,
            0x0023,
            &[mode, 0],
            ack,
            if ack.is_some() { 300 } else { 0 },
        )
        .await?;
        Ok(())
    }

    async fn probe_mode_ack(&mut self, mode: u8) -> Result<Option<u16>, ProbeError> {
        drain_pending(&self.connection, &mut self.reader, &mut self.events, 50).await?;
        require_active(&self.connection, &mut self.reader, &mut self.events).await?;
        let start = tokio::time::Instant::now();
        let mut frame = observe_write(
            &self.connection,
            &mut self.reader,
            &mut self.events,
            0x0023,
            &[mode, 0],
            None,
            300,
        )
        .await?;
        loop {
            let Some(current) = frame else {
                return Ok(None);
            };
            if !KNOWN_READ_RESPONSES.contains(&current.opcode) {
                return Ok(Some(current.opcode));
            }
            let elapsed = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
            let remaining = 300u64.saturating_sub(elapsed);
            if remaining == 0 {
                return Ok(None);
            }
            frame = wait_for_frame(
                &self.connection,
                &mut self.reader,
                &mut self.events,
                None,
                remaining,
            )
            .await?;
        }
    }

    async fn restore_baseline(&mut self) -> Result<(), ProbeError> {
        if !self
            .write_tone_set(self.baseline_bank, self.baseline)
            .await?
        {
            self.print_baseline();
            return Err(ProbeError::ToneSetRestoreFailed);
        }
        Ok(())
    }

    async fn recover_baseline(&mut self) -> Result<(), ProbeError> {
        self.reconnect().await?;
        require_active(&self.connection, &mut self.reader, &mut self.events).await?;
        let current = self.read_tone_set().await?;
        if current != Some(self.baseline) {
            self.restore_baseline().await?;
        }
        Ok(())
    }

    async fn no_mode_control(&mut self) -> Result<bool, ProbeError> {
        let current = match self.read_tone_set().await? {
            Some(presets) => presets,
            None => return Ok(false),
        };
        let mut changed = current;
        changed[0] = (changed[0] + 1) % 5;
        let applied = self.write_tone_set(0, changed).await?;
        println!(
            "no-mode change: {}",
            if applied { "matched" } else { "mismatched" }
        );
        self.restore_baseline().await?;
        println!("no-mode restore: matched");
        Ok(applied)
    }

    async fn attempt_bank(
        &mut self,
        mode: u8,
        bank: u8,
        ack: Option<u16>,
    ) -> Result<AttemptOutcome, ProbeError> {
        drain_pending(&self.connection, &mut self.reader, &mut self.events, 50).await?;
        let current = match self.read_tone_set().await? {
            Some(presets) => presets,
            None => {
                return Ok(AttemptOutcome {
                    mode: None,
                    delay_ms: None,
                });
            }
        };
        let mut changed = current;
        changed[bank as usize] = (changed[bank as usize] + 1) % 5;

        self.send_mode(mode, ack).await?;
        let mut verified = self.write_tone_set(bank, changed).await?;
        let mut delay_ms = 0;
        if !verified {
            self.send_mode(mode, ack).await?;
            tokio::time::sleep(Duration::from_millis(50)).await;
            verified = self.write_tone_set(bank, changed).await?;
            delay_ms = 50;
        }
        let recorded = if verified { Some(mode) } else { None };

        self.send_mode(mode, ack).await?;
        if !self
            .write_tone_set(self.baseline_bank, self.baseline)
            .await?
        {
            self.print_baseline();
            return Err(ProbeError::ToneSetRestoreFailed);
        }
        Ok(AttemptOutcome {
            mode: recorded,
            delay_ms: if verified { Some(delay_ms) } else { None },
        })
    }

    async fn final_control(&mut self) -> Result<&'static str, ProbeError> {
        match self.write_tone_set(self.baseline_bank, self.baseline).await {
            Ok(true) => {
                println!("final_control = verified");
                Ok("verified")
            }
            Ok(false) => {
                println!("final_control = unverified");
                self.print_baseline();
                Ok("unverified")
            }
            Err(ProbeError::Disconnected) => {
                self.reconnect().await?;
                require_active(&self.connection, &mut self.reader, &mut self.events).await?;
                let current = self.read_tone_set().await?;
                if current == Some(self.baseline) {
                    println!("final_control = verified after reconnect");
                    Ok("verified")
                } else {
                    println!("final_control = unverified");
                    self.print_baseline();
                    Ok("unverified")
                }
            }
            Err(ProbeError::ToneSetInactive) => {
                let current = self.read_tone_set().await?;
                if current == Some(self.baseline) {
                    println!("final_control = not_run");
                    Ok("not_run")
                } else {
                    Err(ProbeError::ToneSetInactive)
                }
            }
            Err(error) => Err(error),
        }
    }

    async fn run(&mut self) -> Result<(), ProbeError> {
        let no_mode_works = match self.no_mode_control().await {
            Ok(works) => works,
            Err(ProbeError::Disconnected) => {
                self.recover_baseline().await?;
                false
            }
            Err(error) => return Err(error),
        };

        let mut ack_opcodes: [Option<u16>; 3] = [None; 3];
        let mut index = 0;
        while index < TONE_MODES.len() {
            match self.probe_mode_ack(TONE_MODES[index]).await {
                Ok(ack) => {
                    match ack {
                        Some(opcode) => {
                            println!("0x0023 mode {}: ack 0x{opcode:04X}", TONE_MODES[index])
                        }
                        None => println!("0x0023 mode {}: no response", TONE_MODES[index]),
                    }
                    ack_opcodes[index] = ack;
                    index += 1;
                }
                Err(ProbeError::Disconnected) => {
                    println!("0x0023 table: link dropped, restarting from mode 0");
                    self.reconnect().await?;
                    ack_opcodes = [None; 3];
                    index = 0;
                }
                Err(error) => return Err(error),
            }
        }

        let mut results: [[Option<u8>; 4]; 3] = [[None; 4]; 3];
        let mut delays: [[Option<u64>; 4]; 3] = [[None; 4]; 3];
        if !no_mode_works {
            for (attempt, mode) in TONE_MODES.iter().copied().enumerate() {
                for bank in 0..4u8 {
                    loop {
                        match self.attempt_bank(mode, bank, ack_opcodes[attempt]).await {
                            Ok(outcome) => {
                                results[attempt][bank as usize] = outcome.mode;
                                delays[attempt][bank as usize] = outcome.delay_ms;
                                break;
                            }
                            Err(ProbeError::Disconnected) => {
                                println!(
                                    "tone-set mode {mode} bank {bank}: link dropped, \
                                     restarting the bank"
                                );
                                self.recover_baseline().await?;
                            }
                            Err(ProbeError::ToneSetRestoreFailed) => {
                                self.print_baseline();
                                return Err(ProbeError::ToneSetRestoreFailed);
                            }
                            Err(error) => return Err(error),
                        }
                    }
                }
            }
        }

        let final_control = self.final_control().await?;

        println!("no_mode_works: {no_mode_works}");
        for (attempt, mode) in TONE_MODES.iter().enumerate() {
            for bank in 0..4 {
                println!(
                    "0x0023 mode {mode} bank {bank}: worked={:?} delay_ms={:?}",
                    results[attempt][bank], delays[attempt][bank]
                );
            }
        }
        let summary = summarize_tone_modes(no_mode_works, &results);
        println!("tone_mode: {summary:?}");
        let settle = if delays.iter().flatten().any(|delay| *delay == Some(50)) {
            50
        } else {
            0
        };
        println!("mode_settle_ms = {settle}");
        println!("final_control = {final_control}");
        Ok(())
    }
}

pub async fn run_experiment_tone_set(name: &str) -> Result<(), ProbeError> {
    let connection = connect_transport(name).await?;
    let mut events = connection.transport.events();
    let mut reader = FrameReader::default();
    require_active(&connection, &mut reader, &mut events).await?;
    let baseline_frame = observe_write(
        &connection,
        &mut reader,
        &mut events,
        0x1031,
        &[],
        Some(0x2031),
        1000,
    )
    .await?;
    let baseline_payload = match baseline_frame {
        Some(frame) if frame.payload.len() == 5 => frame.payload,
        _ => return Err(ProbeError::IncompleteDump),
    };
    let baseline_bank = baseline_payload[0];
    let baseline = [
        baseline_payload[1],
        baseline_payload[2],
        baseline_payload[3],
        baseline_payload[4],
    ];
    let mut experiment = ToneSetExperiment {
        name: name.to_string(),
        connection,
        events,
        reader,
        baseline_bank,
        baseline,
    };
    experiment.print_baseline();
    let outcome = experiment.run().await;
    let _ = experiment
        .connection
        .transport
        .disconnect(&experiment.connection.device)
        .await;
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use enya_core::{MixerChannels, SoundConsoleState, ToneNameState, ToneSetState};
    use enya_protocol::command_map::ToneMode;
    use enya_protocol::frame::RawFrame;

    #[test]
    fn mixer_write_changes_one_channel_and_preserves_the_rest() {
        let original = vec![0, 2, 0, 3, 0, 50, 0, 60, 0, 70, 0, 80, 0, 90, 0, 40, 0, 30];
        let changed = build_mixer_write(&original, MixerField::LineOut, 51).unwrap();
        assert_eq!(&changed[4..6], &[0, 51]);
        assert_eq!(&changed[..4], &original[..4]);
        assert_eq!(&changed[6..], &original[6..]);
        assert!(matches!(
            build_mixer_write(&original[..4], MixerField::LineOut, 51),
            Err(ProbeError::IncompleteDump)
        ));
    }

    #[test]
    fn tone_set_write_changes_only_the_requested_bank() {
        assert_eq!(build_tone_set_write(1, [0, 1, 2, 0]), vec![1, 0, 1, 2, 0]);
    }

    #[test]
    fn tone_mode_summary_prefers_none_then_single_then_per_bank() {
        let no_mode = [[None; 4], [None; 4], [None; 4]];
        assert_eq!(summarize_tone_modes(true, &no_mode), ToneMode::None);
        // Each row is one 0x0023 candidate; each cell is the mode that actually worked for that bank, if any.
        let all_single = [[Some(5), Some(5), Some(5), Some(5)], [None; 4], [None; 4]];
        assert_eq!(
            summarize_tone_modes(false, &all_single),
            ToneMode::Single { mode: 5 }
        );
        let per_bank = [[Some(5), Some(0), Some(2), Some(5)], [None; 4], [None; 4]];
        assert_eq!(
            summarize_tone_modes(false, &per_bank),
            ToneMode::PerBank {
                modes: [5, 0, 2, 5]
            }
        );
        let mixed_attempts = [
            [Some(5), None, None, None],
            [None, Some(0), None, None],
            [None, None, Some(2), Some(5)],
        ];
        assert_eq!(
            summarize_tone_modes(false, &mixed_attempts),
            ToneMode::PerBank {
                modes: [5, 0, 2, 5]
            }
        );
        let partial = [[Some(5), None, Some(2), None], [None; 4], [None; 4]];
        assert_eq!(
            summarize_tone_modes(false, &partial),
            ToneMode::Partial {
                modes: [5, -1, 2, -1]
            }
        );
        assert_eq!(summarize_tone_modes(false, &no_mode), ToneMode::Unsupported);
    }

    #[test]
    fn frame_reader_keeps_a_second_frame_from_the_same_notification() {
        let codec = Nexg2Codec::default();
        let mut bytes = codec
            .encode(&Frame {
                opcode: 0x2031,
                payload: vec![0, 0, 2, 0],
            })
            .unwrap();
        bytes.extend(
            codec
                .encode(&Frame {
                    opcode: 0x2032,
                    payload: vec![0, 0, 1],
                })
                .unwrap(),
        );
        let mut reader = FrameReader::default();
        reader.push_bytes(&bytes).unwrap();
        assert_eq!(reader.take(Some(0x2032)).unwrap().opcode, 0x2032);
        let leftover = reader.take(None).expect("first frame stays queued");
        assert_eq!(leftover.opcode, 0x2031);
        assert!(reader.take(None).is_none());
    }

    #[test]
    fn active_state_gate_maps_read_failures() {
        assert!(matches!(
            decode_active_state(None),
            Err(ProbeError::Timeout(_))
        ));
        assert!(matches!(
            decode_active_state(Some(RawFrame {
                opcode: 0x2004,
                bytes: Vec::new(),
                payload: vec![1, 2]
            })),
            Err(ProbeError::IncompleteDump)
        ));
        assert!(matches!(
            decode_active_state(Some(RawFrame {
                opcode: 0x2004,
                bytes: Vec::new(),
                payload: vec![0]
            })),
            Err(ProbeError::ToneSetInactive)
        ));
        assert!(matches!(
            decode_active_state(Some(RawFrame {
                opcode: 0x2004,
                bytes: Vec::new(),
                payload: vec![2]
            })),
            Err(ProbeError::ToneSetInactive)
        ));
        assert_eq!(
            decode_active_state(Some(RawFrame {
                opcode: 0x2004,
                bytes: Vec::new(),
                payload: vec![1]
            }))
            .unwrap(),
            1
        );
    }

    #[test]
    fn dump_json_has_the_restore_shape() {
        let dump = DumpJson {
            tone_set: Some(ToneSetState {
                bank: 0,
                presets: [0, 0, 2, 0],
            }),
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
            names: vec![ToneNameState {
                bank: 0,
                preset: 0,
                name: "Dread".into(),
            }],
        };
        let json = serde_json::to_value(&dump).unwrap();
        assert_eq!(json["tone_set"]["bank"], 0);
        assert_eq!(json["tone_set"]["presets"][2], 2);
        assert_eq!(json["active_state"], 1);
        assert_eq!(json["mixer"]["switch"], 1);
        assert_eq!(json["mixer"]["channels"]["line_out"], 50);
        assert_eq!(json["names"][0]["bank"], 0);
        assert_eq!(json["names"][0]["name"], "Dread");
    }

    #[test]
    fn dump_json_short_mixer_has_channels_null() {
        let dump = DumpJson {
            tone_set: Some(ToneSetState {
                bank: 0,
                presets: [0, 0, 2, 0],
            }),
            active_state: Some(1),
            mixer: Some(SoundConsoleState {
                switch: 1,
                kind: 2,
                gt_in: 3,
                channels: None,
            }),
            names: vec![ToneNameState {
                bank: 0,
                preset: 0,
                name: "Dread".into(),
            }],
        };
        let json = serde_json::to_value(&dump).unwrap();
        assert!(json["mixer"]["channels"].is_null());
    }

    #[test]
    fn dump_json_malformed_mixer_is_null() {
        let dump = DumpJson {
            tone_set: Some(ToneSetState {
                bank: 0,
                presets: [0, 0, 2, 0],
            }),
            active_state: Some(1),
            mixer: None,
            names: vec![ToneNameState {
                bank: 0,
                preset: 0,
                name: "Dread".into(),
            }],
        };
        let json = serde_json::to_value(&dump).unwrap();
        assert!(json["mixer"].is_null());
    }

    #[test]
    fn dump_json_missing_tone_set_is_null() {
        let dump = DumpJson {
            tone_set: None,
            active_state: Some(1),
            mixer: None,
            names: vec![],
        };
        let json = serde_json::to_value(&dump).unwrap();
        assert!(json["tone_set"].is_null());
    }
}
