use clap::{Parser, Subcommand};
use enya_ble::BtleplugTransport;
use enya_ble_api::chunk::{ChunkError, chunk_frame};
use enya_ble_api::{
    BleError, BleEvent, BleTransport, CharacteristicId, DeviceId, ScanEvent, ScanFilter, WriteMode,
};
use enya_client::{ApiValue, DeviceSelector};
use enya_core::{Command, CommandId, CommandParams, DeviceProfile, Event, ProfileStore};
use enya_protocol::codec::nexg2::Nexg2Codec;
use enya_protocol::command_map::nexg2::Nexg2CommandMap;
use enya_protocol::command_map::{CommandMap, CommandMapError};
use enya_protocol::executor::{Executor, ExecutorConfig, PlanExecutor};
use enya_protocol::frame::{DecodeError, EncodeError, Frame, FrameCodec};
use enya_protocol::link::{LinkConfig, LinkHandle, LinkTask};
use enya_protocol::plan::{CommandPlan, PlanError, PlanOutcome, PlanStep};
use enya_service::{Service, ServiceConfig, ServiceError};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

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
    },
    Replay {
        path: std::path::PathBuf,
    },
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
    }
}

async fn connect_service(name: &str) -> Result<Service, ProbeError> {
    let transport = Arc::new(BtleplugTransport::new().await?);
    let service = Service::new(transport, ServiceConfig::embedded())?;
    service
        .connect(DeviceSelector::BleName { name: name.into() })
        .await?;
    Ok(service)
}

pub async fn run_scan(timeout_ms: u64) -> Result<(), ProbeError> {
    let transport = Arc::new(BtleplugTransport::new().await?);
    let service = Service::new(transport, ServiceConfig::embedded())?;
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
) -> Result<(), ProbeError> {
    let service = connect_service(name).await?;
    let result = service.get(path, bank, preset).await;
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
        }
    }
    service.shutdown().await;
    result?;
    Ok(())
}

pub async fn run_set(
    path: &str,
    value: &str,
    name: &str,
    allow_destructive: bool,
) -> Result<(), ProbeError> {
    let (id, params) = parse_set(path, value)?;
    // fail before touching BLE while Task 9 has not added the write specs yet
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
) -> Result<(), ProbeError> {
    let opcode = parse_opcode(opcode)?;
    let payload = parse_payload(payload)?;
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
    Ok(match path {
        "mixer.console" => (
            CommandId::SetSoundConsole,
            CommandParams::SoundConsole {
                switch: u8_at(0)?,
                kind: u8_at(1)?,
                gt_in: parts
                    .get(2)
                    .ok_or_else(&invalid)?
                    .parse()
                    .map_err(|_| invalid())?,
                channels: None,
            },
        ),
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
