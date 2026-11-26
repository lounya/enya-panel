use enya_core::{
    DeviceIdentity, Event, GlobalSettings, SoundConsoleState, ToneNameState, ToneSetState,
    VersionInfo,
};
use serde::{Deserialize, Serialize};

pub const API_VERSION: u32 = 1;
pub type RequestId = u64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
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
    Value {
        value: ApiValue,
    },
    Ok,
    Error {
        code: ApiErrorCode,
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum ApiValue {
    VersionInfo(VersionInfo),
    ActiveState(u8),
    DeviceIdentity(DeviceIdentity),
    GlobalSettings(GlobalSettings),
    SoundConsole(SoundConsoleState),
    ToneSet(ToneSetState),
    ToneName(ToneNameState),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{code:?}: {message}")]
pub struct ApiError {
    pub code: ApiErrorCode,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum DeviceSelector {
    Auto,
    Id { id: String },
    BleName { name: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceSummary {
    pub id: String,
    pub name: Option<String>,
    pub rssi: Option<i16>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub version: VersionInfo,
    pub active_state: Option<u8>,
    pub identity: DeviceIdentity,
    pub global: GlobalSettings,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum ClientMessage {
    Request {
        request_id: RequestId,
        request: ApiRequest,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
            Event::ToneSet(value) => Some(Self::ToneSet(value.clone())),
            Event::ToneName(value) => Some(Self::ToneName(value.clone())),
            Event::ResetStatus(_) | Event::WirelessPair(_) => None,
            Event::Raw { .. } => None,
        }
    }
}
