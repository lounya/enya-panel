use clap::Parser;
use enya_probe::{Cli, CliCommand, ExperimentCommand, ProbeError};

#[tokio::main]
async fn main() -> Result<(), ProbeError> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let cli = Cli::parse();
    match cli.command {
        CliCommand::Scan { timeout_ms } => enya_probe::run_scan(timeout_ms).await,
        CliCommand::Probe { name } => enya_probe::run_probe(&name).await,
        CliCommand::Info { name } => enya_probe::run_info(&name).await,
        CliCommand::Get {
            path,
            name,
            bank,
            preset,
            json,
        } => enya_probe::run_get(&path, &name, bank, preset, json).await,
        CliCommand::Dump { name, out } => enya_probe::run_dump(&name, &out).await,
        CliCommand::Experiment { name, experiment } => match experiment {
            ExperimentCommand::StateReads => enya_probe::run_experiment_state_reads(&name).await,
            ExperimentCommand::Mixer => enya_probe::run_experiment_mixer(&name).await,
            ExperimentCommand::ToneSet => enya_probe::run_experiment_tone_set(&name).await,
        },
        CliCommand::Set {
            path,
            value,
            name,
            allow_destructive,
        } => enya_probe::run_set(&path, &value, &name, allow_destructive).await,
        CliCommand::WriteRaw {
            opcode,
            payload,
            name,
            wait_ms,
            allow_destructive,
        } => enya_probe::run_write_raw(&opcode, &payload, &name, wait_ms, allow_destructive).await,
        CliCommand::Replay { path } => {
            let output = enya_probe::run_replay(&path)?;
            for event in &output.events {
                println!("{event:?}");
            }
            Ok(())
        }
    }
}
