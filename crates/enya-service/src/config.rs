use std::time::Duration;

#[derive(Debug, Clone, Copy)]
pub struct ServiceConfig {
    pub command_map_toml: &'static str,
    pub profiles_toml: &'static str,
    pub default_scan_timeout: Duration,
    pub executor_timeout: Duration,
}

impl ServiceConfig {
    pub fn embedded() -> Self {
        Self {
            command_map_toml: include_str!("../../../docs/protocols/nexg2/commands.toml"),
            profiles_toml: include_str!("../../../docs/protocols/models.toml"),
            default_scan_timeout: Duration::from_secs(5),
            executor_timeout: Duration::from_secs(15),
        }
    }

    #[cfg(any(test, debug_assertions))]
    pub fn mock() -> Self {
        Self {
            command_map_toml: include_str!("mock_commands.toml"),
            ..Self::embedded()
        }
    }
}
