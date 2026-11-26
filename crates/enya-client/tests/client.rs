use std::future::Future;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use enya_client::api::ApiErrorDetails;
use enya_client::{
    API_VERSION, ApiErrorCode, ApiRequest, ApiResponse, ApiValue, CapabilityValue, Client,
    ClientError, ClientMessage, DeviceSummary, RequestId, ServerMessage,
    connect_or_spawn_with_daemon, read_message, resolve_daemon_path, write_message,
};
use enya_core::ToneNameState;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{UnixListener, UnixStream};
use tokio::task::JoinHandle;

fn temp_socket() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("enya.sock");
    (dir, path)
}

fn start_server<F, Fut>(path: &Path, handler: F) -> JoinHandle<()>
where
    F: FnOnce(UnixStream) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send,
{
    let listener = UnixListener::bind(path).unwrap();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        handler(stream).await;
    })
}

async fn next_request<R>(reader: &mut R) -> (RequestId, ApiRequest)
where
    R: AsyncRead + Unpin,
{
    match read_message::<_, ClientMessage>(reader).await.unwrap() {
        ClientMessage::Request {
            request_id,
            request,
        } => (request_id, request),
    }
}

async fn respond<W>(writer: &mut W, request_id: RequestId, response: ApiResponse)
where
    W: AsyncWrite + Unpin,
{
    write_message(
        writer,
        &ServerMessage::Response {
            request_id,
            response,
        },
    )
    .await
    .unwrap();
}

fn hello_response() -> ApiResponse {
    ApiResponse::Hello {
        version: API_VERSION,
        daemon_version: "test".into(),
    }
}

async fn handshake<R, W>(reader: &mut R, writer: &mut W)
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let (request_id, request) = next_request(reader).await;
    assert_eq!(
        request,
        ApiRequest::Hello {
            version: API_VERSION
        }
    );
    respond(writer, request_id, hello_response()).await;
}

#[tokio::test]
async fn hello_and_status_round_trip() {
    let (_dir, path) = temp_socket();
    let server = start_server(&path, |stream| async move {
        let (mut reader, mut writer) = stream.into_split();
        handshake(&mut reader, &mut writer).await;
        let (request_id, request) = next_request(&mut reader).await;
        assert_eq!(request, ApiRequest::Status);
        respond(
            &mut writer,
            request_id,
            ApiResponse::Status {
                pid: 42,
                connected: false,
                device: None,
            },
        )
        .await;
    });

    let client = Client::connect(&path).await.unwrap();
    let response = client.call(ApiRequest::Status).await.unwrap();
    assert_eq!(
        response,
        ApiResponse::Status {
            pid: 42,
            connected: false,
            device: None,
        }
    );
    server.await.unwrap();
}

#[tokio::test]
async fn request_ids_are_nonzero_and_echoed() {
    let (_dir, path) = temp_socket();
    let server = start_server(&path, |stream| async move {
        let (mut reader, mut writer) = stream.into_split();
        let (hello_id, request) = next_request(&mut reader).await;
        assert_eq!(
            request,
            ApiRequest::Hello {
                version: API_VERSION
            }
        );
        assert_eq!(hello_id, 0);
        respond(&mut writer, hello_id, hello_response()).await;

        let (request_id, request) = next_request(&mut reader).await;
        assert_eq!(request, ApiRequest::Status);
        assert!(request_id >= 1);
        assert!(request_id > hello_id);
        respond(
            &mut writer,
            request_id,
            ApiResponse::Status {
                pid: 7,
                connected: false,
                device: None,
            },
        )
        .await;
    });

    let client = Client::connect(&path).await.unwrap();
    let response = client.call(ApiRequest::Status).await.unwrap();
    assert_eq!(
        response,
        ApiResponse::Status {
            pid: 7,
            connected: false,
            device: None,
        }
    );
    server.await.unwrap();
}

