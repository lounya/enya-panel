use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::net::UnixStream;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::api::{
    API_VERSION, ApiError, ApiErrorCode, ApiRequest, ApiResponse, ClientMessage, RequestId,
    ServerMessage,
};
use crate::error::ClientError;
use crate::wire::{read_message, write_message};

type PendingSender = oneshot::Sender<Result<ApiResponse, ClientError>>;
type PendingMap = Arc<Mutex<HashMap<RequestId, PendingSender>>>;

struct PendingGuard {
    pending: PendingMap,
    request_id: RequestId,
}

impl Drop for PendingGuard {
    fn drop(&mut self) {
        let _ = self.pending.lock().unwrap().remove(&self.request_id);
    }
}

pub struct Client {
    next_request_id: AtomicU64,
    requests: mpsc::Sender<ClientMessage>,
    pending: PendingMap,
    closed: Arc<AtomicBool>,
    _writer: JoinHandle<()>,
    _reader: JoinHandle<()>,
}

pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
pub const CALL_TIMEOUT: Duration = Duration::from_secs(90);

impl Drop for Client {
    fn drop(&mut self) {
        self._writer.abort();
        self._reader.abort();
    }
}

impl Client {
    pub async fn connect(socket_path: &Path) -> Result<Self, ClientError> {
        let stream = match UnixStream::connect(socket_path).await {
            Ok(stream) => stream,
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::NotFound | ErrorKind::ConnectionRefused
                ) =>
            {
                return Err(ClientError::Unavailable(error.to_string()));
            }
            Err(error) => return Err(ClientError::Io(error)),
        };
        let (mut read_half, mut write_half) = stream.into_split();
        let (requests, mut request_rx) = mpsc::channel::<ClientMessage>(32);
        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        let closed = Arc::new(AtomicBool::new(false));

        let writer_pending = pending.clone();
        let writer_closed = closed.clone();
        let writer = tokio::spawn(async move {
            while let Some(message) = request_rx.recv().await {
                if write_message(&mut write_half, &message).await.is_err() {
                    writer_closed.store(true, Ordering::SeqCst);
                    let waiting: Vec<_> = writer_pending
                        .lock()
                        .unwrap()
                        .drain()
                        .map(|(_, sender)| sender)
                        .collect();
                    for sender in waiting {
                        let _ = sender.send(Err(ClientError::Closed));
                    }
                    break;
                }
            }
        });

        let reader_pending = pending.clone();
        let reader_closed = closed.clone();
        let reader = tokio::spawn(async move {
            loop {
                match read_message::<_, ServerMessage>(&mut read_half).await {
                    Ok(ServerMessage::Response {
                        request_id,
                        response,
                    }) => {
                        let sender = reader_pending.lock().unwrap().remove(&request_id);
                        if let Some(sender) = sender {
                            let _ = sender.send(Ok(response));
                        }
                    }
                    Err(_) => {
                        reader_closed.store(true, Ordering::SeqCst);
                        let waiting: Vec<_> = reader_pending
                            .lock()
                            .unwrap()
                            .drain()
                            .map(|(_, sender)| sender)
                            .collect();
                        for sender in waiting {
                            let _ = sender.send(Err(ClientError::Closed));
                        }
                        break;
                    }
                }
            }
        });

        let client = Self {
            next_request_id: AtomicU64::new(1),
            requests,
            pending,
            closed,
            _writer: writer,
            _reader: reader,
        };

        match tokio::time::timeout(
            HANDSHAKE_TIMEOUT,
            client.request_raw(
                0,
                ApiRequest::Hello {
                    version: API_VERSION,
                },
            ),
        )
        .await
        {
            Err(_) => Err(ClientError::Timeout),
            Ok(Err(error)) => Err(error),
            Ok(Ok(ApiResponse::Hello { version, .. })) if version == API_VERSION => Ok(client),
            Ok(Ok(ApiResponse::Hello { version, .. })) => Err(ClientError::VersionMismatch {
                daemon: Some(version),
                expected: API_VERSION,
            }),
            Ok(Ok(ApiResponse::Error {
                code: ApiErrorCode::VersionMismatch,
                message,
                details,
            })) => Err(ClientError::Api(ApiError {
                code: ApiErrorCode::VersionMismatch,
                message,
                details,
            })),
            Ok(Ok(other)) => Err(ClientError::Protocol(format!(
                "unexpected handshake response: {other:?}"
            ))),
        }
    }

    pub async fn call(&self, request: ApiRequest) -> Result<ApiResponse, ClientError> {
        self.call_with_timeout(request, CALL_TIMEOUT).await
    }

    pub async fn call_with_timeout(
        &self,
        request: ApiRequest,
        timeout: Duration,
    ) -> Result<ApiResponse, ClientError> {
        let request_id = self.next_request_id.fetch_add(1, Ordering::Relaxed);
        let result = tokio::time::timeout(timeout, self.request_raw(request_id, request)).await;
        let response = match result {
            Ok(result) => result?,
            Err(_) => {
                let _ = self.pending.lock().unwrap().remove(&request_id);
                return Err(ClientError::Api(ApiError {
                    code: ApiErrorCode::Timeout,
                    message: "request timed out".into(),
                    details: None,
                }));
            }
        };
        match response {
            ApiResponse::Error {
                code,
                message,
                details,
            } => Err(ClientError::Api(ApiError {
                code,
                message,
                details,
            })),
            response => Ok(response),
        }
    }

    async fn request_raw(
        &self,
        request_id: RequestId,
        request: ApiRequest,
    ) -> Result<ApiResponse, ClientError> {
        let (sender, receiver) = oneshot::channel();
        self.pending.lock().unwrap().insert(request_id, sender);
        // A cancelled caller drops the receiver; the guard keeps the map from leaking its sender.
        let _guard = PendingGuard {
            pending: self.pending.clone(),
            request_id,
        };
        if self.closed.load(Ordering::SeqCst) {
            return Err(ClientError::Closed);
        }
        if self
            .requests
            .send(ClientMessage::Request {
                request_id,
                request,
            })
            .await
            .is_err()
        {
            return Err(ClientError::Closed);
        }
        receiver.await.map_err(|_| ClientError::Closed)?
    }
}
