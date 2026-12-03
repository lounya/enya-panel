use enya_core::{
    Capability, CapabilityId, CloneEqState, CommandId, DeviceIdentity, DeviceState, Event,
    GlobalSettings, LampState, ProfileId, SafetyLevel, SoundConsoleState, StatePath, ToneNameState,
    ToneSetState, ToneState, ToolsState, VersionInfo, WirelessPairState,
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const API_VERSION: u32 = 7;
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
    LibraryList {
        offset: u32,
        limit: u32,
    },
    LibraryGet {
        id: String,
    },
    LibraryRename {
        id: String,
        name: String,
    },
    LibraryCopy {
        id: String,
    },
    LibraryDelete {
        id: String,
        allow_destructive: bool,
    },
    LibraryImport {
        path: String,
    },
    LibraryExport {
        path: String,
        ids: Option<Vec<String>>,
        overwrite: bool,
    },
    LibraryCapabilities {
        preset_id: Option<String>,
    },
    LibraryUpdate {
        id: String,
        tone: ToneState,
        expected_updated_at: Option<String>,
    },
    LibraryCreate {
        name: String,
        tone: Option<ToneState>,
    },
    PresetPull {
        bank: u8,
        preset: u8,
    },
    PresetPush {
        id: String,
        bank: u8,
        preset: u8,
        allow_destructive: bool,
    },
    FactoryPresets,
    FactoryRestore {
        bank: u8,
        preset: u8,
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
    LibraryList {
        presets: Vec<LibraryPresetSummary>,
        total: u32,
    },
    LibraryPreset {
        preset: LibraryPreset,
    },
    LibraryRename {
        preset: LibraryPresetSummary,
    },
    LibraryCopy {
        preset: LibraryPresetSummary,
    },
    LibraryImport {
        result: LibraryImportResult,
    },
    LibraryExport {
        exported: usize,
    },
    LibraryCapabilities {
        profile_id: ProfileId,
        hardware_verified: bool,
        profile_source: ProfileSource,
        capabilities: Vec<CapabilityView>,
        neutral_tone: ToneState,
    },
    PresetPull {
        preset: LibraryPreset,
    },
    PresetPush {
        result: PresetPushResult,
    },
    FactoryPresets {
        device: FactoryPresetDevice,
        presets: Vec<FactoryPresetSummary>,
        writes_verified: bool,
    },
    FactoryRestore {
        result: FactoryRestoreResult,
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
pub struct LibrarySource {
    pub device_id: String,
    pub device_name: Option<String>,
    pub bank: u8,
    pub preset: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ProfileSource {
    Record,
    Fallback,
    Default,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct LibraryPresetSummary {
    pub id: String,
    pub name: String,
    pub source: Option<LibrarySource>,
    pub captured_at: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct LibraryPreset {
    pub id: String,
    pub name: String,
    pub tone: ToneState,
    pub source: Option<LibrarySource>,
    pub captured_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct LibraryImportResult {
    pub imported: usize,
    pub renamed: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PresetPushResult {
    pub bank: u8,
    pub preset: u8,
    pub name: String,
    pub tone: ToneState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct FactoryPresetDevice {
    pub model: String,
    pub firmware: String,
    pub boot: String,
    pub app: String,
    pub captured_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct FactoryPresetSummary {
    pub bank: u8,
    pub preset: u8,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct FactoryRestoreResult {
    pub bank: u8,
    pub preset: u8,
    pub name: String,
    pub tone: ToneState,
    pub tone_set: ToneSetState,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct LibraryCapabilitiesInfo {
    pub profile_id: ProfileId,
    pub hardware_verified: bool,
    pub profile_source: ProfileSource,
    pub capabilities: Vec<CapabilityView>,
    pub neutral_tone: ToneState,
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
    Library,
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
    ToneBlock {
        block: String,
        reason: String,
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
            | Self::ToneScreen
            | Self::LibraryList { .. }
            | Self::LibraryGet { .. }
            | Self::LibraryExport {
                overwrite: true, ..
            }
            | Self::LibraryCapabilities { .. } => true,
            Self::FactoryPresets => true,
            Self::SetCapability { .. }
            | Self::PresetSelect { .. }
            | Self::PresetRename { .. }
            | Self::LibraryRename { .. }
            | Self::LibraryCopy { .. }
            | Self::LibraryDelete { .. }
            | Self::LibraryImport { .. }
            | Self::LibraryExport {
                overwrite: false, ..
            }
            | Self::LibraryUpdate { .. }
            | Self::LibraryCreate { .. }
            | Self::PresetPull { .. }
            | Self::PresetPush { .. }
            | Self::FactoryRestore { .. }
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
    fn api_version_is_seven() {
        assert_eq!(API_VERSION, 7);
    }

    #[test]
    fn factory_requests_round_trip() {
        let request = ApiRequest::FactoryPresets;
        let json = serde_json::to_string(&request).unwrap();
        assert_eq!(json, r#"{"type":"factory_presets"}"#);
        assert_eq!(serde_json::from_str::<ApiRequest>(&json).unwrap(), request);

        let request = ApiRequest::FactoryRestore {
            bank: 3,
            preset: 2,
            allow_destructive: true,
        };
        let json = serde_json::to_string(&request).unwrap();
        assert_eq!(
            json,
            r#"{"type":"factory_restore","data":{"bank":3,"preset":2,"allow_destructive":true}}"#
        );
        assert_eq!(serde_json::from_str::<ApiRequest>(&json).unwrap(), request);
    }

    #[test]
    fn factory_presets_is_retryable_but_factory_restore_is_not() {
        assert!(ApiRequest::FactoryPresets.is_retryable());
        assert!(
            !ApiRequest::FactoryRestore {
                bank: 0,
                preset: 0,
                allow_destructive: true,
            }
            .is_retryable()
        );
    }

    #[test]
    fn factory_responses_round_trip() {
        let responses = vec![
            ApiResponse::FactoryPresets {
                device: FactoryPresetDevice {
                    model: "ENYA_NEXG_SE".into(),
                    firmware: "V0.0.5".into(),
                    boot: "V1.0.0".into(),
                    app: "V1.0.4".into(),
                    captured_at: "2026-11-27T00:00:00Z".into(),
                },
                presets: vec![FactoryPresetSummary {
                    bank: 3,
                    preset: 2,
                    name: "Photo".into(),
                }],
                writes_verified: true,
            },
            ApiResponse::FactoryRestore {
                result: FactoryRestoreResult {
                    bank: 3,
                    preset: 2,
                    name: "Photo".into(),
                    tone: complete_tone(),
                    tone_set: ToneSetState {
                        bank: 3,
                        presets: [0, 0, 0, 2],
                    },
                },
            },
        ];
        for response in responses {
            let json = serde_json::to_string(&response).unwrap();
            assert_eq!(
                serde_json::from_str::<ApiResponse>(&json).unwrap(),
                response
            );
        }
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
    fn library_list_and_get_are_retryable() {
        assert!(
            ApiRequest::LibraryList {
                offset: 0,
                limit: 10
            }
            .is_retryable()
        );
        assert!(ApiRequest::LibraryGet { id: "x".into() }.is_retryable());
    }

    #[test]
    fn library_export_is_retryable_only_with_overwrite() {
        assert!(
            ApiRequest::LibraryExport {
                path: "/tmp/x.json".into(),
                ids: None,
                overwrite: true,
            }
            .is_retryable()
        );
        assert!(
            !ApiRequest::LibraryExport {
                path: "/tmp/x.json".into(),
                ids: None,
                overwrite: false,
            }
            .is_retryable()
        );
    }

    #[test]
    fn library_mutations_are_not_retryable() {
        for request in [
            ApiRequest::LibraryRename {
                id: "x".into(),
                name: "n".into(),
            },
            ApiRequest::LibraryCopy { id: "x".into() },
            ApiRequest::LibraryDelete {
                id: "x".into(),
                allow_destructive: true,
            },
            ApiRequest::LibraryImport {
                path: "/tmp/x.json".into(),
            },
            ApiRequest::PresetPull { bank: 0, preset: 0 },
            ApiRequest::PresetPush {
                id: "x".into(),
                bank: 0,
                preset: 0,
                allow_destructive: true,
            },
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

    fn complete_tone() -> ToneState {
        ToneState {
            guitar_eq: Some(Default::default()),
            voice_eq: Some(Default::default()),
            bt_eq: Some(Default::default()),
            voice_reverb: Some(Default::default()),
            comp: Some(Default::default()),
            dist: Some(Default::default()),
            octave: Some(Default::default()),
            fx: Some(Default::default()),
            dry: Some(Default::default()),
            delay: Some(Default::default()),
            reverb: Some(Default::default()),
        }
    }

    #[test]
    fn library_requests_round_trip() {
        let requests = vec![
            ApiRequest::LibraryList {
                offset: 20,
                limit: 200,
            },
            ApiRequest::LibraryGet { id: "id-1".into() },
            ApiRequest::LibraryRename {
                id: "id-1".into(),
                name: "Solo".into(),
            },
            ApiRequest::LibraryCopy { id: "id-1".into() },
            ApiRequest::LibraryDelete {
                id: "id-1".into(),
                allow_destructive: true,
            },
            ApiRequest::LibraryImport {
                path: "/tmp/in.json".into(),
            },
            ApiRequest::LibraryExport {
                path: "/tmp/out.json".into(),
                ids: Some(vec!["id-1".into()]),
                overwrite: true,
            },
            ApiRequest::PresetPull { bank: 1, preset: 0 },
            ApiRequest::PresetPush {
                id: "id-1".into(),
                bank: 1,
                preset: 2,
                allow_destructive: true,
            },
        ];
        for request in requests {
            let json = serde_json::to_string(&request).unwrap();
            assert_eq!(serde_json::from_str::<ApiRequest>(&json).unwrap(), request);
        }
    }

    #[test]
    fn library_responses_round_trip() {
        let summary = LibraryPresetSummary {
            id: "id-1".into(),
            name: "Solo".into(),
            source: Some(LibrarySource {
                device_id: "dev".into(),
                device_name: Some("ENYA_NEXG_SE".into()),
                bank: 1,
                preset: 0,
            }),
            captured_at: Some("2026-11-29T12:00:00Z".into()),
            updated_at: "2026-11-29T12:00:00Z".into(),
        };
        let preset = LibraryPreset {
            id: summary.id.clone(),
            name: summary.name.clone(),
            tone: complete_tone(),
            source: summary.source.clone(),
            captured_at: summary.captured_at.clone(),
            created_at: summary.updated_at.clone(),
            updated_at: summary.updated_at.clone(),
        };
        let responses = vec![
            ApiResponse::LibraryList {
                presets: vec![summary.clone()],
                total: 1,
            },
            ApiResponse::LibraryPreset {
                preset: preset.clone(),
            },
            ApiResponse::LibraryRename {
                preset: summary.clone(),
            },
            ApiResponse::LibraryCopy {
                preset: summary.clone(),
            },
            ApiResponse::LibraryImport {
                result: LibraryImportResult {
                    imported: 2,
                    renamed: 1,
                },
            },
            ApiResponse::LibraryExport { exported: 1 },
            ApiResponse::PresetPull {
                preset: preset.clone(),
            },
            ApiResponse::PresetPush {
                result: PresetPushResult {
                    bank: 1,
                    preset: 2,
                    name: "Solo".into(),
                    tone: complete_tone(),
                },
            },
        ];
        for response in responses {
            let json = serde_json::to_string(&response).unwrap();
            assert_eq!(
                serde_json::from_str::<ApiResponse>(&json).unwrap(),
                response
            );
        }
    }

    #[test]
    fn library_list_of_five_hundred_records_fits_the_wire_limit() {
        let presets = (0..500)
            .map(|index| LibraryPresetSummary {
                id: format!("{index:08x}-0000-4000-8000-000000000000"),
                name: "1234567890abcdef".into(),
                source: Some(LibrarySource {
                    device_id: "d".repeat(64),
                    device_name: Some("n".repeat(64)),
                    bank: 3,
                    preset: 4,
                }),
                captured_at: Some("2026-11-29T12:00:00Z".into()),
                updated_at: "2026-11-29T12:00:00Z".into(),
            })
            .collect();
        let response = ApiResponse::LibraryList {
            presets,
            total: 500,
        };
        let encoded = serde_json::to_vec(&response).unwrap();
        assert!(
            encoded.len() < crate::wire::MAX_RECORD_LEN,
            "encoded {} bytes",
            encoded.len()
        );
    }

    #[test]
    fn tone_block_details_round_trip() {
        let details = ApiErrorDetails::ToneBlock {
            block: "comp".into(),
            reason: "mismatch".into(),
        };
        let json = serde_json::to_string(&details).unwrap();
        assert_eq!(
            json,
            r#"{"type":"tone_block","data":{"block":"comp","reason":"mismatch"}}"#
        );
        assert_eq!(
            serde_json::from_str::<ApiErrorDetails>(&json).unwrap(),
            details
        );
    }

    #[test]
    fn library_reason_details_round_trip() {
        let details = ApiErrorDetails::Reason {
            reason: "library.not_found".into(),
        };
        let json = serde_json::to_string(&details).unwrap();
        assert_eq!(
            json,
            r#"{"type":"reason","data":{"reason":"library.not_found"}}"#
        );
        assert_eq!(
            serde_json::from_str::<ApiErrorDetails>(&json).unwrap(),
            details
        );
    }

    #[test]
    fn library_error_code_is_library() {
        assert_eq!(
            serde_json::to_string(&ApiErrorCode::Library).unwrap(),
            "\"library\""
        );
    }

    #[test]
    fn library_editor_requests_round_trip() {
        let requests = vec![
            ApiRequest::LibraryCapabilities { preset_id: None },
            ApiRequest::LibraryCapabilities {
                preset_id: Some("id-1".into()),
            },
            ApiRequest::LibraryUpdate {
                id: "id-1".into(),
                tone: complete_tone(),
                expected_updated_at: Some("2026-11-30T12:00:00Z".into()),
            },
            ApiRequest::LibraryCreate {
                name: "New".into(),
                tone: None,
            },
            ApiRequest::LibraryCreate {
                name: "New".into(),
                tone: Some(complete_tone()),
            },
        ];
        for request in requests {
            let json = serde_json::to_string(&request).unwrap();
            assert_eq!(serde_json::from_str::<ApiRequest>(&json).unwrap(), request);
        }
    }

    #[test]
    fn library_capabilities_response_round_trips() {
        let response = ApiResponse::LibraryCapabilities {
            profile_id: ProfileId("nexg2/0".into()),
            hardware_verified: true,
            profile_source: ProfileSource::Default,
            capabilities: vec![],
            neutral_tone: complete_tone(),
        };
        let json = serde_json::to_string(&response).unwrap();
        assert_eq!(
            serde_json::from_str::<ApiResponse>(&json).unwrap(),
            response
        );
        assert!(json.contains(r#""profile_source":"default""#));
    }

    #[test]
    fn library_capabilities_is_retryable_but_editor_writes_are_not() {
        assert!(ApiRequest::LibraryCapabilities { preset_id: None }.is_retryable());
        assert!(
            !ApiRequest::LibraryUpdate {
                id: "id-1".into(),
                tone: complete_tone(),
                expected_updated_at: None,
            }
            .is_retryable()
        );
        assert!(
            !ApiRequest::LibraryCreate {
                name: "New".into(),
                tone: None,
            }
            .is_retryable()
        );
    }
}
