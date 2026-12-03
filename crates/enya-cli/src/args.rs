use std::path::PathBuf;

#[derive(Debug, clap::Parser)]
#[command(name = "enya", version, about = "Enya guitar control panel")]
pub struct Cli {
    #[arg(long, global = true)]
    pub socket_path: Option<PathBuf>,
    #[arg(long, global = true)]
    pub json: bool,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, clap::Subcommand)]
pub enum Command {
    Daemon {
        #[command(subcommand)]
        command: DaemonCommand,
    },
    Scan {
        #[arg(long, default_value_t = 5000)]
        timeout_ms: u64,
    },
    Info {
        #[arg(long, conflicts_with = "name")]
        device: Option<String>,
        #[arg(long)]
        name: Option<String>,
    },
    Get {
        path: String,
        #[arg(long)]
        bank: Option<u8>,
        #[arg(long)]
        preset: Option<u8>,
        #[arg(long, conflicts_with = "name")]
        device: Option<String>,
        #[arg(long)]
        name: Option<String>,
    },
    State,
    Tone {
        #[command(flatten)]
        device: DeviceArgs,
    },
    Tools,
    CloneEq,
    Presets {
        #[command(flatten)]
        device: DeviceArgs,
    },
    Capabilities,
    Set {
        id: String,
        value: String,
        #[arg(long)]
        allow_destructive: bool,
    },
    Preset {
        #[command(subcommand)]
        command: PresetCommand,
    },
    Library {
        #[command(subcommand)]
        command: LibraryCommand,
    },
    Factory {
        #[command(subcommand)]
        command: FactoryCommand,
    },
}

#[derive(Debug, clap::Subcommand)]
pub enum DaemonCommand {
    Start,
    Status,
    Stop,
}

#[derive(Debug, Default, clap::Args)]
pub struct DeviceArgs {
    #[arg(long, conflicts_with = "ble_name")]
    pub device: Option<String>,
    #[arg(long = "ble-name")]
    pub ble_name: Option<String>,
}

#[derive(Debug, clap::Subcommand)]
pub enum PresetCommand {
    Select {
        #[arg(long)]
        bank: u8,
        #[arg(long)]
        preset: u8,
        #[command(flatten)]
        device: DeviceArgs,
    },
    Rename {
        #[arg(long)]
        bank: u8,
        #[arg(long)]
        preset: u8,
        #[arg(long)]
        name: String,
        #[arg(long)]
        allow_destructive: bool,
        #[command(flatten)]
        device: DeviceArgs,
    },
    Pull {
        #[arg(long)]
        bank: u8,
        #[arg(long)]
        preset: u8,
        #[command(flatten)]
        device: DeviceArgs,
    },
    Push {
        #[arg(long)]
        id: String,
        #[arg(long)]
        bank: u8,
        #[arg(long)]
        preset: u8,
        #[arg(long)]
        allow_destructive: bool,
        #[command(flatten)]
        device: DeviceArgs,
    },
}

#[derive(Debug, clap::Subcommand)]
pub enum FactoryCommand {
    List,
    #[command(group = clap::ArgGroup::new("scope").required(true).args(["bank", "all"]))]
    Restore {
        #[arg(
            long,
            value_parser = clap::value_parser!(u8).range(0..=3),
            conflicts_with = "all"
        )]
        bank: Option<u8>,
        #[arg(
            long,
            value_parser = clap::value_parser!(u8).range(0..=4),
            requires = "bank",
            conflicts_with = "all"
        )]
        preset: Option<u8>,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        allow_destructive: bool,
        #[command(flatten)]
        device: DeviceArgs,
    },
}

