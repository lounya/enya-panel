use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::Duration;

use enya_client::{
    API_VERSION, ApiErrorCode, ApiRequest, ApiResponse, Client, ClientError, ClientMessage,
    RequestId, ServerMessage, read_message, resolve_daemon_path, write_message,
};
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
