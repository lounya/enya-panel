use clap::Parser;
use enya_probe::{Cli, CliCommand, ProbeError, run_write_raw};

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
            json,
        } => {
            assert_eq!(path, "preset.tone_name");
            assert_eq!(name, "NEXG SE System");
            assert_eq!(bank, Some(3));
            assert_eq!(preset, Some(4));
            assert!(!json);
        }
        other => panic!("unexpected command: {other:?}"),
    }
}

#[test]
fn parses_get_json_and_dump() {
    let get = Cli::try_parse_from([
        "enya-probe",
        "get",
        "preset.tone_set",
        "--name",
        "NEXG2 System",
        "--json",
    ])
    .unwrap();
    assert!(matches!(get.command, CliCommand::Get { json: true, .. }));
    let dump = Cli::try_parse_from([
        "enya-probe",
        "dump",
        "--name",
        "NEXG2 System",
        "--out",
        "/tmp/dump.json",
    ])
    .unwrap();
    assert!(matches!(dump.command, CliCommand::Dump { .. }));
}

#[test]
fn parses_write_raw() {
    let cli = Cli::try_parse_from([
        "enya-probe",
        "write-raw",
        "--opcode",
        "0x0032",
        "--payload",
        "00 00 00 44 72 65 61 64",
        "--name",
        "NEXG2 System",
        "--wait-ms",
        "500",
    ])
    .unwrap();
    match cli.command {
        CliCommand::WriteRaw {
            opcode,
            payload,
            name,
            wait_ms,
            ..
        } => {
            assert_eq!(opcode, "0x0032");
            assert_eq!(payload, "00 00 00 44 72 65 61 64");
            assert_eq!(name, "NEXG2 System");
            assert_eq!(wait_ms, 500);
        }
        other => panic!("unexpected command: {other:?}"),
    }
}

#[test]
fn parses_write_raw_allow_destructive() {
    let cli = Cli::try_parse_from([
        "enya-probe",
        "write-raw",
        "--opcode",
        "0022",
        "--name",
        "NEXG2 System",
        "--allow-destructive",
    ])
    .unwrap();
    assert!(matches!(
        cli.command,
        CliCommand::WriteRaw {
            allow_destructive: true,
            ..
        }
    ));
}

#[tokio::test]
async fn write_raw_rejects_a_destructive_opcode_without_the_flag() {
    let error = run_write_raw("0022", "0102", "NEXG2 System", 0, false)
        .await
        .unwrap_err();
    assert!(matches!(error, ProbeError::InvalidValue(_)));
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
