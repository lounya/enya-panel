use enya_ble_api::transport::TransportTimeouts;
use std::path::PathBuf;
use std::time::Duration;

const DEFAULT_SNAPSHOT_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub struct ServiceConfig {
    pub command_map_toml: &'static str,
    pub profiles_toml: &'static str,
    pub default_scan_timeout: Duration,
    pub executor_timeout: Duration,
    pub snapshot_timeout: Duration,
    pub transport_timeouts: TransportTimeouts,
    pub db_path: Option<PathBuf>,
}

impl ServiceConfig {
    pub fn embedded() -> Self {
        Self {
            command_map_toml: include_str!("../../../docs/protocols/nexg2/commands.toml"),
            profiles_toml: include_str!("../../../docs/protocols/models.toml"),
            default_scan_timeout: Duration::from_secs(5),
            executor_timeout: Duration::from_secs(15),
            snapshot_timeout: snapshot_timeout_default(),
            transport_timeouts: TransportTimeouts {
                connect: Duration::from_secs(10),
                discover: Duration::from_secs(5),
                subscribe: Duration::from_secs(5),
            },
            db_path: None,
        }
    }

    #[cfg(any(test, debug_assertions))]
    pub fn mock() -> Self {
        Self {
            // The embedded profiles stay unverified until the hardware prologue,
            // so the mock uses the test copy with nexg2/0 marked verified.
            profiles_toml: include_str!("../tests/fixtures/stage2-models-verified.toml"),
            db_path: Some(PathBuf::from(":memory:")),
            ..Self::embedded()
        }
    }
}

// Debug builds can shorten the snapshot budget for the manual smoke.
#[cfg(debug_assertions)]
fn snapshot_timeout_default() -> Duration {
    std::env::var("ENYA_SNAPSHOT_TIMEOUT_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|millis| *millis > 0)
        .map(Duration::from_millis)
        .unwrap_or(DEFAULT_SNAPSHOT_TIMEOUT)
}

#[cfg(not(debug_assertions))]
fn snapshot_timeout_default() -> Duration {
    DEFAULT_SNAPSHOT_TIMEOUT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_config_resolves_the_database_at_open_time() {
        assert_eq!(ServiceConfig::embedded().db_path, None);
    }

    #[test]
    fn mock_config_uses_memory() {
        assert_eq!(
            ServiceConfig::mock().db_path,
            Some(PathBuf::from(":memory:"))
        );
    }
}
