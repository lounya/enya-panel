use enya_client::{
    ApiError, ApiErrorCode, ApiErrorDetails, ApiRequest, ApiResponse, CapabilityValue, Client,
    ClientError, DeviceSelector, connect_or_spawn, resolve_socket_path,
};
use enya_core::{CapabilityId, ToneState};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tauri::State;

const PRESET_TRANSFER_TIMEOUT: Duration = Duration::from_secs(600);

pub struct DaemonClient {
    socket: PathBuf,
    client: tokio::sync::Mutex<Option<Arc<Client>>>,
}

impl DaemonClient {
    pub fn new(socket: PathBuf) -> Self {
        Self {
            socket,
            client: tokio::sync::Mutex::new(None),
        }
    }

    pub async fn call(&self, request: ApiRequest) -> Result<ApiResponse, ApiError> {
        let client = self.connection().await?;
        let error = match client.call(request.clone()).await {
            Ok(response) => return Ok(response),
            Err(error) => error,
        };
        if !matches!(error, ClientError::Closed | ClientError::Io(_)) {
            return Err(to_api_error(error));
        }

        let mut guard = self.client.lock().await;
        if guard
            .as_ref()
            .is_some_and(|stored| Arc::ptr_eq(stored, &client))
        {
            *guard = None;
        }
        drop(guard);

        if !request.is_retryable() {
            return Err(connection_lost_error());
        }
        self.connection()
            .await?
            .call(request)
            .await
            .map_err(to_api_error)
    }

    pub async fn call_with_timeout(
        &self,
        request: ApiRequest,
        timeout: Duration,
    ) -> Result<ApiResponse, ApiError> {
        let client = self.connection().await?;
        let error = match client.call_with_timeout(request, timeout).await {
            Ok(response) => return Ok(response),
            Err(error) => error,
        };
        // A write is never retried, but a dead client must not stay cached.
        if matches!(error, ClientError::Closed | ClientError::Io(_)) {
            let mut guard = self.client.lock().await;
            if guard
                .as_ref()
                .is_some_and(|stored| Arc::ptr_eq(stored, &client))
            {
                *guard = None;
            }
        }
        Err(to_api_error(error))
    }

    // Holding the mutex across the initial connect stops two calls from opening
    // two clients; the call itself runs outside the lock.
    async fn connection(&self) -> Result<Arc<Client>, ApiError> {
        let mut guard = self.client.lock().await;
        if let Some(client) = guard.as_ref() {
            return Ok(Arc::clone(client));
        }
        let client = Arc::new(connect_or_spawn(&self.socket).await.map_err(to_api_error)?);
        *guard = Some(Arc::clone(&client));
        Ok(client)
    }
}

fn connection_lost_error() -> ApiError {
    ApiError {
        code: ApiErrorCode::Unavailable,
        message: "daemon connection lost".into(),
        details: Some(ApiErrorDetails::Reason {
            reason: "daemon_connection_lost".into(),
        }),
    }
}

fn to_api_error(error: ClientError) -> ApiError {
    match error {
        ClientError::Api(error) => error,
        ClientError::Timeout => ApiError {
            code: ApiErrorCode::Timeout,
            message: "the daemon request timed out".into(),
            details: None,
        },
        ClientError::Closed => connection_lost_error(),
        error @ ClientError::VersionMismatch { .. } => ApiError {
            code: ApiErrorCode::VersionMismatch,
            message: error.to_string(),
            details: None,
        },
        ClientError::Io(error) => ApiError {
            code: ApiErrorCode::Transport,
            message: error.to_string(),
            details: None,
        },
        ClientError::Protocol(message) => ApiError {
            code: ApiErrorCode::Internal,
            message,
            details: None,
        },
        ClientError::Unavailable(message) | ClientError::Spawn(message) => ApiError {
            code: ApiErrorCode::Unavailable,
            message,
            details: None,
        },
    }
}

pub struct AppState {
    pub daemon: DaemonClient,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            daemon: DaemonClient::new(resolve_socket_path(None)),
        }
    }
}

async fn forward(daemon: &DaemonClient, request: ApiRequest) -> Result<ApiResponse, ApiError> {
    daemon.call(request).await
}

