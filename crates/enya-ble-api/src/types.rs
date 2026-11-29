use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DeviceId(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CharacteristicId(pub Uuid);

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScanFilter {
    pub name_prefix: Option<String>,
    pub service_uuids: Vec<Uuid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteMode {
    WithResponse,
    WithoutResponse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteOutcome {
    Complete,
    Partial { written: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanEvent {
    Discovered {
        id: DeviceId,
        name: Option<String>,
        rssi: Option<i16>,
    },
    Updated {
        id: DeviceId,
        name: Option<String>,
        rssi: Option<i16>,
    },
    Lost {
        id: DeviceId,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CharacteristicProperties {
    pub write: bool,
    pub write_without_response: bool,
    pub notify: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacteristicInfo {
    pub id: CharacteristicId,
    pub properties: CharacteristicProperties,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BleEvent {
    Scan(ScanEvent),
    Notification {
        device: DeviceId,
        characteristic: CharacteristicId,
        bytes: Vec<u8>,
    },
    Disconnected {
        device: DeviceId,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum BleError {
    #[error("adapter unavailable")]
    AdapterUnavailable,
    #[error("device not found: {0:?}")]
    DeviceNotFound(DeviceId),
    #[error("characteristic not found: {0:?}")]
    CharacteristicNotFound(CharacteristicId),
    #[error("not connected: {0:?}")]
    NotConnected(DeviceId),
    #[error("write timed out")]
    WriteTimeout,
    #[error("transport operation timed out: {operation}")]
    Timeout { operation: &'static str },
    #[error("transport error: {0}")]
    Transport(String),
}
