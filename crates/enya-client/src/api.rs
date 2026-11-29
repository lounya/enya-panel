use enya_core::{
    Capability, CapabilityId, CloneEqState, CommandId, DeviceIdentity, DeviceState, Event,
    GlobalSettings, LampState, ProfileId, SafetyLevel, SoundConsoleState, StatePath, ToneNameState,
    ToneSetState, ToneState, ToolsState, VersionInfo, WirelessPairState,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const API_VERSION: u32 = 4;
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
    Tone,
    Tools,
    CloneEq,
    Presets,
    ToneScreen,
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
    Tone {
        tone: ToneState,
        missing: Vec<StateIssue>,
    },
    Tools {
        tools: ToolsState,
        missing: Vec<StateIssue>,
    },
    CloneEq {
        clone_eq: CloneEqState,
        missing: Vec<StateIssue>,
    },
    Presets {
        names: Vec<ToneNameState>,
    },
    ToneScreen {
        tone: ToneState,
        active_state: Option<u8>,
        tone_set: Option<ToneSetState>,
        preset_name: Option<ToneNameState>,
        missing: Vec<StateIssue>,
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
    Tone(ToneState),
    Tools(ToolsState),
    CloneEq(CloneEqState),
    Lamp(LampState),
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
pub struct ToneSnapshot {
    pub tone: ToneState,
    pub missing: Vec<StateIssue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ToneScreenSnapshot {
    pub tone: ToneState,
    pub active_state: Option<u8>,
    pub tone_set: Option<ToneSetState>,
    pub preset_name: Option<ToneNameState>,
    pub missing: Vec<StateIssue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ToolsSnapshot {
    pub tools: ToolsState,
    pub missing: Vec<StateIssue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct CloneEqSnapshot {
    pub clone_eq: CloneEqState,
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
    Reason {
        reason: String,
    },
    GattCache {
        device: String,
        characteristic: Option<String>,
        property: Option<String>,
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

impl ApiRequest {
    /// Retrying is safe only for reads and lifecycle calls: a write may
    /// already have been applied before the connection dropped.
    pub fn is_retryable(&self) -> bool {
        match self {
            Self::Status
            | Self::Scan { .. }
            | Self::Connect { .. }
            | Self::Disconnect
            | Self::Info
            | Self::Get { .. }
            | Self::Capabilities
            | Self::State
            | Self::Tone
            | Self::Tools
            | Self::CloneEq
            | Self::Presets
            | Self::ToneScreen => true,
            Self::SetCapability { .. }
            | Self::PresetSelect { .. }
            | Self::PresetRename { .. }
            | Self::Hello { .. }
            | Self::Shutdown => false,
        }
    }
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
            Event::GuitarEq(value) => Some(Self::Tone(ToneState {
                guitar_eq: Some(*value),
                ..Default::default()
            })),
            Event::VoiceEq(value) => Some(Self::Tone(ToneState {
                voice_eq: Some(*value),
                ..Default::default()
            })),
            Event::BtEq(value) => Some(Self::Tone(ToneState {
                bt_eq: Some(*value),
                ..Default::default()
            })),
            Event::VoiceReverb(value) => Some(Self::Tone(ToneState {
                voice_reverb: Some(*value),
                ..Default::default()
            })),
            Event::Comp(value) => Some(Self::Tone(ToneState {
                comp: Some(*value),
                ..Default::default()
            })),
            Event::Dist(value) => Some(Self::Tone(ToneState {
                dist: Some(*value),
                ..Default::default()
            })),
            Event::Octave(value) => Some(Self::Tone(ToneState {
                octave: Some(*value),
                ..Default::default()
            })),
            Event::Fx(value) => Some(Self::Tone(ToneState {
                fx: Some(*value),
                ..Default::default()
            })),
            Event::Dry(value) => Some(Self::Tone(ToneState {
                dry: Some(*value),
                ..Default::default()
            })),
            Event::Delay(value) => Some(Self::Tone(ToneState {
                delay: Some(*value),
                ..Default::default()
            })),
            Event::Reverb(value) => Some(Self::Tone(ToneState {
                reverb: Some(*value),
                ..Default::default()
            })),
            Event::CloneEq(value) => Some(Self::CloneEq(*value)),
            Event::Lamp(value) => Some(Self::Lamp(*value)),
            Event::Tools(value) => Some(Self::Tools(*value)),
            Event::Raw { .. } => None,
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

    #[test]
    fn api_version_is_four() {
        assert_eq!(API_VERSION, 4);
    }

    #[test]
    fn retryable_requests_are_reads_and_lifecycle_calls() {
        for request in [
            ApiRequest::Status,
            ApiRequest::Scan { timeout_ms: 1 },
            ApiRequest::Connect {
                selector: DeviceSelector::Auto,
            },
            ApiRequest::Disconnect,
            ApiRequest::Info,
            ApiRequest::Get {
                path: "x".into(),
                bank: None,
                preset: None,
            },
            ApiRequest::Capabilities,
            ApiRequest::State,
            ApiRequest::Tone,
            ApiRequest::Tools,
            ApiRequest::CloneEq,
            ApiRequest::Presets,
            ApiRequest::ToneScreen,
        ] {
            assert!(request.is_retryable(), "{request:?}");
        }
        for request in [
            ApiRequest::SetCapability {
                id: enya_core::CapabilityId("x".into()),
                value: CapabilityValue::Integer(1),
                allow_destructive: false,
            },
            ApiRequest::PresetSelect { bank: 0, preset: 0 },
            ApiRequest::PresetRename {
                bank: 0,
                preset: 0,
                name: "n".into(),
                allow_destructive: false,
            },
            ApiRequest::Hello { version: 4 },
            ApiRequest::Shutdown,
        ] {
            assert!(!request.is_retryable(), "{request:?}");
        }
    }

    #[test]
    fn tone_screen_round_trips() {
        let request = ApiRequest::ToneScreen;
        let json = serde_json::to_string(&request).unwrap();
        assert_eq!(serde_json::from_str::<ApiRequest>(&json).unwrap(), request);

        let response = ApiResponse::ToneScreen {
            tone: enya_core::ToneState::default(),
            active_state: Some(1),
            tone_set: None,
            preset_name: None,
            missing: Vec::new(),
        };
        let json = serde_json::to_string(&response).unwrap();
        assert_eq!(
            serde_json::from_str::<ApiResponse>(&json).unwrap(),
            response
        );
    }
}
