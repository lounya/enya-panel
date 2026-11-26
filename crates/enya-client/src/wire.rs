use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::error::ClientError;

pub const MAX_RECORD_LEN: usize = 1024 * 1024;

pub async fn write_message<W, T>(writer: &mut W, message: &T) -> Result<(), ClientError>
where
    W: AsyncWrite + Unpin,
    T: Serialize,
{
    let payload = serde_json::to_vec(message)
        .map_err(|error| ClientError::Protocol(format!("encode failed: {error}")))?;
    if payload.is_empty() || payload.len() > MAX_RECORD_LEN {
        return Err(ClientError::Protocol(format!(
            "record length {} is outside 1..={MAX_RECORD_LEN}",
            payload.len()
        )));
    }
    writer
        .write_all(&(payload.len() as u32).to_be_bytes())
        .await?;
    writer.write_all(&payload).await?;
    writer.flush().await?;
    Ok(())
}

pub async fn read_message<R, T>(reader: &mut R) -> Result<T, ClientError>
where
    R: AsyncRead + Unpin,
    T: DeserializeOwned,
{
    let mut header = [0u8; 4];
    reader.read_exact(&mut header).await?;
    let len = u32::from_be_bytes(header) as usize;
    if len == 0 || len > MAX_RECORD_LEN {
        return Err(ClientError::Protocol(format!(
            "record length {len} is outside 1..={MAX_RECORD_LEN}"
        )));
    }
    let mut payload = vec![0u8; len];
    reader.read_exact(&mut payload).await?;
    serde_json::from_slice(&payload)
        .map_err(|error| ClientError::Protocol(format!("invalid JSON record: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{ApiErrorCode, ApiRequest, ApiResponse, ApiValue, ServerMessage};
    use crate::error::ClientError;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn record_round_trip() {
        let (mut a, mut b) = tokio::io::duplex(1024);
        let message = ServerMessage::Response {
            request_id: 7,
            response: ApiResponse::Ok,
        };
        write_message(&mut a, &message).await.unwrap();
        let decoded: ServerMessage = read_message(&mut b).await.unwrap();
        assert_eq!(decoded, message);
    }

    #[tokio::test]
    async fn split_record_across_reads() {
        let (mut a, mut b) = tokio::io::duplex(64);
        let message = ServerMessage::Response {
            request_id: 9,
            response: ApiResponse::Status {
                pid: 1,
                connected: false,
                device: None,
            },
        };
        let payload = serde_json::to_vec(&message).unwrap();
        let mut bytes = (payload.len() as u32).to_be_bytes().to_vec();
        bytes.extend_from_slice(&payload);
        let second = bytes.split_off(9);
        let first = bytes;
        a.write_all(&first).await.unwrap();
        let writer = tokio::spawn(async move {
            a.write_all(&second).await.unwrap();
        });
        let decoded: ServerMessage = read_message(&mut b).await.unwrap();
        writer.await.unwrap();
        assert_eq!(decoded, message);
    }

    #[tokio::test]
    async fn two_records_in_one_read() {
        let (mut a, mut b) = tokio::io::duplex(1024);
        let first = ServerMessage::Response {
            request_id: 1,
            response: ApiResponse::Ok,
        };
        let second = ServerMessage::Response {
            request_id: 2,
            response: ApiResponse::Ok,
        };
        let mut bytes = Vec::new();
        for message in [&first, &second] {
            let payload = serde_json::to_vec(message).unwrap();
            bytes.extend_from_slice(&(payload.len() as u32).to_be_bytes());
            bytes.extend_from_slice(&payload);
        }
        a.write_all(&bytes).await.unwrap();
        let one: ServerMessage = read_message(&mut b).await.unwrap();
        let two: ServerMessage = read_message(&mut b).await.unwrap();
        assert_eq!(one, first);
        assert_eq!(two, second);
    }

    #[tokio::test]
    async fn zero_length_is_rejected() {
        let (mut a, mut b) = tokio::io::duplex(16);
        a.write_all(&0u32.to_be_bytes()).await.unwrap();
        let error = read_message::<_, ServerMessage>(&mut b).await.unwrap_err();
        assert!(matches!(error, ClientError::Protocol(_)));
    }

    #[tokio::test]
    async fn oversized_length_is_rejected() {
        let (mut a, mut b) = tokio::io::duplex(16);
        a.write_all(&((MAX_RECORD_LEN as u32) + 1).to_be_bytes())
            .await
            .unwrap();
        let error = read_message::<_, ServerMessage>(&mut b).await.unwrap_err();
        assert!(matches!(error, ClientError::Protocol(_)));
    }

    #[tokio::test]
    async fn overlong_payload_is_rejected_before_writing() {
        let (mut a, mut b) = tokio::io::duplex(64);
        let message = ServerMessage::Response {
            request_id: 3,
            response: ApiResponse::Error {
                code: ApiErrorCode::Internal,
                message: "x".repeat(MAX_RECORD_LEN + 1),
                details: None,
            },
        };
        let error = write_message(&mut a, &message).await.unwrap_err();
        assert!(matches!(error, ClientError::Protocol(_)));
        drop(a);
        let mut written = Vec::new();
        b.read_to_end(&mut written).await.unwrap();
        assert!(
            written.is_empty(),
            "the writer emitted {} bytes for an overlong payload",
            written.len()
        );
    }

    #[tokio::test]
    async fn bad_json_is_rejected() {
        let (mut a, mut b) = tokio::io::duplex(64);
        let payload = b"not json";
        a.write_all(&(payload.len() as u32).to_be_bytes())
            .await
            .unwrap();
        a.write_all(payload).await.unwrap();
        let error = read_message::<_, ServerMessage>(&mut b).await.unwrap_err();
        assert!(matches!(error, ClientError::Protocol(_)));
    }

    #[tokio::test]
    async fn trailing_bytes_are_rejected() {
        let (mut a, mut b) = tokio::io::duplex(128);
        let message = ServerMessage::Response {
            request_id: 1,
            response: ApiResponse::Ok,
        };
        let mut payload = serde_json::to_vec(&message).unwrap();
        payload.push(b'x');
        a.write_all(&(payload.len() as u32).to_be_bytes())
            .await
            .unwrap();
        a.write_all(&payload).await.unwrap();
        let error = read_message::<_, ServerMessage>(&mut b).await.unwrap_err();
        assert!(matches!(error, ClientError::Protocol(_)));
    }

    #[test]
    fn api_messages_use_adjacent_tags() {
        let request = ApiRequest::Get {
            path: "mixer.console".into(),
            bank: None,
            preset: None,
        };
        let json = serde_json::to_value(&request).unwrap();
        assert_eq!(json["type"], "get");
        assert_eq!(json["data"]["path"], "mixer.console");

        let value = ApiValue::ActiveState(1);
        let json = serde_json::to_value(&value).unwrap();
        assert_eq!(json["type"], "active_state");
        assert_eq!(json["data"], 1);
    }
}
