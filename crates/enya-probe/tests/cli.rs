use clap::Parser;
use enya_probe::{Cli, CliCommand};

#[test]
fn parses_scan_command() {
    let cli = Cli::try_parse_from(["enya-probe", "scan"]).unwrap();
    assert!(matches!(cli.command, CliCommand::Scan { .. }));
}

#[test]
fn parses_get_tone_name() {
    let cli = Cli::try_parse_from([
        "enya-probe",
        "get",
        "preset.tone_name",
        "--name",
        "NEXG SE System",
        "--bank",
        "3",
        "--preset",
        "4",
    ])
    .unwrap();
    match cli.command {
        CliCommand::Get {
            path,
            name,
            bank,
            preset,
        } => {
            assert_eq!(path, "preset.tone_name");
            assert_eq!(name, "NEXG SE System");
            assert_eq!(bank, Some(3));
            assert_eq!(preset, Some(4));
        }
        other => panic!("unexpected command: {other:?}"),
    }
}

#[test]
fn parses_set_console() {
    let cli = Cli::try_parse_from([
        "enya-probe",
        "set",
        "mixer.console",
        "1:2:500",
        "--name",
        "NEXG SE System",
    ])
    .unwrap();
    match cli.command {
        CliCommand::Set { path, value, .. } => {
            assert_eq!(path, "mixer.console");
            assert_eq!(value, "1:2:500");
        }
        other => panic!("unexpected command: {other:?}"),
    }
}
