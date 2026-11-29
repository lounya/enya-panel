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
    #[error(
        "{}",
        gatt_cache_message(device, characteristic.as_deref(), property.as_deref())
    )]
    GattCacheStale {
        device: String,
        characteristic: Option<String>,
        property: Option<String>,
    },
    #[error("effect not applied: {details:?}")]
    EffectNotApplied { details: ApiErrorDetails },
    #[error("{message}")]
    Library { reason: String, message: String },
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
            Self::GattCacheStale { .. } => ApiErrorCode::Transport,
            Self::EffectNotApplied { .. } => ApiErrorCode::EffectNotApplied,
            Self::Library { .. } => ApiErrorCode::Library,
            Self::Ble(_) => ApiErrorCode::Transport,
            Self::Link(LinkError::ResponseTimeout) => ApiErrorCode::Timeout,
            Self::Link(LinkError::Busy) => ApiErrorCode::Unavailable,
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
            Self::Plan(PlanError::Link(LinkError::Busy)) => ApiErrorCode::Unavailable,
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
            Self::Library { reason, .. } => Some(ApiErrorDetails::Reason {
                reason: reason.clone(),
            }),
            Self::Unavailable(reason) => Some(ApiErrorDetails::Reason {
                reason: reason.clone(),
            }),
            Self::GattCacheStale {
                device,
                characteristic,
                property,
            } => Some(ApiErrorDetails::GattCache {
                device: device.clone(),
                characteristic: characteristic.clone(),
                property: property.clone(),
            }),
            Self::Link(LinkError::Busy) | Self::Plan(PlanError::Link(LinkError::Busy)) => {
                Some(ApiErrorDetails::Reason {
                    reason: "link_busy".into(),
                })
            }
            _ => None,
        }
    }
}

fn gatt_cache_message(
    device: &str,
    characteristic: Option<&str>,
    property: Option<&str>,
) -> String {
    let recovery = "remove the device in the system Bluetooth settings, scan and reconnect; pair only if the system requires it";
    match (characteristic, property) {
        (Some(characteristic), Some(property)) => {
            format!(
                "GATT cache for {device} has characteristic {characteristic} without the {property} property; {recovery}"
            )
        }
        (Some(characteristic), None) => {
            format!("GATT cache for {device} is missing characteristic {characteristic}; {recovery}")
        }
        (None, _) => {
            "discovery returned no characteristics; retry, scan, and if it persists, remove and reconnect"
                .to_string()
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

    #[test]
    fn busy_maps_to_unavailable() {
        assert_eq!(
            ServiceError::Link(LinkError::Busy).code(),
            ApiErrorCode::Unavailable
        );
        assert_eq!(
            ServiceError::Plan(PlanError::Link(LinkError::Busy)).code(),
            ApiErrorCode::Unavailable
        );
    }

    #[test]
    fn details_expose_reason_and_gatt_cache() {
        assert_eq!(
            ServiceError::Unavailable("snapshot_timeout".into()).details(),
            Some(ApiErrorDetails::Reason {
                reason: "snapshot_timeout".into()
            })
        );
        assert_eq!(
            ServiceError::GattCacheStale {
                device: "dev".into(),
                characteristic: Some("char".into()),
                property: Some("write".into()),
            }
            .details(),
            Some(ApiErrorDetails::GattCache {
                device: "dev".into(),
                characteristic: Some("char".into()),
                property: Some("write".into()),
            })
        );
    }

    #[test]
    fn busy_details_carry_the_reason() {
        for error in [
            ServiceError::Link(LinkError::Busy),
            ServiceError::Plan(PlanError::Link(LinkError::Busy)),
        ] {
            assert_eq!(
                error.details(),
                Some(ApiErrorDetails::Reason {
                    reason: "link_busy".into()
                })
            );
        }
    }

    #[test]
    fn gatt_cache_messages_name_the_problem() {
        let missing = ServiceError::GattCacheStale {
            device: "mock".into(),
            characteristic: Some("0000ab0c-0000-1000-8000-00805f9b34fb".into()),
            property: None,
        };
        assert_eq!(
            missing.to_string(),
            "GATT cache for mock is missing characteristic 0000ab0c-0000-1000-8000-00805f9b34fb; remove the device in the system Bluetooth settings, scan and reconnect; pair only if the system requires it"
        );
        let property = ServiceError::GattCacheStale {
            device: "mock".into(),
            characteristic: Some("0000ab0c-0000-1000-8000-00805f9b34fb".into()),
            property: Some("write".into()),
        };
        assert_eq!(
            property.to_string(),
            "GATT cache for mock has characteristic 0000ab0c-0000-1000-8000-00805f9b34fb without the write property; remove the device in the system Bluetooth settings, scan and reconnect; pair only if the system requires it"
        );
        let empty = ServiceError::GattCacheStale {
            device: "mock".into(),
            characteristic: None,
            property: None,
        };
        assert_eq!(
            empty.to_string(),
            "discovery returned no characteristics; retry, scan, and if it persists, remove and reconnect"
        );
        assert_eq!(empty.code(), ApiErrorCode::Transport);
    }

    #[test]
    fn library_error_keeps_the_reason() {
        let error = ServiceError::Library {
            reason: "library.not_found".into(),
            message: "preset not found".into(),
        };
        assert_eq!(error.code(), ApiErrorCode::Library);
        assert_eq!(
            error.details(),
            Some(ApiErrorDetails::Reason {
                reason: "library.not_found".into()
            })
        );
        assert_eq!(error.to_string(), "preset not found");
    }
}
