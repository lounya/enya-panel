use crate::api::ApiError;

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("protocol error: {0}")]
    Protocol(String),
    #[error("daemon connection closed")]
    Closed,
    #[error(
        "daemon API version mismatch: daemon {}, expected {}",
        daemon.map_or_else(|| "unknown".to_string(), |version| version.to_string()),
        expected
    )]
    VersionMismatch { daemon: Option<u32>, expected: u32 },
    #[error("daemon unavailable: {0}")]
    Unavailable(String),
    #[error("failed to spawn daemon: {0}")]
    Spawn(String),
    #[error("operation timed out")]
    Timeout,
    #[error("daemon error {0}")]
    Api(ApiError),
}
