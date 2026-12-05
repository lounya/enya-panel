use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use enya_ble::BtleplugTransport;
use enya_ble_api::{BleError, BleTransport};
use enya_client::{
    API_VERSION, ApiErrorCode, ApiRequest, ApiResponse, ApiValue, ClientError, ClientMessage,
    FactoryPresetDevice, FactoryPresetSummary, FactoryRestoreResult, ServerMessage, read_message,
    write_message,
};
#[cfg(debug_assertions)]
use enya_mock::CannedTransport;
use enya_service::{Service, ServiceConfig, ServiceError};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{Semaphore, mpsc, watch};
use tokio::task::JoinSet;

use crate::lifecycle::{LifecycleError, LockOutcome, SocketPaths, acquire_lock, remove_socket};

pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

const WRITER_QUEUE: usize = 32;
const REQUEST_PERMITS: usize = 32;
const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);

#[derive(Debug, thiserror::Error)]
pub enum DaemonError {
    #[error("lifecycle error: {0}")]
    Lifecycle(#[from] LifecycleError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("service error: {0}")]
    Service(#[from] ServiceError),
    #[error("ble error: {0}")]
    Ble(#[from] BleError),
}

#[derive(Debug, clap::Parser)]
#[command(name = "enya-daemon", version, about = "Enya BLE control daemon")]
pub struct Args {
    #[arg(long)]
    pub socket_path: Option<PathBuf>,
    #[arg(long)]
    pub db_path: Option<PathBuf>,
    #[cfg(debug_assertions)]
    #[arg(long)]
    pub mock: bool,
    #[cfg(debug_assertions)]
    #[arg(long, conflicts_with = "mock")]
    pub mock_nexg2: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunOutcome {
    Stopped,
    AlreadyRunning,
}

pub async fn run(args: Args) -> Result<RunOutcome, DaemonError> {
    validate_db_path_arg(args.db_path.as_deref())?;
    let paths = SocketPaths::resolve(args.socket_path.as_deref());
    paths.ensure_parent()?;

    let lock = match acquire_lock(&paths.lock)? {
        LockOutcome::Acquired(lock) => lock,
        LockOutcome::AlreadyRunning { pid } => {
            if let Some(pid) = pid {
                tracing::info!(pid, "another enya-daemon holds the lock");
            } else {
                tracing::info!("another enya-daemon holds the lock, owner pid unavailable");
            }
            return Ok(RunOutcome::AlreadyRunning);
        }
    };

    let transport = match make_transport(&args).await {
        Ok(transport) => transport,
        Err(error) => {
            lock.release();
            return Err(error);
        }
    };
    let service = match Service::new(transport, service_config(&args)) {
        Ok(service) => Arc::new(service),
        Err(error) => {
            lock.release();
            return Err(error.into());
        }
    };

    let listener = match bind_socket(&paths.socket) {
        Ok(listener) => listener,
        Err(error) => {
            service.shutdown().await;
            lock.release();
            return Err(error);
        }
    };

    let (shutdown, _) = watch::channel(false);
    let signals = match spawn_signals(shutdown.clone()) {
        Ok(signals) => signals,
        Err(error) => {
            let _ = remove_socket(&paths.socket);
            service.shutdown().await;
            lock.release();
            return Err(error.into());
        }
    };

    let served = serve(listener, service.clone(), shutdown).await;
    signals.abort();
    service.shutdown().await;
    let cleaned = remove_socket(&paths.socket);
    lock.release();
    served?;
    cleaned?;
    Ok(RunOutcome::Stopped)
}

#[cfg(debug_assertions)]
async fn make_transport(args: &Args) -> Result<Arc<dyn BleTransport>, DaemonError> {
    if args.mock {
        return Ok(Arc::new(CannedTransport::nexg_se()));
    }
    if args.mock_nexg2 {
        return Ok(Arc::new(CannedTransport::nexg2()));
    }
    Ok(Arc::new(BtleplugTransport::new().await?))
}

#[cfg(not(debug_assertions))]
async fn make_transport(_args: &Args) -> Result<Arc<dyn BleTransport>, DaemonError> {
    Ok(Arc::new(BtleplugTransport::new().await?))
}

#[cfg(debug_assertions)]
fn service_config(args: &Args) -> ServiceConfig {
    let mut config = if args.mock || args.mock_nexg2 {
        ServiceConfig::mock()
    } else {
        ServiceConfig::embedded()
    };
    config.db_path = args.db_path.clone().or(config.db_path);
    config
}

#[cfg(not(debug_assertions))]
fn service_config(args: &Args) -> ServiceConfig {
    let mut config = ServiceConfig::embedded();
    config.db_path = args.db_path.clone();
    config
}

fn validate_db_path_arg(path: Option<&Path>) -> Result<(), ServiceError> {
    if let Some(path) = path
        && path != Path::new(":memory:")
        && !path.is_absolute()
    {
        return Err(ServiceError::InvalidArgument(
            "--db-path must be absolute".into(),
        ));
    }
    Ok(())
}

fn bind_socket(path: &Path) -> Result<UnixListener, DaemonError> {
    remove_socket(path)?;
    let listener = UnixListener::bind(path)?;
    if let Err(error) = std::fs::set_permissions(path, Permissions::from_mode(0o600)) {
        let _ = remove_socket(path);
        return Err(error.into());
    }
    Ok(listener)
}

fn spawn_signals(shutdown: watch::Sender<bool>) -> std::io::Result<tokio::task::JoinHandle<()>> {
    use tokio::signal::unix::{SignalKind, signal};

    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    Ok(tokio::spawn(async move {
        tokio::select! {
            _ = terminate.recv() => {}
            _ = interrupt.recv() => {}
        }
        let _ = shutdown.send(true);
    }))
}

pub async fn serve(
    listener: UnixListener,
    service: Arc<Service>,
    shutdown: watch::Sender<bool>,
) -> Result<(), DaemonError> {
    let mut shutdown_rx = shutdown.subscribe();
    if *shutdown_rx.borrow() {
        return Ok(());
    }

    let mut connections: JoinSet<()> = JoinSet::new();
    loop {
        tokio::select! {
            _ = shutdown_rx.changed() => break,
            accepted = listener.accept() => match accepted {
                Ok((stream, peer)) => {
                    let service = service.clone();
                    let shutdown = shutdown.clone();
                    connections.spawn(async move {
                        let peer = std::os::unix::net::SocketAddr::from(peer);
                        if let Err(error) =
                            serve_client(stream, service, shutdown, peer.clone()).await
                        {
                            tracing::debug!(?peer, %error, "client connection failed");
                        }
                    });
                }
                Err(error) => {
                    if *shutdown_rx.borrow() {
                        break;
                    }
                    return Err(error.into());
                }
            },
            joined = connections.join_next(), if !connections.is_empty() => match joined {
                None => {}
                Some(Err(error)) => tracing::debug!(%error, "connection task failed"),
                Some(Ok(())) => {}
            },
        }
    }

    let deadline = tokio::time::Instant::now() + SHUTDOWN_GRACE;
    while !connections.is_empty() {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        tokio::select! {
            joined = connections.join_next() => match joined {
                None => break,
                Some(Err(error)) => tracing::debug!(%error, "connection task failed"),
                Some(Ok(())) => {}
            },
            _ = tokio::time::sleep(remaining) => break,
        }
    }
    connections.abort_all();
    while connections.join_next().await.is_some() {}
    Ok(())
}

async fn serve_client(
    stream: UnixStream,
    service: Arc<Service>,
    shutdown: watch::Sender<bool>,
    peer: SocketAddr,
) -> Result<(), ClientError> {
    tracing::debug!(?peer, "client connected");
    let (mut reader, mut writer) = stream.into_split();
    let (messages, mut outgoing) = mpsc::channel::<ServerMessage>(WRITER_QUEUE);
    let writer_task = tokio::spawn(async move {
        while let Some(message) = outgoing.recv().await {
            if let Err(error) = write_message(&mut writer, &message).await {
                tracing::debug!(%error, "failed to write a response");
                break;
            }
        }
    });

    let first = match tokio::time::timeout(
        HANDSHAKE_TIMEOUT,
        read_message::<_, ClientMessage>(&mut reader),
    )
    .await
    {
        Ok(Ok(message)) => message,
        Ok(Err(error)) => {
            drop(messages);
            let _ = writer_task.await;
            return Err(error);
        }
        Err(_) => {
            tracing::debug!(?peer, "handshake timed out");
            drop(messages);
            let _ = writer_task.await;
            return Err(ClientError::Timeout);
        }
    };

    let ClientMessage::Request {
        request_id,
        request,
    } = first;
    match &request {
        ApiRequest::Hello { version } if request_id == 0 => {
            if *version != API_VERSION {
                let response = ApiResponse::Error {
                    code: ApiErrorCode::VersionMismatch,
                    message: format!("daemon API version {API_VERSION}, client sent {version}"),
                    details: None,
                };
                let _ = messages
                    .send(ServerMessage::Response {
                        request_id: 0,
                        response,
                    })
                    .await;
                drop(messages);
                let _ = writer_task.await;
                return Ok(());
            }
            let response = ApiResponse::Hello {
                version: API_VERSION,
                daemon_version: env!("CARGO_PKG_VERSION").into(),
            };
            if messages
                .send(ServerMessage::Response {
                    request_id: 0,
                    response,
                })
                .await
                .is_err()
            {
                let _ = writer_task.await;
                return Ok(());
            }
        }
        _ => {
            let response = ApiResponse::Error {
                code: ApiErrorCode::VersionMismatch,
                message: "the first message must be hello with request id 0".into(),
                details: None,
            };
            let _ = messages
                .send(ServerMessage::Response {
                    request_id,
                    response,
                })
                .await;
            drop(messages);
            let _ = writer_task.await;
            return Ok(());
        }
    }

    let permits = Arc::new(Semaphore::new(REQUEST_PERMITS));
    let mut requests: JoinSet<()> = JoinSet::new();
    loop {
        let message = match read_message::<_, ClientMessage>(&mut reader).await {
            Ok(message) => message,
            Err(error) => {
                tracing::debug!(?peer, %error, "client read loop ended");
                break;
            }
        };
        let ClientMessage::Request {
            request_id,
            request,
        } = message;
        if request_id == 0 {
            let response = ApiResponse::Error {
                code: ApiErrorCode::VersionMismatch,
                message: "request id 0 is reserved for the handshake".into(),
                details: None,
            };
            let _ = messages
                .send(ServerMessage::Response {
                    request_id,
                    response,
                })
                .await;
            break;
        }
        if matches!(request, ApiRequest::Shutdown) {
            let response = ApiResponse::Ok;
            // a full queue means the client is not reading; the reply is best effort
            let _ = messages.try_send(ServerMessage::Response {
                request_id,
                response,
            });
            let _ = shutdown.send(true);
            requests.abort_all();
            while requests.join_next().await.is_some() {}
            drop(messages);
            let _ = writer_task.await;
            return Ok(());
        }
        let Ok(permit) = permits.clone().acquire_owned().await else {
            break;
        };
        let service = service.clone();
        let responses = messages.clone();
        requests.spawn(async move {
            let _permit = permit;
            let response = dispatch(&service, request).await;
            let _ = responses
                .send(ServerMessage::Response {
                    request_id,
                    response,
                })
                .await;
        });
        while let Some(joined) = requests.try_join_next() {
            if let Err(error) = joined {
                tracing::debug!(%error, "request task failed");
            }
        }
    }

    // A dropped client must not cancel a side effect that is already running.
    while let Some(joined) = requests.join_next().await {
        if let Err(error) = joined {
            tracing::debug!(%error, "request task failed");
        }
    }
    drop(messages);
    let _ = writer_task.await;
    Ok(())
}

async fn dispatch(service: &Service, request: ApiRequest) -> ApiResponse {
    match dispatch_request(service, request).await {
        Ok(response) => response,
        Err(error) => ApiResponse::Error {
            code: error.code(),
            message: error.to_string(),
            details: error.details(),
        },
    }
}

async fn dispatch_request(
    service: &Service,
    request: ApiRequest,
) -> Result<ApiResponse, ServiceError> {
    match request {
        ApiRequest::Status => {
            let status = service.status();
            Ok(ApiResponse::Status {
                pid: std::process::id(),
                connected: status.connected,
                device: status.device,
            })
        }
        ApiRequest::Scan { timeout_ms } => service
            .scan(Duration::from_millis(timeout_ms))
            .await
            .map(|devices| ApiResponse::Devices { devices }),
        ApiRequest::Connect { selector } => service
            .connect(selector)
            .await
            .map(|device| ApiResponse::Connected { device }),
        ApiRequest::Info => service.info().await.map(|info| ApiResponse::Info { info }),
        ApiRequest::Get { path, bank, preset } => service
            .get(&path, bank, preset)
            .await
            .map(|value| ApiResponse::Value { value }),
        ApiRequest::Capabilities => {
            service
                .capabilities()
                .await
                .map(|info| ApiResponse::Capabilities {
                    profile_id: info.profile_id,
                    hardware_verified: info.hardware_verified,
                    capabilities: info.capabilities,
                })
        }
        ApiRequest::State => service.state().await.map(|snapshot| ApiResponse::State {
            state: snapshot.state,
            missing: snapshot.missing,
        }),
        ApiRequest::Tone => service.tone().await.map(|snapshot| ApiResponse::Tone {
            tone: snapshot.tone,
            missing: snapshot.missing,
        }),
        ApiRequest::Tools => service.tools().await.map(|snapshot| ApiResponse::Tools {
            tools: snapshot.tools,
            missing: snapshot.missing,
        }),
        ApiRequest::CloneEq => service
            .clone_eq()
            .await
            .map(|snapshot| ApiResponse::CloneEq {
                clone_eq: snapshot.clone_eq,
                missing: snapshot.missing,
            }),
        ApiRequest::Presets => service
            .presets()
            .await
            .map(|names| ApiResponse::Presets { names }),
        ApiRequest::ToneScreen => {
            service
                .tone_screen()
                .await
                .map(|snapshot| ApiResponse::ToneScreen {
                    tone: snapshot.tone,
                    active_state: snapshot.active_state,
                    tone_set: snapshot.tone_set,
                    preset_name: snapshot.preset_name,
                    missing: snapshot.missing,
                })
        }
        ApiRequest::SetCapability {
            id,
            value,
            allow_destructive,
        } => service
            .set_capability(&id, value, allow_destructive)
            .await
            .map(|value| ApiResponse::Value {
                value: ApiValue::Capability(value),
            }),
        ApiRequest::PresetSelect { bank, preset } => {
            service
                .preset_select(bank, preset)
                .await
                .map(|set| ApiResponse::Value {
                    value: ApiValue::ToneSet(set),
                })
        }
        ApiRequest::PresetRename {
            bank,
            preset,
            name,
            allow_destructive,
        } => service
            .preset_rename(bank, preset, &name, allow_destructive)
            .await
            .map(|name| ApiResponse::Value {
                value: ApiValue::ToneName(name),
            }),
        ApiRequest::LibraryList { offset, limit } => {
            let (presets, total) = service.library_list(offset, limit).await?;
            Ok(ApiResponse::LibraryList { presets, total })
        }
        ApiRequest::LibraryGet { id } => service
            .library_get(&id)
            .await
            .map(|preset| ApiResponse::LibraryPreset { preset }),
        ApiRequest::LibraryRename { id, name } => service
            .library_rename(&id, &name)
            .await
            .map(|preset| ApiResponse::LibraryRename { preset }),
        ApiRequest::LibraryCopy { id } => service
            .library_copy(&id)
            .await
            .map(|preset| ApiResponse::LibraryCopy { preset }),
        ApiRequest::LibraryDelete {
            id,
            allow_destructive,
        } => service
            .library_delete(&id, allow_destructive)
            .await
            .map(|()| ApiResponse::Ok),
        ApiRequest::LibraryImport { path } => service
            .library_import(&path)
            .await
            .map(|result| ApiResponse::LibraryImport { result }),
        ApiRequest::LibraryExport {
            path,
            ids,
            overwrite,
        } => service
            .library_export(&path, ids, overwrite)
            .await
            .map(|exported| ApiResponse::LibraryExport { exported }),
        ApiRequest::LibraryCapabilities { preset_id } => service
            .library_capabilities(preset_id.as_deref())
            .await
            .map(|info| ApiResponse::LibraryCapabilities {
                profile_id: info.profile_id,
                hardware_verified: info.hardware_verified,
                profile_source: info.profile_source,
                capabilities: info.capabilities,
                neutral_tone: info.neutral_tone,
            }),
        ApiRequest::LibraryUpdate {
            id,
            tone,
            expected_updated_at,
        } => service
            .library_update(&id, tone, expected_updated_at)
            .await
            .map(|preset| ApiResponse::LibraryPreset { preset }),
        ApiRequest::LibraryCreate { name, tone } => service
            .library_create(&name, tone)
            .await
            .map(|preset| ApiResponse::LibraryPreset { preset }),
        ApiRequest::PresetPull { bank, preset } => service
            .preset_pull(bank, preset)
            .await
            .map(|preset| ApiResponse::PresetPull { preset }),
        ApiRequest::PresetPush {
            id,
            bank,
            preset,
            allow_destructive,
        } => service
            .preset_push(&id, bank, preset, allow_destructive)
            .await
            .map(|result| ApiResponse::PresetPush { result }),
        ApiRequest::FactoryPresets => {
            let info = service.factory_presets()?;
            Ok(ApiResponse::FactoryPresets {
                device: FactoryPresetDevice {
                    model: info.device.model,
                    firmware: info.device.firmware,
                    boot: info.device.boot,
                    app: info.device.app,
                    captured_at: info.device.captured_at,
                },
                presets: info
                    .presets
                    .into_iter()
                    .map(|preset| FactoryPresetSummary {
                        bank: preset.bank,
                        preset: preset.preset,
                        name: preset.name,
                    })
                    .collect(),
                writes_verified: info.writes_verified,
            })
        }
        ApiRequest::FactoryRestore {
            bank,
            preset,
            allow_destructive,
        } => service
            .factory_restore(bank, preset, allow_destructive)
            .await
            .map(|result| ApiResponse::FactoryRestore {
                result: FactoryRestoreResult {
                    bank: result.bank,
                    preset: result.preset,
                    name: result.name,
                    tone: result.tone,
                    tone_set: result.tone_set,
                },
            }),
        ApiRequest::Disconnect => service.disconnect().await.map(|()| ApiResponse::Ok),
        ApiRequest::Hello { .. } => Err(ServiceError::InvalidArgument(
            "unexpected hello after the handshake".into(),
        )),
        ApiRequest::Shutdown => Err(ServiceError::InvalidArgument(
            "unexpected shutdown request".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_db_path_is_a_startup_error() {
        let error = validate_db_path_arg(Some(Path::new("enya.sqlite3"))).unwrap_err();
        assert!(matches!(error, ServiceError::InvalidArgument(_)));
    }

    #[test]
    fn absolute_and_memory_db_paths_are_accepted() {
        assert!(validate_db_path_arg(Some(Path::new("/tmp/enya.sqlite3"))).is_ok());
        assert!(validate_db_path_arg(Some(Path::new(":memory:"))).is_ok());
        assert!(validate_db_path_arg(None).is_ok());
    }
}
