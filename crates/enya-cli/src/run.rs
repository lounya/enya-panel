use std::path::Path;
use std::time::Duration;

use enya_client::{
    ApiErrorCode, ApiErrorDetails, ApiRequest, ApiResponse, CapabilityValue, Client, ClientError,
    DeviceSelector, connect_or_spawn, resolve_socket_path,
};
use enya_core::CapabilityKind;
use tokio::time::Instant;

use crate::Exit;
use crate::args::{Cli, Command, DaemonCommand, PresetCommand};
use crate::render::{
    format_capability_value, render_capabilities, render_clone_eq, render_info, render_not_running,
    render_presets, render_scan, render_started, render_state, render_status, render_stopped,
    render_tone, render_tools, render_value,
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
        Command::State => {
            let client = connect_or_spawn(&socket).await.map_err(client_exit)?;
            ensure_session(&client, DeviceSelector::Auto).await?;
            let response = client.call(ApiRequest::State).await.map_err(client_exit)?;
            match response {
                ApiResponse::State { state, missing } => {
                    println!("{}", render_state(&state, &missing, json));
                    Ok(())
                }
                _ => Err(Exit::new(1, "unexpected response")),
            }
        }
        Command::Tone => {
            let client = connect_or_spawn(&socket).await.map_err(client_exit)?;
            ensure_session(&client, DeviceSelector::Auto).await?;
            let response = client.call(ApiRequest::Tone).await.map_err(client_exit)?;
            match response {
                ApiResponse::Tone { tone, missing } => {
                    println!("{}", render_tone(&tone, &missing, json));
                    Ok(())
                }
                _ => Err(Exit::new(1, "unexpected response")),
            }
        }
        Command::Tools => {
            let client = connect_or_spawn(&socket).await.map_err(client_exit)?;
            ensure_session(&client, DeviceSelector::Auto).await?;
            let response = client.call(ApiRequest::Tools).await.map_err(client_exit)?;
            match response {
                ApiResponse::Tools { tools, missing } => {
                    println!("{}", render_tools(&tools, &missing, json));
                    Ok(())
                }
                _ => Err(Exit::new(1, "unexpected response")),
            }
        }
        Command::CloneEq => {
            let client = connect_or_spawn(&socket).await.map_err(client_exit)?;
            ensure_session(&client, DeviceSelector::Auto).await?;
            let response = client
                .call(ApiRequest::CloneEq)
                .await
                .map_err(client_exit)?;
            match response {
                ApiResponse::CloneEq { clone_eq, missing } => {
                    println!("{}", render_clone_eq(&clone_eq, &missing, json));
                    Ok(())
                }
                _ => Err(Exit::new(1, "unexpected response")),
            }
        }
        Command::Presets => {
            let client = connect_or_spawn(&socket).await.map_err(client_exit)?;
            ensure_session(&client, DeviceSelector::Auto).await?;
            let response = client
                .call(ApiRequest::Presets)
                .await
                .map_err(client_exit)?;
            match response {
                ApiResponse::Presets { names } => {
                    println!("{}", render_presets(&names, json));
                    Ok(())
                }
                _ => Err(Exit::new(1, "unexpected response")),
            }
        }
        Command::Capabilities => {
            let client = connect_or_spawn(&socket).await.map_err(client_exit)?;
            ensure_session(&client, DeviceSelector::Auto).await?;
            let response = client
                .call(ApiRequest::Capabilities)
                .await
                .map_err(client_exit)?;
            match response {
                ApiResponse::Capabilities {
                    profile_id,
                    hardware_verified,
                    capabilities,
                } => {
                    println!(
                        "{}",
                        render_capabilities(&profile_id, hardware_verified, &capabilities, json)
                    );
                    Ok(())
                }
                _ => Err(Exit::new(1, "unexpected response")),
            }
        }
        Command::Set {
            id,
            value,
            allow_destructive,
        } => {
            let client = connect_or_spawn(&socket).await.map_err(client_exit)?;
            ensure_session(&client, DeviceSelector::Auto).await?;
            let response = client
                .call(ApiRequest::Capabilities)
                .await
                .map_err(client_exit)?;
            let capabilities = match response {
                ApiResponse::Capabilities { capabilities, .. } => capabilities,
                _ => return Err(Exit::new(1, "unexpected response")),
            };
            let view = capabilities
                .iter()
                .find(|view| view.capability.id.0 == id)
                .ok_or_else(|| Exit::new(1, format!("unknown capability: {id}")))?;
            let parsed = parse_capability_value(&view.capability.kind, &value)?;
            let response = client
                .call(ApiRequest::SetCapability {
                    id: view.capability.id.clone(),
                    value: parsed,
                    allow_destructive,
                })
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
        Command::Preset { command } => match command {
            PresetCommand::Select { bank, preset } => {
                let client = connect_or_spawn(&socket).await.map_err(client_exit)?;
                ensure_session(&client, DeviceSelector::Auto).await?;
                let response = client
                    .call(ApiRequest::PresetSelect { bank, preset })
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
            PresetCommand::Rename {
                bank,
                preset,
                name,
                allow_destructive,
            } => {
                let client = connect_or_spawn(&socket).await.map_err(client_exit)?;
                ensure_session(&client, DeviceSelector::Auto).await?;
                let response = client
                    .call(ApiRequest::PresetRename {
                        bank,
                        preset,
                        name,
                        allow_destructive,
                    })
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
        },
    }
}

fn parse_capability_value(kind: &CapabilityKind, raw: &str) -> Result<CapabilityValue, Exit> {
    match kind {
        CapabilityKind::Slider { .. } => raw
            .parse::<i64>()
            .map(CapabilityValue::Integer)
            .map_err(|_| Exit::new(2, format!("expected an integer for a slider, got {raw}"))),
        CapabilityKind::Toggle => match raw {
            "on" | "true" | "1" => Ok(CapabilityValue::Boolean(true)),
            "off" | "false" | "0" => Ok(CapabilityValue::Boolean(false)),
            _ => Err(Exit::new(
                2,
                format!("expected on/off/true/false/1/0 for a toggle, got {raw}"),
            )),
        },
        CapabilityKind::Enum { .. } => Ok(CapabilityValue::Text(raw.to_string())),
        CapabilityKind::Readout { .. } => Err(Exit::new(1, "capability is read-only")),
        _ => Err(Exit::new(1, "capability is not settable")),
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
        ClientError::Unavailable(_)
        | ClientError::Closed
        | ClientError::Timeout
        | ClientError::Spawn(_) => 3,
        _ => 1,
    };
    Exit::new(code, error_message(&error))
}

fn error_message(error: &ClientError) -> String {
    let ClientError::Api(api) = error else {
        return error.to_string();
    };
    if api.code != ApiErrorCode::EffectNotApplied {
        return error.to_string();
    }
    match &api.details {
        Some(ApiErrorDetails::Capability { expected, actual }) => format!(
            "{}: expected {}, actual {}",
            api.message,
            format_capability_value(expected),
            format_capability_value(actual),
        ),
        Some(ApiErrorDetails::ToneSet { expected, actual }) => format!(
            "{}: expected bank {} presets [{}, {}, {}, {}], actual bank {} presets [{}, {}, {}, {}]",
            api.message,
            expected.bank,
            expected.presets[0],
            expected.presets[1],
            expected.presets[2],
            expected.presets[3],
            actual.bank,
            actual.presets[0],
            actual.presets[1],
            actual.presets[2],
            actual.presets[3],
        ),
        Some(ApiErrorDetails::ToneName { expected, actual }) => format!(
            "{}: expected name {}, actual name {}",
            api.message, expected.name, actual.name,
        ),
        Some(ApiErrorDetails::Reason { .. } | ApiErrorDetails::GattCache { .. }) => {
            api.message.clone()
        }
        Some(_) => api.message.clone(),
        None => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_maps_to_exit_three() {
        assert_eq!(client_exit(ClientError::Closed).code, 3);
    }
}
