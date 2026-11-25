use std::path::Path;
use std::time::Duration;

use enya_client::{
    ApiRequest, ApiResponse, Client, ClientError, DeviceSelector, connect_or_spawn,
    resolve_socket_path,
};
use tokio::time::Instant;

use crate::Exit;
use crate::args::{Cli, Command, DaemonCommand};
use crate::render::{
    render_info, render_not_running, render_scan, render_started, render_status, render_stopped,
    render_value,
};

const STOP_POLL: Duration = Duration::from_millis(50);
const STOP_DEADLINE: Duration = Duration::from_secs(5);

pub async fn run(cli: Cli) -> Result<(), Exit> {
    let Cli {
        socket_path,
        json,
        command,
    } = cli;
    let socket = resolve_socket_path(socket_path.as_deref());
    match command {
        Command::Daemon { command } => match command {
            DaemonCommand::Start => start(&socket, json).await,
            DaemonCommand::Status => status(&socket, json).await,
            DaemonCommand::Stop => stop(&socket, json).await,
        },
        Command::Scan { timeout_ms } => {
            let client = connect_or_spawn(&socket).await.map_err(client_exit)?;
            let response = client
                .call(ApiRequest::Scan { timeout_ms })
                .await
                .map_err(client_exit)?;
            match response {
                ApiResponse::Devices { devices } => {
                    println!("{}", render_scan(&devices, json));
                    Ok(())
                }
                _ => Err(Exit::new(1, "unexpected response")),
            }
        }
        Command::Info { device, name } => {
            let client = connect_or_spawn(&socket).await.map_err(client_exit)?;
            ensure_session(&client, selector(device, name)).await?;
            let response = client.call(ApiRequest::Info).await.map_err(client_exit)?;
            match response {
                ApiResponse::Info { info } => {
                    println!("{}", render_info(&info, json));
                    Ok(())
                }
                _ => Err(Exit::new(1, "unexpected response")),
            }
        }
        Command::Get {
            path,
            bank,
            preset,
            device,
            name,
        } => {
            let client = connect_or_spawn(&socket).await.map_err(client_exit)?;
            ensure_session(&client, selector(device, name)).await?;
            let response = client
                .call(ApiRequest::Get { path, bank, preset })
                .await
                .map_err(client_exit)?;
            match response {
                ApiResponse::Value { value } => {
                    println!("{}", render_value(&value, json));
                    Ok(())
                }
                _ => Err(Exit::new(1, "unexpected response")),
            }
        }
    }
}

async fn start(socket: &Path, json: bool) -> Result<(), Exit> {
    let (client, already) = match Client::connect(socket).await {
        Ok(client) => (client, true),
        Err(ClientError::Unavailable(_)) => {
            let client = connect_or_spawn(socket).await.map_err(client_exit)?;
            (client, false)
        }
        Err(error) => return Err(client_exit(error)),
    };
    let response = client.call(ApiRequest::Status).await.map_err(client_exit)?;
    let ApiResponse::Status { pid, .. } = response else {
        return Err(Exit::new(1, "unexpected response"));
    };
    println!("{}", render_started(socket, pid, already, json));
    Ok(())
}

async fn status(socket: &Path, json: bool) -> Result<(), Exit> {
    let client = match Client::connect(socket).await {
        Ok(client) => client,
        Err(ClientError::Unavailable(_)) => {
            println!("{}", render_not_running(socket, json));
            return Err(Exit {
                code: 3,
                message: None,
            });
        }
        Err(error) => return Err(client_exit(error)),
    };
    let response = client.call(ApiRequest::Status).await.map_err(client_exit)?;
    match response {
        ApiResponse::Status {
            pid,
            connected,
            device,
        } => {
            println!(
                "{}",
                render_status(socket, pid, connected, device.as_ref(), json)
            );
            Ok(())
        }
        _ => Err(Exit::new(1, "unexpected response")),
    }
}

async fn stop(socket: &Path, json: bool) -> Result<(), Exit> {
    let client = match Client::connect(socket).await {
        Ok(client) => client,
        Err(ClientError::Unavailable(_)) => {
            println!("{}", render_stopped(false, json));
            return Ok(());
        }
        Err(error) => return Err(client_exit(error)),
    };
    let shutdown = client.call(ApiRequest::Shutdown);
    tokio::pin!(shutdown);
    let deadline = Instant::now() + STOP_DEADLINE;
    let mut done = false;
    loop {
        if done {
            tokio::time::sleep(STOP_POLL).await;
        } else {
            tokio::select! {
                _ = &mut shutdown => done = true,
                _ = tokio::time::sleep(STOP_POLL) => {}
            }
        }
        if !socket.exists() {
            println!("{}", render_stopped(true, json));
            return Ok(());
        }
        if Instant::now() >= deadline {
            break;
        }
    }
    Err(Exit::new(1, "daemon did not stop"))
}

async fn ensure_session(client: &Client, selector: DeviceSelector) -> Result<(), Exit> {
    let response = client
        .call(ApiRequest::Connect { selector })
        .await
        .map_err(client_exit)?;
    match response {
        ApiResponse::Connected { .. } => Ok(()),
        _ => Err(Exit::new(1, "unexpected response")),
    }
}

fn selector(device: Option<String>, name: Option<String>) -> DeviceSelector {
    if let Some(id) = device {
        DeviceSelector::Id { id }
    } else if let Some(name) = name {
        DeviceSelector::BleName { name }
    } else {
        DeviceSelector::Auto
    }
}

fn client_exit(error: ClientError) -> Exit {
    let code = match &error {
        ClientError::Unavailable(_) | ClientError::Timeout | ClientError::Spawn(_) => 3,
        _ => 1,
    };
    Exit::new(code, error.to_string())
}
