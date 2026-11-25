#[tokio::main]
async fn main() -> std::process::ExitCode {
    let cli = <enya_cli::Cli as clap::Parser>::parse();
    match enya_cli::run(cli).await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(exit) => {
            if let Some(message) = exit.message {
                eprintln!("{message}");
            }
            std::process::ExitCode::from(exit.code)
        }
    }
}
