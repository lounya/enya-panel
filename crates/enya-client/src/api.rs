use enya_core::{
    Capability, CapabilityId, CommandId, DeviceIdentity, DeviceState, Event, GlobalSettings,
    ProfileId, SafetyLevel, SoundConsoleState, StatePath, ToneNameState, ToneSetState, VersionInfo,
    WirelessPairState,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const API_VERSION: u32 = 2;
pub type RequestId = u64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum ApiRequest {
    Hello {
        version: u32,
    },
    Status,
    Scan {
        timeout_ms: u64,
    },
    Connect {
        selector: DeviceSelector,
    },
    Disconnect,
    Info,
    Get {
        path: String,
        bank: Option<u8>,
        preset: Option<u8>,
    },
    Capabilities,
    State,
    Presets,
    SetCapability {
        id: CapabilityId,
        value: CapabilityValue,
        allow_destructive: bool,
    },
    PresetSelect {
        bank: u8,
        preset: u8,
    },
    PresetRename {
        bank: u8,
        preset: u8,
        name: String,
        allow_destructive: bool,
    },
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
// DeviceState now carries every stage 3 block; boxing it would leak into the wire shape.
#[allow(clippy::large_enum_variant)]
pub enum ApiResponse {
    Hello {
        version: u32,
        daemon_version: String,
    },
    Status {
        pid: u32,
        connected: bool,
        device: Option<DeviceSummary>,
    },
    Devices {
        devices: Vec<DeviceSummary>,
    },
    Connected {
        device: DeviceSummary,
    },
    Info {
        info: DeviceInfo,
    },
    Capabilities {
        profile_id: ProfileId,
        hardware_verified: bool,
        capabilities: Vec<CapabilityView>,
    },
    State {
        state: DeviceState,
        missing: Vec<StateIssue>,
    },
    Presets {
        names: Vec<ToneNameState>,
    },
    Value {
        value: ApiValue,
    },
    Ok,
    Error {
        code: ApiErrorCode,
        message: String,
        details: Option<ApiErrorDetails>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum ApiValue {
    VersionInfo(VersionInfo),
    ActiveState(u8),
    DeviceIdentity(DeviceIdentity),
    GlobalSettings(GlobalSettings),
    SoundConsole(SoundConsoleState),
    ToneSet(ToneSetState),
    ToneName(ToneNameState),
    ResetStatus(u8),
    WirelessPair(WirelessPairState),
    Capability(CapabilityValue),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum CapabilityValue {
    Integer(i64),
    Boolean(bool),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct CapabilityView {
    pub capability: Capability,
    pub required_state_paths: Vec<StatePath>,
    pub actions: CapabilityActions,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct CapabilityActions {
    pub set: Option<ActionView>,
    pub select: Option<ActionView>,
    pub rename: Option<ActionView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ActionView {
    pub command: Option<CommandId>,
    pub effect_verified: bool,
    pub safety: SafetyLevel,
    pub required_state_paths: Vec<StatePath>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct StateIssue {
    pub paths: Vec<StatePath>,
    pub reason: StateIssueReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum StateIssueReason {
    Timeout,
    Decode,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct StateSnapshot {
    pub state: DeviceState,
    pub missing: Vec<StateIssue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct CapabilitiesInfo {
    pub profile_id: ProfileId,
    pub hardware_verified: bool,
    pub capabilities: Vec<CapabilityView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ApiErrorCode {
    VersionMismatch,
    NotConnected,
    DeviceNotFound,
    UnknownPath,
    InvalidArgument,
    Transport,
    Timeout,
    Unsupported,
    ConfirmationRequired,
    EffectNotApplied,
    Unavailable,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum ApiErrorDetails {
    Capability {
        expected: CapabilityValue,
        actual: CapabilityValue,
    },
    ToneSet {
        expected: ToneSetState,
        actual: ToneSetState,
    },
    ToneName {
        expected: ToneNameState,
        actual: ToneNameState,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error, TS)]
#[error("{code:?}: {message}")]
pub struct ApiError {
    pub code: ApiErrorCode,
    pub message: String,
    pub details: Option<ApiErrorDetails>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum DeviceSelector {
    Auto,
    Id { id: String },
    BleName { name: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct DeviceSummary {
    pub id: String,
    pub name: Option<String>,
    pub rssi: Option<i16>,
    #[serde(default)]
    pub supported: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct DeviceInfo {
    pub version: VersionInfo,
    pub active_state: Option<u8>,
    pub identity: DeviceIdentity,
    pub global: GlobalSettings,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum ClientMessage {
    Request {
        request_id: RequestId,
        request: ApiRequest,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum ServerMessage {
    Response {
        request_id: RequestId,
        response: ApiResponse,
    },
}

impl ApiValue {
    pub fn from_event(event: &Event) -> Option<Self> {
        match event {
            Event::VersionInfo(value) => Some(Self::VersionInfo(value.clone())),
            Event::ActiveState(value) => Some(Self::ActiveState(*value)),
            Event::DeviceIdentity(value) => Some(Self::DeviceIdentity(value.clone())),
            Event::GlobalSettings(value) => Some(Self::GlobalSettings(value.clone())),
            Event::SoundConsole(value) => Some(Self::SoundConsole(*value)),
            Event::SoundConsoleMode(_) => None,
            Event::ToneSet(value) => Some(Self::ToneSet(value.clone())),
            Event::ToneName(value) => Some(Self::ToneName(value.clone())),
            Event::ResetStatus(value) => Some(Self::ResetStatus(*value)),
            Event::WirelessPair(value) => Some(Self::WirelessPair(*value)),
            Event::Raw { .. } => None,
            // stage 3 event arms land in Task 3
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_issue_reason_serializes_snake_case() {
        assert_eq!(
            serde_json::to_string(&StateIssueReason::Timeout).unwrap(),
            "\"timeout\""
        );
    }
}