#[tauri::command]
async fn daemon_status(state: State<'_, AppState>) -> Result<ApiResponse, ApiError> {
    forward(&state.daemon, ApiRequest::Status).await
}

#[tauri::command]
async fn scan(state: State<'_, AppState>, timeout_ms: u64) -> Result<ApiResponse, ApiError> {
    forward(&state.daemon, ApiRequest::Scan { timeout_ms }).await
}

#[tauri::command]
async fn connect(
    state: State<'_, AppState>,
    selector: DeviceSelector,
) -> Result<ApiResponse, ApiError> {
    forward(&state.daemon, ApiRequest::Connect { selector }).await
}

#[tauri::command]
async fn disconnect(state: State<'_, AppState>) -> Result<ApiResponse, ApiError> {
    forward(&state.daemon, ApiRequest::Disconnect).await
}

#[tauri::command]
async fn capabilities(state: State<'_, AppState>) -> Result<ApiResponse, ApiError> {
    forward(&state.daemon, ApiRequest::Capabilities).await
}

#[tauri::command]
async fn state(state: State<'_, AppState>) -> Result<ApiResponse, ApiError> {
    forward(&state.daemon, ApiRequest::State).await
}

#[tauri::command]
async fn tone(state: State<'_, AppState>) -> Result<ApiResponse, ApiError> {
    forward(&state.daemon, ApiRequest::Tone).await
}

#[tauri::command]
async fn tone_screen(state: State<'_, AppState>) -> Result<ApiResponse, ApiError> {
    forward(&state.daemon, ApiRequest::ToneScreen).await
}

#[tauri::command]
async fn tools(state: State<'_, AppState>) -> Result<ApiResponse, ApiError> {
    forward(&state.daemon, ApiRequest::Tools).await
}

#[tauri::command]
async fn clone_eq(state: State<'_, AppState>) -> Result<ApiResponse, ApiError> {
    forward(&state.daemon, ApiRequest::CloneEq).await
}

#[tauri::command]
async fn presets(state: State<'_, AppState>) -> Result<ApiResponse, ApiError> {
    forward(&state.daemon, ApiRequest::Presets).await
}

#[tauri::command]
async fn set_capability(
    state: State<'_, AppState>,
    id: CapabilityId,
    value: CapabilityValue,
    allow_destructive: bool,
) -> Result<ApiResponse, ApiError> {
    forward(
        &state.daemon,
        ApiRequest::SetCapability {
            id,
            value,
            allow_destructive,
        },
    )
    .await
}

#[tauri::command]
async fn preset_select(
    state: State<'_, AppState>,
    bank: u8,
    preset: u8,
) -> Result<ApiResponse, ApiError> {
    forward(&state.daemon, ApiRequest::PresetSelect { bank, preset }).await
}

#[tauri::command]
async fn preset_rename(
    state: State<'_, AppState>,
    bank: u8,
    preset: u8,
    name: String,
    allow_destructive: bool,
) -> Result<ApiResponse, ApiError> {
    forward(
        &state.daemon,
        ApiRequest::PresetRename {
            bank,
            preset,
            name,
            allow_destructive,
        },
    )
    .await
}

#[tauri::command]
async fn library_list(
    state: State<'_, AppState>,
    offset: u32,
    limit: u32,
) -> Result<ApiResponse, ApiError> {
    state
        .daemon
        .call(ApiRequest::LibraryList { offset, limit })
        .await
}

#[tauri::command]
async fn library_get(state: State<'_, AppState>, id: String) -> Result<ApiResponse, ApiError> {
    state.daemon.call(ApiRequest::LibraryGet { id }).await
}

