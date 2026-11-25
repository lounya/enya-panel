use enya_ble_api::BleError;
use enya_client::ApiErrorCode;
use enya_core::ProfileError;
use enya_protocol::{CommandMapError, LinkError, PlanError};

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error("not connected")]
    NotConnected,
    #[error("unknown path: {0}")]
    UnknownPath(String),
    #[error("missing argument: {0}")]
    MissingArgument(&'static str),
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
    #[error("device not found")]
    DeviceNotFound,
    #[error("profile error: {0}")]
    Profile(#[from] ProfileError),
    #[error("command map error: {0}")]
    CommandMap(#[from] CommandMapError),
    #[error("ble error: {0}")]
    Ble(#[from] BleError),
    #[error("link error: {0}")]
    Link(#[from] LinkError),
    #[error("plan error: {0}")]
    Plan(#[from] PlanError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("internal error: {0}")]
    Internal(String),
}

impl ServiceError {
    pub fn code(&self) -> ApiErrorCode {
        match self {
            Self::NotConnected => ApiErrorCode::NotConnected,
            Self::UnknownPath(_) => ApiErrorCode::UnknownPath,
            Self::MissingArgument(_) | Self::InvalidArgument(_) => ApiErrorCode::InvalidArgument,
            Self::DeviceNotFound => ApiErrorCode::DeviceNotFound,
            Self::Ble(_) => ApiErrorCode::Transport,
            Self::Link(LinkError::ResponseTimeout) => ApiErrorCode::Timeout,
            Self::Link(
                LinkError::Transport(_) | LinkError::Disconnected | LinkError::NeedsReconnect,
            ) => ApiErrorCode::Transport,
            Self::Link(_) => ApiErrorCode::Internal,
            Self::Plan(PlanError::Link(LinkError::ResponseTimeout)) => ApiErrorCode::Timeout,
            Self::Plan(PlanError::Link(
                LinkError::Transport(_) | LinkError::Disconnected | LinkError::NeedsReconnect,
            )) => ApiErrorCode::Transport,
            Self::Plan(PlanError::UnsupportedCommand(_)) => ApiErrorCode::Unsupported,
            Self::Plan(_)
            | Self::Profile(_)
            | Self::CommandMap(_)
            | Self::Io(_)
            | Self::Internal(_) => ApiErrorCode::Internal,
        }
    }
}