#[tokio::test]
async fn out_of_order_responses_correlate() {
    let (_dir, path) = temp_socket();
    let first_request = ApiRequest::Get {
        path: "first".into(),
        bank: None,
        preset: None,
    };
    let second_request = ApiRequest::Get {
        path: "second".into(),
        bank: None,
        preset: None,
    };
    let first_seen = first_request.clone();
    let second_seen = second_request.clone();
    let server = start_server(&path, move |stream| async move {
        let (mut reader, mut writer) = stream.into_split();
        handshake(&mut reader, &mut writer).await;

        let (first_id, request) = next_request(&mut reader).await;
        assert_eq!(request, first_seen);
        let (second_id, request) = next_request(&mut reader).await;
        assert_eq!(request, second_seen);

        respond(&mut writer, second_id, ApiResponse::Ok).await;
        respond(
            &mut writer,
            first_id,
            ApiResponse::Status {
                pid: 1,
                connected: true,
                device: None,
            },
        )
        .await;
    });

    let client = Client::connect(&path).await.unwrap();
    let (first, second) = tokio::join!(client.call(first_request), client.call(second_request));
    assert_eq!(
        first.unwrap(),
        ApiResponse::Status {
            pid: 1,
            connected: true,
            device: None,
        }
    );
    assert_eq!(second.unwrap(), ApiResponse::Ok);
    server.await.unwrap();
}

#[tokio::test]
async fn version_mismatch_is_protocol_error() {
    let (_dir, path) = temp_socket();
    let server = start_server(&path, |stream| async move {
        let (mut reader, mut writer) = stream.into_split();
        let (request_id, request) = next_request(&mut reader).await;
        assert_eq!(
            request,
            ApiRequest::Hello {
                version: API_VERSION
            }
        );
        respond(
            &mut writer,
            request_id,
            ApiResponse::Hello {
                version: 99,
                daemon_version: "future".into(),
            },
        )
        .await;
    });

    match Client::connect(&path).await {
        Err(ClientError::Protocol(message)) => assert!(message.contains("99"), "{message}"),
        Err(other) => panic!("unexpected error: {other:?}"),
        Ok(_) => panic!("connect unexpectedly succeeded"),
    }
    server.await.unwrap();
}

#[tokio::test]
async fn api_error_is_client_error() {
    let (_dir, path) = temp_socket();
    let server = start_server(&path, |stream| async move {
        let (mut reader, mut writer) = stream.into_split();
        handshake(&mut reader, &mut writer).await;
        let (request_id, request) = next_request(&mut reader).await;
        assert_eq!(request, ApiRequest::Status);
        respond(
            &mut writer,
            request_id,
            ApiResponse::Error {
                code: ApiErrorCode::InvalidArgument,
                message: "bad request".into(),
                details: None,
            },
        )
        .await;
    });

    let client = Client::connect(&path).await.unwrap();
    match client.call(ApiRequest::Status).await.unwrap_err() {
        ClientError::Api(error) => {
            assert_eq!(error.code, ApiErrorCode::InvalidArgument);
            assert_eq!(error.message, "bad request");
        }
        other => panic!("unexpected error: {other:?}"),
    }
    server.await.unwrap();
}

#[tokio::test]
async fn missing_socket_is_unavailable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("missing.sock");
    match Client::connect(&path).await {
        Err(ClientError::Unavailable(_)) => {}
        Err(other) => panic!("unexpected error: {other:?}"),
        Ok(_) => panic!("connect unexpectedly succeeded"),
    }
}

#[tokio::test(start_paused = true)]
async fn request_timeout_is_api_timeout() {
    let (_dir, path) = temp_socket();
    let _server = start_server(&path, |stream| async move {
        let (mut reader, mut writer) = stream.into_split();
        handshake(&mut reader, &mut writer).await;
        let (_request_id, request) = next_request(&mut reader).await;
        assert_eq!(request, ApiRequest::Status);
        std::future::pending::<()>().await;
    });

    let client = Client::connect(&path).await.unwrap();
    match client.call(ApiRequest::Status).await.unwrap_err() {
        ClientError::Api(error) => assert_eq!(error.code, ApiErrorCode::Timeout),
        other => panic!("unexpected error: {other:?}"),
    }
}

#[tokio::test]
async fn call_after_server_disconnect_is_protocol_error() {
    let (_dir, path) = temp_socket();
    let server = start_server(&path, |stream| async move {
        let (mut reader, mut writer) = stream.into_split();
        handshake(&mut reader, &mut writer).await;
        let (_request_id, request) = next_request(&mut reader).await;
        assert_eq!(request, ApiRequest::Status);
    });

    let client = Client::connect(&path).await.unwrap();
    let result =
        tokio::time::timeout(Duration::from_secs(1), client.call(ApiRequest::Status)).await;
    match result {
        Ok(Err(ClientError::Protocol(_))) => {}
        Ok(other) => panic!("unexpected result: {other:?}"),
        Err(_) => panic!("call did not fail within one second of the server disconnecting"),
    }
    server.await.unwrap();
}

