use enya_ble_api::BleError;
use enya_client::{ApiErrorCode, ApiErrorDetails};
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
    #[error("unsupported: {0}")]
    Unsupported(String),
    #[error("confirmation required")]
    ConfirmationRequired,
    #[error("unavailable: {0}")]
    Unavailable(String),
    #[error("effect not applied: {details:?}")]
    EffectNotApplied { details: ApiErrorDetails },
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
            Self::Unsupported(_) => ApiErrorCode::Unsupported,
            Self::ConfirmationRequired => ApiErrorCode::ConfirmationRequired,
            Self::Unavailable(_) => ApiErrorCode::Unavailable,
            Self::EffectNotApplied { .. } => ApiErrorCode::EffectNotApplied,
            Self::Ble(_) => ApiErrorCode::Transport,
            Self::Link(LinkError::ResponseTimeout) => ApiErrorCode::Timeout,
            Self::Link(
                LinkError::Transport(_)
                | LinkError::Disconnected
                | LinkError::NeedsReconnect
                | LinkError::Gap
                | LinkError::PartialWrite
                | LinkError::Quarantined { .. },
            ) => ApiErrorCode::Transport,
            Self::Link(_) => ApiErrorCode::Internal,
            Self::Plan(PlanError::Link(LinkError::ResponseTimeout)) => ApiErrorCode::Timeout,
            Self::Plan(PlanError::Link(
                LinkError::Transport(_)
                | LinkError::Disconnected
                | LinkError::NeedsReconnect
                | LinkError::Gap
                | LinkError::PartialWrite
                | LinkError::Quarantined { .. },
            )) => ApiErrorCode::Transport,
            Self::Plan(PlanError::UnsupportedCommand(_)) => ApiErrorCode::Unsupported,
            Self::Plan(_)
            | Self::Profile(_)
            | Self::CommandMap(_)
            | Self::Io(_)
            | Self::Internal(_) => ApiErrorCode::Internal,
        }
    }

    pub fn details(&self) -> Option<ApiErrorDetails> {
        match self {
            Self::EffectNotApplied { details } => Some(details.clone()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_maps_to_unsupported() {
        assert_eq!(
            ServiceError::Unsupported("no binding".into()).code(),
            ApiErrorCode::Unsupported
        );
    }

    #[test]
    fn quarantined_maps_to_transport() {
        let until = tokio::time::Instant::now();
        assert_eq!(
            ServiceError::Link(LinkError::Quarantined { until }).code(),
            ApiErrorCode::Transport
        );
        assert_eq!(
            ServiceError::Plan(PlanError::Link(LinkError::Quarantined { until })).code(),
            ApiErrorCode::Transport
        );
    }

    #[test]
    fn gap_and_partial_write_map_to_transport() {
        assert_eq!(
            ServiceError::Link(LinkError::Gap).code(),
            ApiErrorCode::Transport
        );
        assert_eq!(
            ServiceError::Link(LinkError::PartialWrite).code(),
            ApiErrorCode::Transport
        );
        assert_eq!(
            ServiceError::Plan(PlanError::Link(LinkError::Gap)).code(),
            ApiErrorCode::Transport
        );
        assert_eq!(
            ServiceError::Plan(PlanError::Link(LinkError::PartialWrite)).code(),
            ApiErrorCode::Transport
        );
    }
}
