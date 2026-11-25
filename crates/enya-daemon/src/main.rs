#[tokio::main]
async fn main() -> std::process::ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let args = <enya_daemon::Args as clap::Parser>::parse();
    match enya_daemon::run(args).await {
        Ok(_) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("enya-daemon: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
