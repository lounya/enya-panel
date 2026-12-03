use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use enya_client::{
    ApiErrorCode, ApiErrorDetails, ApiRequest, ApiResponse, CapabilityValue, Client, ClientError,
    DeviceSelector, FactoryPresetDevice, FactoryPresetSummary, FactoryRestoreResult,
    LibraryPresetSummary, connect_or_spawn, resolve_socket_path,
};
use enya_core::{CapabilityKind, ToneState};
use serde::Serialize;
use tokio::time::Instant;

use crate::Exit;
use crate::args::{
    Cli, Command, DaemonCommand, DeviceArgs, FactoryCommand, LibraryCommand, PresetCommand,
};
use crate::render::{
    format_capability_value, render_capabilities, render_clone_eq, render_factory_batch,
    render_factory_list, render_info, render_library_copy, render_library_export,
    render_library_import, render_library_list, render_library_preset, render_library_push,
    render_library_rename, render_not_running, render_presets, render_scan, render_started,
    render_state, render_status, render_stopped, render_tone, render_tools, render_value,
};

const STOP_POLL: Duration = Duration::from_millis(50);
const STOP_DEADLINE: Duration = Duration::from_secs(5);
const PRESET_TRANSFER_TIMEOUT: Duration = Duration::from_secs(600);

#[derive(Debug, Serialize)]
pub struct FactoryListOutput {
    pub device: FactoryPresetDevice,
    pub presets: Vec<FactoryPresetSummary>,
    pub writes_verified: bool,
}

#[derive(Debug, Serialize)]
pub struct FactoryBatchReport {
    pub restored: Vec<FactoryRestoreResult>,
    pub failed: Option<FactoryFailure>,
}