#[tokio::test]
async fn handshake_eof_is_protocol_error() {
    let (_dir, path) = temp_socket();
    let server = start_server(&path, |stream| async move {
        let (_reader, _writer) = stream.into_split();
    });

    match Client::connect(&path).await {
        Err(ClientError::Protocol(_)) => {}
        Err(other) => panic!("unexpected error: {other:?}"),
        Ok(_) => panic!("connect unexpectedly succeeded"),
    }
    server.await.unwrap();
}

#[tokio::test]
async fn connect_or_spawn_uses_a_running_daemon() {
    let (_dir, path) = temp_socket();
    let server = start_server(&path, |stream| async move {
        let (mut reader, mut writer) = stream.into_split();
        handshake(&mut reader, &mut writer).await;
        let (request_id, request) = next_request(&mut reader).await;
        assert_eq!(request, ApiRequest::Status);
        respond(&mut writer, request_id, ApiResponse::Ok).await;
    });

    let client = connect_or_spawn_with_daemon(&path, Some(Path::new("/nonexistent/enya-daemon")))
        .await
        .unwrap();
    assert_eq!(
        client.call(ApiRequest::Status).await.unwrap(),
        ApiResponse::Ok
    );
    server.await.unwrap();
}

#[tokio::test]
async fn connect_or_spawn_missing_daemon_is_spawn_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("enya.sock");
    match connect_or_spawn_with_daemon(&path, Some(Path::new("/nonexistent/enya-daemon"))).await {
        Err(ClientError::Spawn(_)) => {}
        Err(other) => panic!("unexpected error: {other:?}"),
        Ok(_) => panic!("connect unexpectedly succeeded"),
    }
}

#[tokio::test(start_paused = true)]
async fn connect_or_spawn_deadline_is_timeout() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("enya.sock");
    let script = dir.path().join("exit-daemon.sh");
    std::fs::write(&script, "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

    match connect_or_spawn_with_daemon(&path, Some(&script)).await {
        Err(ClientError::Timeout) => {}
        Err(other) => panic!("unexpected error: {other:?}"),
        Ok(_) => panic!("connect unexpectedly succeeded"),
    }
}

#[test]
fn explicit_daemon_path_wins() {
    assert_eq!(
        resolve_daemon_path(Some(Path::new("/tmp/my-daemon"))),
        PathBuf::from("/tmp/my-daemon")
    );
}

#[test]
fn call_timeout_is_ninety_seconds() {
    assert_eq!(enya_client::CALL_TIMEOUT, Duration::from_secs(90));
}

#[test]
fn api_version_is_two() {
    assert_eq!(API_VERSION, 2);
}

#[test]
fn api_error_details_round_trip() {
    let response = ApiResponse::Error {
        code: ApiErrorCode::EffectNotApplied,
        message: "mismatch".into(),
        details: Some(ApiErrorDetails::ToneName {
            expected: ToneNameState {
                bank: 0,
                preset: 0,
                name: "A".into(),
            },
            actual: ToneNameState {
                bank: 0,
                preset: 0,
                name: "B".into(),
            },
        }),
    };
    let json = serde_json::to_string(&response).unwrap();
    let back: ApiResponse = serde_json::from_str(&json).unwrap();
    assert_eq!(back, response);
}

#[test]
fn api_error_details_capability_uses_adjacent_tags() {
    let details = ApiErrorDetails::Capability {
        expected: CapabilityValue::Integer(51),
        actual: CapabilityValue::Text("on".into()),
    };
    assert_eq!(
        serde_json::to_value(&details).unwrap(),
        serde_json::json!({
            "type": "capability",
            "data": {
                "expected": { "type": "integer", "data": 51 },
                "actual": { "type": "text", "data": "on" },
            },
        })
    );
}

#[test]
fn reset_status_value_uses_adjacent_tags() {
    assert_eq!(
        serde_json::to_value(ApiValue::ResetStatus(5)).unwrap(),
        serde_json::json!({ "type": "reset_status", "data": 5 })
    );
}

#[test]
fn device_summary_carries_supported() {
    let summary = DeviceSummary {
        id: "x".into(),
        name: Some("NEXG2 System".into()),
        rssi: Some(-40),
        supported: true,
    };
    let json = serde_json::to_string(&summary).unwrap();
    assert!(json.contains("\"supported\":true"));
}