#[tauri::command]
async fn library_rename(
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> Result<ApiResponse, ApiError> {
    state
        .daemon
        .call(ApiRequest::LibraryRename { id, name })
        .await
}

#[tauri::command]
async fn library_copy(state: State<'_, AppState>, id: String) -> Result<ApiResponse, ApiError> {
    state.daemon.call(ApiRequest::LibraryCopy { id }).await
}

#[tauri::command]
async fn library_delete(
    state: State<'_, AppState>,
    id: String,
    allow_destructive: bool,
) -> Result<ApiResponse, ApiError> {
    state
        .daemon
        .call(ApiRequest::LibraryDelete {
            id,
            allow_destructive,
        })
        .await
}

#[tauri::command]
async fn library_import(state: State<'_, AppState>, path: String) -> Result<ApiResponse, ApiError> {
    state.daemon.call(ApiRequest::LibraryImport { path }).await
}

#[tauri::command]
async fn library_export(
    state: State<'_, AppState>,
    path: String,
    ids: Option<Vec<String>>,
    overwrite: bool,
) -> Result<ApiResponse, ApiError> {
    state
        .daemon
        .call(ApiRequest::LibraryExport {
            path,
            ids,
            overwrite,
        })
        .await
}

#[tauri::command]
async fn library_capabilities(
    state: State<'_, AppState>,
    preset_id: Option<String>,
) -> Result<ApiResponse, ApiError> {
    state
        .daemon
        .call(ApiRequest::LibraryCapabilities { preset_id })
        .await
}

#[tauri::command]
async fn library_update(
    state: State<'_, AppState>,
    id: String,
    tone: ToneState,
    expected_updated_at: Option<String>,
) -> Result<ApiResponse, ApiError> {
    state
        .daemon
        .call(ApiRequest::LibraryUpdate {
            id,
            tone,
            expected_updated_at,
        })
        .await
}

#[tauri::command]
async fn library_create(
    state: State<'_, AppState>,
    name: String,
    tone: Option<ToneState>,
) -> Result<ApiResponse, ApiError> {
    state
        .daemon
        .call(ApiRequest::LibraryCreate { name, tone })
        .await
}

#[tauri::command]
async fn preset_pull(
    state: State<'_, AppState>,
    bank: u8,
    preset: u8,
) -> Result<ApiResponse, ApiError> {
    state
        .daemon
        .call_with_timeout(
            ApiRequest::PresetPull { bank, preset },
            PRESET_TRANSFER_TIMEOUT,
        )
        .await
}

#[tauri::command]
async fn preset_push(
    state: State<'_, AppState>,
    id: String,
    bank: u8,
    preset: u8,
    allow_destructive: bool,
) -> Result<ApiResponse, ApiError> {
    state
        .daemon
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
}

#[tauri::command]
async fn factory_presets(state: State<'_, AppState>) -> Result<ApiResponse, ApiError> {
    state.daemon.call(ApiRequest::FactoryPresets).await
}

#[tauri::command]
async fn factory_restore(
    state: State<'_, AppState>,
    bank: u8,
    preset: u8,
    allow_destructive: bool,
) -> Result<ApiResponse, ApiError> {
    state
        .daemon
        .call_with_timeout(
            ApiRequest::FactoryRestore {
                bank,
                preset,
                allow_destructive,
            },
            PRESET_TRANSFER_TIMEOUT,
        )
        .await
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            daemon_status,
            scan,
            connect,
            disconnect,
            capabilities,
            state,
            tone,
            tone_screen,
            tools,
            clone_eq,
            presets,
            set_capability,
            preset_select,
            preset_rename,
            library_list,
            library_get,
            library_rename,
            library_copy,
            library_delete,
            library_import,
            library_export,
            library_capabilities,
            library_update,
            library_create,
            preset_pull,
            preset_push,
            factory_presets,
            factory_restore,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run the Enya panel");
}

#[cfg(test)]
mod tests {
    use super::*;
    use enya_client::{
        API_VERSION, ApiErrorCode, ApiErrorDetails, ApiRequest, ApiResponse, ClientMessage,
        FactoryPresetDevice, FactoryPresetSummary, RequestId, ServerMessage, read_message,
        write_message,
    };
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    use tokio::net::UnixListener;
    use tokio::sync::oneshot;

    fn test_socket() -> std::path::PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("enya-panel-{}-{stamp}.sock", std::process::id()))
    }

    async fn next_request(stream: &mut tokio::net::UnixStream) -> (RequestId, ApiRequest) {
        match read_message(stream).await.unwrap() {
            ClientMessage::Request {
                request_id,
                request,
            } => (request_id, request),
        }
    }

    async fn respond(
        stream: &mut tokio::net::UnixStream,
        request_id: RequestId,
        response: ApiResponse,
    ) {
        write_message(
            stream,
            &ServerMessage::Response {
                request_id,
                response,
            },
        )
        .await
        .unwrap();
    }

    async fn handshake(stream: &mut tokio::net::UnixStream) {
        let (request_id, request) = next_request(stream).await;
        assert_eq!(
            request,
            ApiRequest::Hello {
                version: API_VERSION
            }
        );
        respond(
            stream,
            request_id,
            ApiResponse::Hello {
                version: API_VERSION,
                daemon_version: "test".into(),
            },
        )
        .await;
    }

    #[tokio::test]
    async fn forward_returns_the_daemon_response() {
        let socket = test_socket();
        let listener = UnixListener::bind(&socket).unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            handshake(&mut stream).await;
            let (request_id, request) = next_request(&mut stream).await;
            assert_eq!(request, ApiRequest::Status);
            respond(
                &mut stream,
                request_id,
                ApiResponse::Status {
                    pid: 7,
                    connected: false,
                    device: None,
                },
            )
            .await;
        });

        let state = AppState {
            daemon: DaemonClient::new(socket.clone()),
        };
        let response = forward(&state.daemon, ApiRequest::Status).await.unwrap();
        assert!(matches!(
            response,
            ApiResponse::Status {
                pid: 7,
                connected: false,
                device: None,
            }
        ));

        server.await.unwrap();
        let _ = std::fs::remove_file(&socket);
    }

    #[tokio::test]
    async fn forward_returns_factory_presets() {
        let socket = test_socket();
        let listener = UnixListener::bind(&socket).unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            handshake(&mut stream).await;
            let (request_id, request) = next_request(&mut stream).await;
            assert_eq!(request, ApiRequest::FactoryPresets);
            respond(
                &mut stream,
                request_id,
                ApiResponse::FactoryPresets {
                    device: FactoryPresetDevice {
                        model: "ENYA_NEXG_SE".into(),
                        firmware: "V0.0.5".into(),
                        boot: "V1.0.0".into(),
                        app: "V1.0.4".into(),
                        captured_at: "2026-11-27T00:00:00Z".into(),
                    },
                    presets: vec![FactoryPresetSummary {
                        bank: 3,
                        preset: 2,
                        name: "Photo".into(),
                    }],
                    writes_verified: true,
                },
            )
            .await;
        });

        let state = AppState {
            daemon: DaemonClient::new(socket.clone()),
        };
        let response = forward(&state.daemon, ApiRequest::FactoryPresets)
            .await
            .unwrap();
        let ApiResponse::FactoryPresets {
            device,
            presets,
            writes_verified,
        } = response
        else {
            panic!("expected factory presets response, got {response:?}");
        };
        assert_eq!(device.model, "ENYA_NEXG_SE");
        assert_eq!(
            presets,
            vec![FactoryPresetSummary {
                bank: 3,
                preset: 2,
                name: "Photo".into(),
            }]
        );
        assert!(writes_verified);

        server.await.unwrap();
        let _ = std::fs::remove_file(&socket);
    }

    #[test]
    fn version_mismatch_maps_to_version_mismatch() {
        let error = to_api_error(ClientError::VersionMismatch {
            daemon: Some(3),
            expected: 4,
        });
        assert_eq!(error.code, ApiErrorCode::VersionMismatch);
        assert!(error.message.contains("expected 4"));
    }

    #[tokio::test]
    async fn daemon_error_keeps_code_and_details() {
        let socket = test_socket();
        let listener = UnixListener::bind(&socket).unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            handshake(&mut stream).await;
            let (request_id, request) = next_request(&mut stream).await;
            assert_eq!(request, ApiRequest::State);
            respond(
                &mut stream,
                request_id,
                ApiResponse::Error {
                    code: ApiErrorCode::InvalidArgument,
                    message: "bad".into(),
                    details: Some(ApiErrorDetails::Reason {
                        reason: "snapshot_timeout".into(),
                    }),
                },
            )
            .await;
        });

        let daemon = DaemonClient::new(socket.clone());
        let error = daemon.call(ApiRequest::State).await.unwrap_err();
        assert_eq!(error.code, ApiErrorCode::InvalidArgument);
        assert_eq!(error.message, "bad");
        assert_eq!(
            error.details,
            Some(ApiErrorDetails::Reason {
                reason: "snapshot_timeout".into(),
            })
        );

        server.await.unwrap();
        let _ = std::fs::remove_file(&socket);
    }

    #[tokio::test]
    async fn closed_status_is_retried() {
        let socket = test_socket();
        let listener = UnixListener::bind(&socket).unwrap();
        let connections = Arc::new(AtomicUsize::new(0));
        let server = tokio::spawn({
            let connections = connections.clone();
            async move {
                for _ in 0..2 {
                    let (mut stream, _) = listener.accept().await.unwrap();
                    let attempt = connections.fetch_add(1, Ordering::SeqCst) + 1;
                    handshake(&mut stream).await;
                    let (request_id, request) = next_request(&mut stream).await;
                    assert_eq!(request, ApiRequest::Status);
                    if attempt == 1 {
                        continue;
                    }
                    respond(
                        &mut stream,
                        request_id,
                        ApiResponse::Status {
                            pid: 1,
                            connected: false,
                            device: None,
                        },
                    )
                    .await;
                }
            }
        });

        let daemon = DaemonClient::new(socket.clone());
        let response = daemon.call(ApiRequest::Status).await.unwrap();
        assert!(matches!(response, ApiResponse::Status { pid: 1, .. }));
        assert_eq!(connections.load(Ordering::SeqCst), 2);

        server.await.unwrap();
        let _ = std::fs::remove_file(&socket);
    }

    #[tokio::test]
    async fn closed_write_is_not_retried() {
        let socket = test_socket();
        let listener = UnixListener::bind(&socket).unwrap();
        let writes = Arc::new(AtomicUsize::new(0));
        let server = tokio::spawn({
            let writes = writes.clone();
            async move {
                let (mut stream, _) = listener.accept().await.unwrap();
                handshake(&mut stream).await;
                let (_request_id, request) = next_request(&mut stream).await;
                assert!(matches!(request, ApiRequest::SetCapability { .. }));
                writes.fetch_add(1, Ordering::SeqCst);
            }
        });

        let daemon = DaemonClient::new(socket.clone());
        let error = daemon
            .call(ApiRequest::SetCapability {
                id: CapabilityId("tools.loop_volume".into()),
                value: CapabilityValue::Integer(13),
                allow_destructive: false,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, ApiErrorCode::Unavailable);
        assert_eq!(
            error.details,
            Some(ApiErrorDetails::Reason {
                reason: "daemon_connection_lost".into(),
            })
        );
        assert_eq!(writes.load(Ordering::SeqCst), 1);

        server.await.unwrap();
        let _ = std::fs::remove_file(&socket);
    }

    #[tokio::test]
    async fn closed_write_with_timeout_is_not_retried_and_evicts_the_client() {
        // The server accepts two connections. The first reads one request and
        // drops; the second answers. The first call_with_timeout must fail, and
        // the second must reconnect rather than reuse the cached closed client.
        let socket = test_socket();
        let listener = UnixListener::bind(&socket).unwrap();
        let connections = Arc::new(AtomicUsize::new(0));
        let server = tokio::spawn({
            let connections = connections.clone();
            async move {
                for attempt in 0..2 {
                    let (mut stream, _) = listener.accept().await.unwrap();
                    handshake(&mut stream).await;
                    let (request_id, request) = next_request(&mut stream).await;
                    assert_eq!(request, ApiRequest::Status);
                    connections.fetch_add(1, Ordering::SeqCst);
                    if attempt == 0 {
                        continue;
                    }
                    respond(
                        &mut stream,
                        request_id,
                        ApiResponse::Status {
                            pid: 1,
                            connected: false,
                            device: None,
                        },
                    )
                    .await;
                }
            }
        });

        let daemon = DaemonClient::new(socket.clone());
        let error = daemon
            .call_with_timeout(ApiRequest::Status, Duration::from_secs(5))
            .await
            .unwrap_err();
        assert_eq!(error.code, ApiErrorCode::Unavailable);
        assert_eq!(
            error.details,
            Some(ApiErrorDetails::Reason {
                reason: "daemon_connection_lost".into(),
            })
        );

        let response = daemon
            .call_with_timeout(ApiRequest::Status, Duration::from_secs(5))
            .await
            .unwrap();
        assert!(matches!(response, ApiResponse::Status { pid: 1, .. }));
        assert_eq!(connections.load(Ordering::SeqCst), 2);

        server.await.unwrap();
        let _ = std::fs::remove_file(&socket);
    }

    #[tokio::test]
    async fn slow_state_does_not_block_status() {
        let socket = test_socket();
        let listener = UnixListener::bind(&socket).unwrap();
        let (state_seen_tx, state_seen_rx) = oneshot::channel();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            handshake(&mut stream).await;

            let (request_id, request) = next_request(&mut stream).await;
            assert_eq!(request, ApiRequest::Status);
            respond(
                &mut stream,
                request_id,
                ApiResponse::Status {
                    pid: 1,
                    connected: false,
                    device: None,
                },
            )
            .await;

            let (state_id, request) = next_request(&mut stream).await;
            assert_eq!(request, ApiRequest::State);
            state_seen_tx.send(()).unwrap();

            let (status_id, request) = next_request(&mut stream).await;
            assert_eq!(request, ApiRequest::Status);
            respond(
                &mut stream,
                status_id,
                ApiResponse::Status {
                    pid: 1,
                    connected: false,
                    device: None,
                },
            )
            .await;
            respond(
                &mut stream,
                state_id,
                ApiResponse::State {
                    state: enya_core::DeviceState::default(),
                    missing: Vec::new(),
                },
            )
            .await;
        });

        let daemon = Arc::new(DaemonClient::new(socket.clone()));
        daemon.call(ApiRequest::Status).await.unwrap();

        let state_call = tokio::spawn({
            let daemon = daemon.clone();
            async move { daemon.call(ApiRequest::State).await }
        });
        state_seen_rx.await.unwrap();

        let started = std::time::Instant::now();
        let status = tokio::time::timeout(
            std::time::Duration::from_millis(100),
            daemon.call(ApiRequest::Status),
        )
        .await
        .expect("status was blocked by the in-flight state call")
        .unwrap();
        assert!(matches!(status, ApiResponse::Status { pid: 1, .. }));
        assert!(started.elapsed() < std::time::Duration::from_millis(100));

        state_call.await.unwrap().unwrap();
        server.await.unwrap();
        let _ = std::fs::remove_file(&socket);
    }

    #[tokio::test]
    async fn daemon_client_keeps_a_structured_api_error() {
        let socket = test_socket();
        let listener = UnixListener::bind(&socket).unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            while let Ok(ClientMessage::Request {
                request_id,
                request,
            }) = read_message(&mut stream).await
            {
                let response = match request {
                    ApiRequest::Hello { .. } => ApiResponse::Hello {
                        version: API_VERSION,
                        daemon_version: "test".into(),
                    },
                    ApiRequest::LibraryGet { .. } => ApiResponse::Error {
                        code: ApiErrorCode::Library,
                        message: "preset not found".into(),
                        details: Some(ApiErrorDetails::Reason {
                            reason: "library.not_found".into(),
                        }),
                    },
                    _ => ApiResponse::Ok,
                };
                let message = ServerMessage::Response {
                    request_id,
                    response,
                };
                write_message(&mut stream, &message).await.unwrap();
            }
        });

        let state = AppState {
            daemon: DaemonClient::new(socket.clone()),
        };
        let error = state
            .daemon
            .call(ApiRequest::LibraryGet {
                id: "missing".into(),
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, ApiErrorCode::Library);
        assert!(matches!(
            error.details,
            Some(ApiErrorDetails::Reason { reason }) if reason == "library.not_found"
        ));

        drop(state);
        server.abort();
        let _ = std::fs::remove_file(&socket);
    }
}
