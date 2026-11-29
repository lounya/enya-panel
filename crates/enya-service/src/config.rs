use enya_ble_api::transport::TransportTimeouts;
use std::time::Duration;

#[derive(Debug, Clone, Copy)]
pub struct ServiceConfig {
    pub command_map_toml: &'static str,
    pub profiles_toml: &'static str,
    pub default_scan_timeout: Duration,
    pub executor_timeout: Duration,
    pub transport_timeouts: TransportTimeouts,
}

impl ServiceConfig {
    pub fn embedded() -> Self {
        Self {
            command_map_toml: include_str!("../../../docs/protocols/nexg2/commands.toml"),
            profiles_toml: include_str!("../../../docs/protocols/models.toml"),
            default_scan_timeout: Duration::from_secs(5),
            executor_timeout: Duration::from_secs(15),
            transport_timeouts: TransportTimeouts {
                connect: Duration::from_secs(10),
                discover: Duration::from_secs(5),
                subscribe: Duration::from_secs(5),
            },
        }
    }

    #[cfg(any(test, debug_assertions))]
    pub fn mock() -> Self {
        Self {
            command_map_toml: include_str!("mock_commands.toml"),
            // The embedded profiles stay unverified until the hardware prologue,
            // so the mock uses the test copy with nexg2/0 marked verified.
            profiles_toml: include_str!("../tests/fixtures/stage2-models-verified.toml"),
            ..Self::embedded()
        }
    }
}