#[derive(Debug, clap::Subcommand)]
pub enum LibraryCommand {
    List {
        #[arg(long, default_value_t = 0)]
        offset: u32,
        #[arg(long)]
        limit: Option<u32>,
    },
    Get {
        id: String,
    },
    Rename {
        id: String,
        name: String,
    },
    Copy {
        id: String,
    },
    Delete {
        id: String,
        #[arg(long)]
        allow_destructive: bool,
    },
    Import {
        file: PathBuf,
    },
    Export {
        file: PathBuf,
        #[arg(long = "id")]
        ids: Vec<String>,
        #[arg(long)]
        force: bool,
    },
    Create {
        #[arg(long)]
        name: String,
        #[arg(long)]
        tone: Option<PathBuf>,
    },
    Update {
        id: String,
        #[arg(long)]
        tone: PathBuf,
        #[arg(long)]
        expected_updated_at: Option<String>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn parses_all_daemon_commands() {
        let start = Cli::try_parse_from(["enya", "daemon", "start"]).unwrap();
        assert!(matches!(
            start.command,
            Command::Daemon {
                command: DaemonCommand::Start
            }
        ));
        let status = Cli::try_parse_from(["enya", "daemon", "status"]).unwrap();
        assert!(matches!(
            status.command,
            Command::Daemon {
                command: DaemonCommand::Status
            }
        ));
        let stop = Cli::try_parse_from(["enya", "daemon", "stop"]).unwrap();
        assert!(matches!(
            stop.command,
            Command::Daemon {
                command: DaemonCommand::Stop
            }
        ));
    }

    #[test]
    fn parses_scan_with_timeout_and_json() {
        let cli = Cli::try_parse_from(["enya", "scan", "--timeout-ms", "1000", "--json"]).unwrap();
        assert!(cli.json);
        assert!(matches!(cli.command, Command::Scan { timeout_ms: 1000 }));
    }

    #[test]
    fn parses_global_socket_path_before_and_after_subcommand() {
        let before = Cli::try_parse_from(["enya", "--socket-path", "/tmp/a.sock", "scan"]).unwrap();
        assert_eq!(before.socket_path, Some(PathBuf::from("/tmp/a.sock")));
        let after = Cli::try_parse_from(["enya", "scan", "--socket-path", "/tmp/b.sock"]).unwrap();
        assert_eq!(after.socket_path, Some(PathBuf::from("/tmp/b.sock")));
    }

    #[test]
    fn parses_info_and_get_selectors() {
        let info = Cli::try_parse_from(["enya", "info", "--device", "abc"]).unwrap();
        assert!(matches!(
            info.command,
            Command::Info {
                device: Some(_),
                name: None
            }
        ));
        let info = Cli::try_parse_from(["enya", "info", "--name", "NEXG SE"]).unwrap();
        assert!(matches!(
            info.command,
            Command::Info {
                device: None,
                name: Some(_)
            }
        ));
        let get = Cli::try_parse_from(["enya", "get", "mixer.console", "--device", "abc"]).unwrap();
        assert!(matches!(
            get.command,
            Command::Get {
                device: Some(_),
                name: None,
                ..
            }
        ));
        let get =
            Cli::try_parse_from(["enya", "get", "mixer.console", "--name", "NEXG SE"]).unwrap();
        assert!(matches!(
            get.command,
            Command::Get {
                device: None,
                name: Some(_),
                ..
            }
        ));
    }

    #[test]
    fn device_and_name_conflict() {
        assert!(Cli::try_parse_from(["enya", "info", "--device", "a", "--name", "b"]).is_err());
        assert!(Cli::try_parse_from(["enya", "get", "p", "--device", "a", "--name", "b"]).is_err());
    }

    #[test]
    fn parses_library_commands() {
        let list =
            Cli::try_parse_from(["enya", "library", "list", "--offset", "20", "--limit", "50"])
                .unwrap();
        assert!(matches!(
            list.command,
            Command::Library {
                command: LibraryCommand::List {
                    offset: 20,
                    limit: Some(50)
                }
            }
        ));

        let export = Cli::try_parse_from([
            "enya", "library", "export", "out.json", "--id", "a", "--id", "b", "--force",
        ])
        .unwrap();
        assert!(matches!(
            export.command,
            Command::Library {
                command: LibraryCommand::Export { ids, force: true, .. }
            } if ids == vec!["a".to_string(), "b".to_string()]
        ));
    }

    #[test]
    fn parses_preset_pull_and_push() {
        let pull = Cli::try_parse_from(["enya", "preset", "pull", "--bank", "1", "--preset", "0"])
            .unwrap();
        assert!(matches!(
            pull.command,
            Command::Preset {
                command: PresetCommand::Pull {
                    bank: 1,
                    preset: 0,
                    ..
                }
            }
        ));

        let push = Cli::try_parse_from([
            "enya",
            "preset",
            "push",
            "--id",
            "id-1",
            "--bank",
            "1",
            "--preset",
            "2",
            "--allow-destructive",
        ])
        .unwrap();
        assert!(matches!(
            push.command,
            Command::Preset {
                command: PresetCommand::Push {
                    id,
                    bank: 1,
                    preset: 2,
                    allow_destructive: true,
                    ..
                }
            } if id == "id-1"
        ));
    }

    #[test]
    fn parses_preset_rename_with_selector_and_slot_name() {
        let rename = Cli::try_parse_from([
            "enya",
            "preset",
            "rename",
            "--bank",
            "1",
            "--preset",
            "2",
            "--name",
            "Solo",
            "--ble-name",
            "NEXG2 System",
            "--allow-destructive",
        ])
        .unwrap();
        match rename.command {
            Command::Preset {
                command:
                    PresetCommand::Rename {
                        name,
                        device,
                        allow_destructive,
                        ..
                    },
            } => {
                assert_eq!(name, "Solo");
                assert_eq!(device.ble_name.as_deref(), Some("NEXG2 System"));
                assert_eq!(device.device, None);
                assert!(allow_destructive);
            }
            other => panic!("unexpected command: {other:?}"),
        }

        assert!(
            Cli::try_parse_from([
                "enya",
                "preset",
                "rename",
                "--bank",
                "1",
                "--preset",
                "2",
                "--name",
                "Solo",
                "--device",
                "abc",
                "--ble-name",
                "NEXG2 System",
            ])
            .is_err(),
            "device and ble-name must conflict"
        );
    }

    #[test]
    fn parses_factory_list_and_restore_forms() {
        let list = Cli::try_parse_from(["enya", "factory", "list"]).unwrap();
        assert!(matches!(
            list.command,
            Command::Factory {
                command: FactoryCommand::List
            }
        ));

        let bank = Cli::try_parse_from(["enya", "factory", "restore", "--bank", "1"]).unwrap();
        match bank.command {
            Command::Factory {
                command:
                    FactoryCommand::Restore {
                        bank,
                        preset,
                        all,
                        allow_destructive,
                        device,
                    },
            } => {
                assert_eq!(bank, Some(1));
                assert_eq!(preset, None);
                assert!(!all);
                assert!(!allow_destructive);
                assert_eq!(device.device, None);
                assert_eq!(device.ble_name, None);
            }
            other => panic!("unexpected command: {other:?}"),
        }

        let slot = Cli::try_parse_from([
            "enya",
            "factory",
            "restore",
            "--bank",
            "3",
            "--preset",
            "2",
            "--allow-destructive",
            "--device",
            "X",
        ])
        .unwrap();
        match slot.command {
            Command::Factory {
                command:
                    FactoryCommand::Restore {
                        bank,
                        preset,
                        allow_destructive,
                        device,
                        ..
                    },
            } => {
                assert_eq!(bank, Some(3));
                assert_eq!(preset, Some(2));
                assert!(allow_destructive);
                assert_eq!(device.device.as_deref(), Some("X"));
            }
            other => panic!("unexpected command: {other:?}"),
        }

        let all = Cli::try_parse_from([
            "enya",
            "factory",
            "restore",
            "--all",
            "--allow-destructive",
            "--ble-name",
            "NEXG SE System",
        ])
        .unwrap();
        match all.command {
            Command::Factory {
                command:
                    FactoryCommand::Restore {
                        bank,
                        preset,
                        all,
                        allow_destructive,
                        device,
                    },
            } => {
                assert_eq!(bank, None);
                assert_eq!(preset, None);
                assert!(all);
                assert!(allow_destructive);
                assert_eq!(device.ble_name.as_deref(), Some("NEXG SE System"));
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn factory_restore_rejects_preset_without_bank() {
        assert!(
            Cli::try_parse_from(["enya", "factory", "restore", "--preset", "2"]).is_err(),
            "--preset must require --bank"
        );
    }

    #[test]
    fn factory_restore_rejects_bank_with_all() {
        assert!(
            Cli::try_parse_from(["enya", "factory", "restore", "--bank", "1", "--all"]).is_err(),
            "--bank and --all must conflict"
        );
    }

    #[test]
    fn parses_library_create_and_update() {
        let create = Cli::try_parse_from([
            "enya",
            "library",
            "create",
            "--name",
            "New",
            "--tone",
            "/tmp/tone.json",
        ])
        .unwrap();
        match create.command {
            Command::Library {
                command: LibraryCommand::Create { name, tone },
            } => {
                assert_eq!(name, "New");
                assert_eq!(tone, Some(PathBuf::from("/tmp/tone.json")));
            }
            other => panic!("unexpected command: {other:?}"),
        }

        let update = Cli::try_parse_from([
            "enya",
            "library",
            "update",
            "id-1",
            "--tone",
            "/tmp/tone.json",
            "--expected-updated-at",
            "2026-11-29T12:00:00Z",
        ])
        .unwrap();
        match update.command {
            Command::Library {
                command:
                    LibraryCommand::Update {
                        id,
                        tone,
                        expected_updated_at,
                    },
            } => {
                assert_eq!(id, "id-1");
                assert_eq!(tone, PathBuf::from("/tmp/tone.json"));
                assert_eq!(expected_updated_at.as_deref(), Some("2026-11-29T12:00:00Z"));
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }
}
