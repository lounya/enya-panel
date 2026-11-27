use enya_client::{
    ApiRequest, ApiResponse, CapabilityValue, Client, DeviceSelector, connect_or_spawn,
    resolve_socket_path,
};
use enya_core::CapabilityId;
use tauri::State;

pub struct AppState {
    pub client: tokio::sync::Mutex<Option<Client>>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            client: tokio::sync::Mutex::new(None),
        }
    }
}

async fn forward(state: &AppState, request: ApiRequest) -> Result<ApiResponse, String> {
    let guard = state.client.lock().await;
    let client = guard
        .as_ref()
        .ok_or_else(|| "not connected to the daemon".to_string())?;
    client
        .call(request)
        .await
        .map_err(|error| error.to_string())
}

// The Connect screen scans before any guitar is connected, so the daemon itself
// has to be opened lazily by the two commands that bootstrap it.
async fn forward_spawning(state: &AppState, request: ApiRequest) -> Result<ApiResponse, String> {
    let mut guard = state.client.lock().await;
    if guard.is_none() {
        let client = connect_or_spawn(&resolve_socket_path(None))
            .await
            .map_err(|error| error.to_string())?;
        *guard = Some(client);
    }
    let client = guard.as_ref().expect("the client was just stored");
    client
        .call(request)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn daemon_status(state: State<'_, AppState>) -> Result<ApiResponse, String> {
    forward_spawning(&state, ApiRequest::Status).await
}

#[tauri::command]
async fn scan(state: State<'_, AppState>, timeout_ms: u64) -> Result<ApiResponse, String> {
    forward_spawning(&state, ApiRequest::Scan { timeout_ms }).await
}

#[tauri::command]
async fn connect(
    state: State<'_, AppState>,
    selector: DeviceSelector,
) -> Result<ApiResponse, String> {
    let mut guard = state.client.lock().await;
    let client = connect_or_spawn(&resolve_socket_path(None))
        .await
        .map_err(|error| error.to_string())?;
    let response = client
        .call(ApiRequest::Connect { selector })
        .await
        .map_err(|error| error.to_string());
    *guard = Some(client);
    response
}

#[tauri::command]
async fn disconnect(state: State<'_, AppState>) -> Result<ApiResponse, String> {
    forward(&state, ApiRequest::Disconnect).await
}

#[tauri::command]
async fn capabilities(state: State<'_, AppState>) -> Result<ApiResponse, String> {
    forward(&state, ApiRequest::Capabilities).await
}

#[tauri::command]
async fn state(state: State<'_, AppState>) -> Result<ApiResponse, String> {
    forward(&state, ApiRequest::State).await
}

#[tauri::command]
async fn tone(state: State<'_, AppState>) -> Result<ApiResponse, String> {
    forward(&state, ApiRequest::Tone).await
}

#[tauri::command]
async fn tools(state: State<'_, AppState>) -> Result<ApiResponse, String> {
    forward(&state, ApiRequest::Tools).await
}

#[tauri::command]
async fn clone_eq(state: State<'_, AppState>) -> Result<ApiResponse, String> {
    forward(&state, ApiRequest::CloneEq).await
}

#[tauri::command]
async fn presets(state: State<'_, AppState>) -> Result<ApiResponse, String> {
    forward(&state, ApiRequest::Presets).await
}

#[tauri::command]
async fn set_capability(
    state: State<'_, AppState>,
    id: CapabilityId,
    value: CapabilityValue,
    allow_destructive: bool,
) -> Result<ApiResponse, String> {
    forward(
        &state,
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
) -> Result<ApiResponse, String> {
    forward(&state, ApiRequest::PresetSelect { bank, preset }).await
}

#[tauri::command]
async fn preset_rename(
    state: State<'_, AppState>,
    bank: u8,
    preset: u8,
    name: String,
    allow_destructive: bool,
) -> Result<ApiResponse, String> {
    forward(
        &state,
        ApiRequest::PresetRename {
            bank,
            preset,
            name,
            allow_destructive,
        },
    )
    .await
}

pub fn run() {
    tauri::Builder::default()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            daemon_status,
            scan,
            connect,
            disconnect,
            capabilities,
            state,
            tone,
            tools,
            clone_eq,
            presets,
            set_capability,
            preset_select,
            preset_rename,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run the Enya panel");
}

#[cfg(test)]
mod tests {
    use super::*;
    use enya_client::{API_VERSION, ClientMessage, ServerMessage, read_message, write_message};
    use std::time::{SystemTime, UNIX_EPOCH};
    use tokio::net::UnixListener;

    fn test_socket() -> std::path::PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("enya-panel-{}-{stamp}.sock", std::process::id()))
    }

    #[tokio::test]
    async fn forward_without_a_client_reports_not_connected() {
        let state = AppState::default();
        let error = forward(&state, ApiRequest::Status).await.unwrap_err();
        assert_eq!(error, "not connected to the daemon");
    }

    #[tokio::test]
    async fn forward_returns_the_daemon_response() {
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
                    ApiRequest::Status => ApiResponse::Status {
                        pid: 7,
                        connected: false,
                        device: None,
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

        let client = Client::connect(&socket).await.unwrap();
        let state = AppState {
            client: tokio::sync::Mutex::new(Some(client)),
        };
        let response = forward(&state, ApiRequest::Status).await.unwrap();
        assert!(matches!(
            response,
            ApiResponse::Status {
                pid: 7,
                connected: false,
                device: None,
            }
        ));

        drop(state);
        server.abort();
        let _ = std::fs::remove_file(&socket);
    }
}