#[derive(Debug, Serialize)]
pub struct FactoryFailure {
    pub stage: FactoryFailureStage,
    pub bank: Option<u8>,
    pub preset: Option<u8>,
    pub error: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FactoryFailureStage {
    Preflight,
    Slot,
}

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
        Command::Tone { device } => {
            let client = connect_or_spawn(&socket).await.map_err(client_exit)?;
            ensure_session(&client, selector(device.device, device.ble_name)).await?;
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
        Command::Presets { device } => {
            let client = connect_or_spawn(&socket).await.map_err(client_exit)?;
            ensure_session(&client, selector(device.device, device.ble_name)).await?;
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
            PresetCommand::Select {
                bank,
                preset,
                device,
            } => {
                let client = connect_or_spawn(&socket).await.map_err(client_exit)?;
                ensure_session(&client, selector(device.device, device.ble_name)).await?;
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
                device,
            } => {
                let client = connect_or_spawn(&socket).await.map_err(client_exit)?;
                ensure_session(&client, selector(device.device, device.ble_name)).await?;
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
            PresetCommand::Pull {
                bank,
                preset,
                device,
            } => {
                let client = connect_or_spawn(&socket).await.map_err(client_exit)?;
                ensure_session(&client, selector(device.device, device.ble_name)).await?;
                eprintln!("pull will switch the guitar to bank {bank} preset {preset}");
                let response = client
                    .call_with_timeout(
                        ApiRequest::PresetPull { bank, preset },
                        PRESET_TRANSFER_TIMEOUT,
                    )
                    .await
                    .map_err(client_exit)?;
                match response {
                    ApiResponse::PresetPull { preset } => {
                        println!("{}", render_library_preset(&preset, json));
                        Ok(())
                    }
                    _ => Err(Exit::new(1, "unexpected response")),
                }
            }
            PresetCommand::Push {
                id,
                bank,
                preset,
                allow_destructive,
                device,
            } => {
                let client = connect_or_spawn(&socket).await.map_err(client_exit)?;
                ensure_session(&client, selector(device.device, device.ble_name)).await?;
                let response = client
                    .call_with_timeout(
                        ApiRequest::PresetPush {
                            id,
                            bank,
                            preset,
                            allow_destructive,
                        },
                        PRESET_TRANSFER_TIMEOUT,
                    )
                    .await
                    .map_err(client_exit)?;
                match response {
                    ApiResponse::PresetPush { result } => {
                        println!("{}", render_library_push(&result, json));
                        Ok(())
                    }
                    _ => Err(Exit::new(1, "unexpected response")),
                }
            }
        },
        Command::Library { command } => {
            let client = connect_or_spawn(&socket).await.map_err(client_exit)?;
            run_library(&client, command, json).await
        }
        Command::Factory { command } => run_factory(&socket, command, json).await,
    }
}

pub async fn run_factory(socket: &Path, command: FactoryCommand, json: bool) -> Result<(), Exit> {
    match command {
        FactoryCommand::List => {
            let client = connect_or_spawn(socket).await.map_err(client_exit)?;
            let response = client
                .call(ApiRequest::FactoryPresets)
                .await
                .map_err(client_exit)?;
            let ApiResponse::FactoryPresets {
                device,
                presets,
                writes_verified,
            } = response
            else {
                return Err(Exit::new(1, "unexpected response"));
            };
            let output = FactoryListOutput {
                device,
                presets,
                writes_verified,
            };
            println!("{}", render_factory_list(&output, json));
            Ok(())
        }
        FactoryCommand::Restore {
            bank,
            preset,
            all,
            allow_destructive,
            device,
        } => {
            restore_factory(
                socket,
                factory_slots(bank, preset, all),
                allow_destructive,
                device,
                json,
            )
            .await
        }
    }
}

async fn restore_factory(
    socket: &Path,
    slots: Vec<(u8, u8)>,
    allow_destructive: bool,
    device: DeviceArgs,
    json: bool,
) -> Result<(), Exit> {
    let total = slots.len();
    if !allow_destructive {
        return Err(factory_preflight_failure(
            json,
            total,
            "restore requires --allow-destructive".into(),
        ));
    }
    let client = match connect_or_spawn(socket).await {
        Ok(client) => client,
        Err(error) => return Err(factory_preflight_exit(json, total, client_exit(error))),
    };
    if let Err(exit) = ensure_session(&client, selector(device.device, device.ble_name)).await {
        return Err(factory_preflight_exit(json, total, exit));
    }
    let catalog = match client.call(ApiRequest::FactoryPresets).await {
        Ok(ApiResponse::FactoryPresets {
            device,
            presets,
            writes_verified,
        }) => Some((device, presets, writes_verified)),
        Ok(_) => None,
        Err(error) => return Err(factory_preflight_exit(json, total, client_exit(error))),
    };
    let Some((catalog_device, catalog_presets, writes_verified)) = catalog else {
        return Err(factory_preflight_failure(
            json,
            total,
            "unexpected response".into(),
        ));
    };
    if !writes_verified {
        return Err(factory_preflight_failure(
            json,
            total,
            "factory writes are not verified".into(),
        ));
    }
    let capabilities = match client.call(ApiRequest::Capabilities).await {
        Ok(ApiResponse::Capabilities {
            hardware_verified, ..
        }) => hardware_verified,
        Ok(_) => {
            return Err(factory_preflight_failure(
                json,
                total,
                "unexpected response".into(),
            ));
        }
        Err(error) => return Err(factory_preflight_exit(json, total, client_exit(error))),
    };
    if !capabilities {
        return Err(factory_preflight_failure(
            json,
            total,
            "hardware is not verified".into(),
        ));
    }
    let info = match client.call(ApiRequest::Info).await {
        Ok(ApiResponse::Info { info }) => info,
        Ok(_) => {
            return Err(factory_preflight_failure(
                json,
                total,
                "unexpected response".into(),
            ));
        }
        Err(error) => return Err(factory_preflight_exit(json, total, client_exit(error))),
    };
    if info.version.device_name != catalog_device.model
        || info.version.device_version != catalog_device.firmware
    {
        return Err(factory_preflight_failure(
            json,
            total,
            "device does not match the factory catalog".into(),
        ));
    }
    if info.active_state != Some(1) {
        return Err(factory_preflight_failure(
            json,
            total,
            "the guitar is not in the active state".into(),
        ));
    }
    let names: HashMap<(u8, u8), String> = catalog_presets
        .into_iter()
        .map(|preset| ((preset.bank, preset.preset), preset.name))
        .collect();
    let mut restored = Vec::new();
    for (index, (bank, preset)) in slots.iter().copied().enumerate() {
        let name = names
            .get(&(bank, preset))
            .cloned()
            .unwrap_or_else(|| format!("#{}", index + 1));
        eprintln!(
            "restoring {}/{}: {} ({}:{})",
            index + 1,
            total,
            name,
            bank + 1,
            preset + 1
        );
        let response = client
            .call_with_timeout(
                ApiRequest::FactoryRestore {
                    bank,
                    preset,
                    allow_destructive,
                },
                PRESET_TRANSFER_TIMEOUT,
            )
            .await;
        match response {
            Ok(ApiResponse::FactoryRestore { result }) => restored.push(result),
            Ok(_) => {
                return Err(factory_slot_failure(
                    json,
                    total,
                    restored,
                    bank,
                    preset,
                    "unexpected response".into(),
                    1,
                ));
            }
            Err(error) => {
                let message = slot_error_text(&error);
                let code = client_exit_code(&error);
                return Err(factory_slot_failure(
                    json, total, restored, bank, preset, message, code,
                ));
            }
        }
    }
    let report = FactoryBatchReport {
        restored,
        failed: None,
    };
    println!("{}", render_factory_batch(&report, total, json));
    Ok(())
}

fn factory_slots(bank: Option<u8>, preset: Option<u8>, all: bool) -> Vec<(u8, u8)> {
    if all {
        (0u8..=3)
            .flat_map(|bank| (0u8..=4).map(move |preset| (bank, preset)))
            .collect()
    } else if let Some(bank) = bank {
        match preset {
            Some(preset) => vec![(bank, preset)],
            None => (0u8..=4).map(|preset| (bank, preset)).collect(),
        }
    } else {
        Vec::new()
    }
}

fn factory_preflight_failure(json: bool, total: usize, error: String) -> Exit {
    factory_preflight_exit(json, total, Exit::new(1, error))
}

fn factory_preflight_exit(json: bool, total: usize, exit: Exit) -> Exit {
    let report = FactoryBatchReport {
        restored: Vec::new(),
        failed: Some(FactoryFailure {
            stage: FactoryFailureStage::Preflight,
            bank: None,
            preset: None,
            error: exit.message.clone().unwrap_or_default(),
        }),
    };
    println!("{}", render_factory_batch(&report, total, json));
    exit
}

fn factory_slot_failure(
    json: bool,
    total: usize,
    restored: Vec<FactoryRestoreResult>,
    bank: u8,
    preset: u8,
    error: String,
    code: u8,
) -> Exit {
    let report = FactoryBatchReport {
        restored,
        failed: Some(FactoryFailure {
            stage: FactoryFailureStage::Slot,
            bank: Some(bank),
            preset: Some(preset),
            error: error.clone(),
        }),
    };
    println!("{}", render_factory_batch(&report, total, json));
    Exit::new(code, error)
}

fn slot_error_text(error: &ClientError) -> String {
    if matches!(error, ClientError::Timeout) {
        return "the daemon may still be writing this slot; wait and rerun".into();
    }
    let ClientError::Api(api) = error else {
        return error_message(error);
    };
    if api.code == ApiErrorCode::Timeout {
        return "the daemon may still be writing this slot; wait and rerun".into();
    }
    if let Some(ApiErrorDetails::Reason { reason }) = &api.details
        && reason == "library.transfer_in_progress"
    {
        return "the daemon is still writing the previous slot; wait and rerun".into();
    }
    error_message(error)
}

async fn run_library(client: &Client, command: LibraryCommand, json: bool) -> Result<(), Exit> {
    match command {
        LibraryCommand::List { offset, limit } => {
            let (presets, total) = match limit {
                Some(limit) => match client
                    .call(ApiRequest::LibraryList { offset, limit })
                    .await
                    .map_err(client_exit)?
                {
                    ApiResponse::LibraryList { presets, total } => (presets, total),
                    _ => return Err(Exit::new(1, "unexpected response")),
                },
                None => library_pages(client, offset).await?,
            };
            println!("{}", render_library_list(&presets, total, json));
            Ok(())
        }
        LibraryCommand::Get { id } => {
            let response = client
                .call(ApiRequest::LibraryGet { id })
                .await
                .map_err(client_exit)?;
            match response {
                ApiResponse::LibraryPreset { preset } => {
                    println!("{}", render_library_preset(&preset, json));
                    Ok(())
                }
                _ => Err(Exit::new(1, "unexpected response")),
            }
        }
        LibraryCommand::Rename { id, name } => {
            let response = client
                .call(ApiRequest::LibraryRename { id, name })
                .await
                .map_err(client_exit)?;
            match response {
                ApiResponse::LibraryRename { preset } => {
                    println!("{}", render_library_rename(&preset, json));
                    Ok(())
                }
                _ => Err(Exit::new(1, "unexpected response")),
            }
        }
        LibraryCommand::Copy { id } => {
            let response = client
                .call(ApiRequest::LibraryCopy { id })
                .await
                .map_err(client_exit)?;
            match response {
                ApiResponse::LibraryCopy { preset } => {
                    println!("{}", render_library_copy(&preset, json));
                    Ok(())
                }
                _ => Err(Exit::new(1, "unexpected response")),
            }
        }
        LibraryCommand::Delete {
            id,
            allow_destructive,
        } => {
            let response = client
                .call(ApiRequest::LibraryDelete {
                    id,
                    allow_destructive,
                })
                .await
                .map_err(client_exit)?;
            match response {
                ApiResponse::Ok => {
                    println!("{}", if json { r#"{"type":"ok"}"# } else { "deleted" });
                    Ok(())
                }
                _ => Err(Exit::new(1, "unexpected response")),
            }
        }
        LibraryCommand::Import { file } => {
            let path = absolute_path(&file)?;
            let response = client
                .call(ApiRequest::LibraryImport { path })
                .await
                .map_err(client_exit)?;
            match response {
                ApiResponse::LibraryImport { result } => {
                    println!("{}", render_library_import(&result, json));
                    Ok(())
                }
                _ => Err(Exit::new(1, "unexpected response")),
            }
        }
        LibraryCommand::Export { file, ids, force } => {
            let path = absolute_path(&file)?;
            let ids = if ids.is_empty() { None } else { Some(ids) };
            let response = client
                .call(ApiRequest::LibraryExport {
                    path,
                    ids,
                    overwrite: force,
                })
                .await
                .map_err(client_exit)?;
            match response {
                ApiResponse::LibraryExport { exported } => {
                    println!("{}", render_library_export(exported, json));
                    Ok(())
                }
                _ => Err(Exit::new(1, "unexpected response")),
            }
        }
        LibraryCommand::Create { name, tone } => {
            let tone = match tone {
                Some(path) => Some(read_tone(&path)?),
                None => None,
            };
            let response = client
                .call(ApiRequest::LibraryCreate { name, tone })
                .await
                .map_err(client_exit)?;
            match response {
                ApiResponse::LibraryPreset { preset } => {
                    println!("{}", render_library_preset(&preset, json));
                    Ok(())
                }
                _ => Err(Exit::new(1, "unexpected response")),
            }
        }
        LibraryCommand::Update {
            id,
            tone,
            expected_updated_at,
        } => {
            let tone = read_tone(&tone)?;
            let response = client
                .call(ApiRequest::LibraryUpdate {
                    id,
                    tone,
                    expected_updated_at,
                })
                .await
                .map_err(client_exit)?;
            match response {
                ApiResponse::LibraryPreset { preset } => {
                    println!("{}", render_library_preset(&preset, json));
                    Ok(())
                }
                _ => Err(Exit::new(1, "unexpected response")),
            }
        }
    }
}

async fn library_pages(
    client: &Client,
    offset: u32,
) -> Result<(Vec<LibraryPresetSummary>, u32), Exit> {
    let mut all = Vec::new();
    let mut next = offset;
    let mut fetched = 0u32;
    loop {
        let response = client
            .call(ApiRequest::LibraryList {
                offset: next,
                limit: 500,
            })
            .await
            .map_err(client_exit)?;
        let ApiResponse::LibraryList { presets, total } = response else {
            return Err(Exit::new(1, "unexpected response"));
        };
        let received = presets.len() as u32;
        all.extend(presets);
        fetched += received;
        if received == 0 || offset.saturating_add(fetched) >= total {
            return Ok((all, total));
        }
        next = next.saturating_add(received);
    }
}

fn absolute_path(path: &Path) -> Result<String, Exit> {
    let absolute = std::path::absolute(path)
        .map_err(|error| Exit::new(1, format!("invalid path {}: {error}", path.display())))?;
    absolute
        .to_str()
        .map(str::to_string)
        .ok_or_else(|| Exit::new(1, "path is not valid UTF-8"))
}

fn read_tone(path: &Path) -> Result<ToneState, Exit> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| Exit::new(1, format!("{}: {error}", path.display())))?;
    serde_json::from_str(&text)
        .map_err(|error| Exit::new(1, format!("{}: {error}", path.display())))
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
    Exit::new(client_exit_code(&error), error_message(&error))
}

fn client_exit_code(error: &ClientError) -> u8 {
    match error {
        ClientError::Unavailable(_)
        | ClientError::Closed
        | ClientError::Timeout
        | ClientError::Spawn(_) => 3,
        _ => 1,
    }
}

fn error_message(error: &ClientError) -> String {
    let ClientError::Api(api) = error else {
        return error.to_string();
    };
    match &api.details {
        Some(ApiErrorDetails::Capability { expected, actual })
            if api.code == ApiErrorCode::EffectNotApplied =>
        {
            format!(
                "{}: expected {}, actual {}",
                api.message,
                format_capability_value(expected),
                format_capability_value(actual),
            )
        }
        Some(ApiErrorDetails::ToneSet { expected, actual })
            if api.code == ApiErrorCode::EffectNotApplied =>
        {
            format!(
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
            )
        }
        Some(ApiErrorDetails::ToneName { expected, actual })
            if api.code == ApiErrorCode::EffectNotApplied =>
        {
            format!(
                "{}: expected name {}, actual name {}",
                api.message, expected.name, actual.name,
            )
        }
        Some(ApiErrorDetails::Reason { reason }) if api.code == ApiErrorCode::Library => {
            format!("{}: {} ({reason})", error_code_name(api.code), api.message)
        }
        Some(ApiErrorDetails::ToneBlock { block, reason }) => {
            format!("{}: block {block} ({reason})", api.message)
        }
        Some(ApiErrorDetails::Reason { .. } | ApiErrorDetails::GattCache { .. }) => {
            api.message.clone()
        }
        Some(_) => api.message.clone(),
        None => error.to_string(),
    }
}

fn error_code_name(code: ApiErrorCode) -> &'static str {
    match code {
        ApiErrorCode::VersionMismatch => "version_mismatch",
        ApiErrorCode::NotConnected => "not_connected",
        ApiErrorCode::DeviceNotFound => "device_not_found",
        ApiErrorCode::UnknownPath => "unknown_path",
        ApiErrorCode::InvalidArgument => "invalid_argument",
        ApiErrorCode::Transport => "transport",
        ApiErrorCode::Timeout => "timeout",
        ApiErrorCode::Unsupported => "unsupported",
        ApiErrorCode::ConfirmationRequired => "confirmation_required",
        ApiErrorCode::EffectNotApplied => "effect_not_applied",
        ApiErrorCode::Unavailable => "unavailable",
        ApiErrorCode::Internal => "internal",
        ApiErrorCode::Library => "library",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_maps_to_exit_three() {
        assert_eq!(client_exit(ClientError::Closed).code, 3);
    }

    #[test]
    fn selector_maps_device_and_ble_name() {
        assert_eq!(
            selector(Some("abc".into()), None),
            DeviceSelector::Id { id: "abc".into() }
        );
        assert_eq!(
            selector(None, Some("NEXG2 System".into())),
            DeviceSelector::BleName {
                name: "NEXG2 System".into()
            }
        );
        assert_eq!(selector(None, None), DeviceSelector::Auto);
    }
}
