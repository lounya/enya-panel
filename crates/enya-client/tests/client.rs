use std::future::Future;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use enya_client::api::ApiErrorDetails;
use enya_client::{
    API_VERSION, ApiError, ApiErrorCode, ApiRequest, ApiResponse, ApiValue, CapabilityValue,
    Client, ClientError, ClientMessage, DeviceSummary, RequestId, ServerMessage,
    connect_or_spawn_with_daemon, read_message, resolve_daemon_path, write_message,
};
use enya_core::{
    CloneEqState, CompState, DelayState, DistState, DryState, EqState, Event, FxState, LampState,
    OctaveState, ReverbState, ToneNameState, ToneState, ToolsState, VoiceReverbState,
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
async fn version_mismatch_is_typed() {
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
        Err(ClientError::VersionMismatch {
            daemon: Some(99),
            expected: API_VERSION,
        }) => {}
        Err(other) => panic!("unexpected error: {other:?}"),
        Ok(_) => panic!("connect unexpectedly succeeded"),
    }
    server.await.unwrap();
}

#[tokio::test]
async fn daemon_version_error_preserves_the_message() {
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
            ApiResponse::Error {
                code: ApiErrorCode::VersionMismatch,
                message: "daemon too old".into(),
                details: None,
            },
        )
        .await;
    });

    match Client::connect(&path).await {
        Err(ClientError::Api(ApiError {
            code: ApiErrorCode::VersionMismatch,
            message,
            details: None,
        })) => assert_eq!(message, "daemon too old"),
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

#[tokio::test(start_paused = true)]
async fn call_with_timeout_survives_past_the_default_timeout() {
    let (_dir, path) = temp_socket();
    let _server = start_server(&path, |stream| async move {
        let (mut reader, mut writer) = stream.into_split();
        handshake(&mut reader, &mut writer).await;
        let (request_id, request) = next_request(&mut reader).await;
        assert_eq!(request, ApiRequest::Status);
        tokio::time::sleep(Duration::from_secs(120)).await;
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
    let response = client
        .call_with_timeout(ApiRequest::Status, Duration::from_secs(600))
        .await
        .unwrap();
    assert!(matches!(response, ApiResponse::Status { pid: 7, .. }));
}

#[tokio::test(start_paused = true)]
async fn call_with_timeout_expires_at_the_given_duration() {
    let (_dir, path) = temp_socket();
    let _server = start_server(&path, |stream| async move {
        let (mut reader, mut writer) = stream.into_split();
        handshake(&mut reader, &mut writer).await;
        let _ = next_request(&mut reader).await;
        std::future::pending::<()>().await;
    });

    let client = Client::connect(&path).await.unwrap();
    match client
        .call_with_timeout(ApiRequest::Status, Duration::from_secs(1))
        .await
        .unwrap_err()
    {
        ClientError::Api(error) => assert_eq!(error.code, ApiErrorCode::Timeout),
        other => panic!("unexpected error: {other:?}"),
    }
}

#[tokio::test]
async fn call_after_server_disconnect_is_closed() {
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
        Ok(Err(ClientError::Closed)) => {}
        Ok(other) => panic!("unexpected result: {other:?}"),
        Err(_) => panic!("call did not fail within one second of the server disconnecting"),
    }
    server.await.unwrap();
}

#[tokio::test]
async fn handshake_eof_is_closed() {
    let (_dir, path) = temp_socket();
    let server = start_server(&path, |stream| async move {
        let (_reader, _writer) = stream.into_split();
    });

    match Client::connect(&path).await {
        Err(ClientError::Closed) => {}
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
fn api_version_is_seven() {
    assert_eq!(API_VERSION, 7);
}

#[test]
fn stage3_read_requests_round_trip() {
    let request = ApiRequest::Tone;
    let json = serde_json::to_string(&request).unwrap();
    assert_eq!(json, r#"{"type":"tone"}"#);

    assert_eq!(
        serde_json::to_string(&ApiRequest::Tools).unwrap(),
        r#"{"type":"tools"}"#
    );
    assert_eq!(
        serde_json::to_string(&ApiRequest::CloneEq).unwrap(),
        r#"{"type":"clone_eq"}"#
    );
}

#[test]
fn from_event_covers_stage3_events() {
    let event = Event::Lamp(LampState {
        mode: 1,
        red: 2,
        green: 3,
        blue: 4,
    });
    assert!(matches!(
        ApiValue::from_event(&event),
        Some(ApiValue::Lamp(_))
    ));
    let event = Event::Tools(ToolsState {
        bpm: 80,
        ..ToolsState::default()
    });
    assert!(matches!(
        ApiValue::from_event(&event),
        Some(ApiValue::Tools(_))
    ));
    let event = Event::CloneEq(CloneEqState {
        switch: 0,
        kind: 0,
        freqs: [1000; 20],
        gains: [12; 20],
    });
    assert!(matches!(
        ApiValue::from_event(&event),
        Some(ApiValue::CloneEq(_))
    ));
}

#[test]
fn from_event_maps_each_tone_block() {
    fn tone(value: ApiValue) -> ToneState {
        match value {
            ApiValue::Tone(state) => state,
            other => panic!("unexpected value: {other:?}"),
        }
    }

    let guitar_eq = EqState {
        switch: 1,
        kind: 0,
        bands: [10; 10],
        level: 60,
    };
    assert_eq!(
        tone(ApiValue::from_event(&Event::GuitarEq(guitar_eq)).unwrap()),
        ToneState {
            guitar_eq: Some(guitar_eq),
            ..ToneState::default()
        }
    );

    let voice_eq = EqState {
        switch: 1,
        kind: 1,
        bands: [20; 10],
        level: 70,
    };
    assert_eq!(
        tone(ApiValue::from_event(&Event::VoiceEq(voice_eq)).unwrap()),
        ToneState {
            voice_eq: Some(voice_eq),
            ..ToneState::default()
        }
    );

    let bt_eq = EqState {
        switch: 1,
        kind: 2,
        bands: [30; 10],
        level: 80,
    };
    assert_eq!(
        tone(ApiValue::from_event(&Event::BtEq(bt_eq)).unwrap()),
        ToneState {
            bt_eq: Some(bt_eq),
            ..ToneState::default()
        }
    );

    let voice_reverb = VoiceReverbState {
        switch: 1,
        kind: 2,
        level: 40,
    };
    assert_eq!(
        tone(ApiValue::from_event(&Event::VoiceReverb(voice_reverb)).unwrap()),
        ToneState {
            voice_reverb: Some(voice_reverb),
            ..ToneState::default()
        }
    );

    let comp = CompState {
        switch: 1,
        attack: 10,
        release: 20,
        level: 30,
        ratio: 40,
        threshold: 50,
    };
    assert_eq!(
        tone(ApiValue::from_event(&Event::Comp(comp)).unwrap()),
        ToneState {
            comp: Some(comp),
            ..ToneState::default()
        }
    );

    let dist = DistState {
        switch: 1,
        level: 2,
        gain: 3,
        tone: 4,
        mix: 5,
    };
    assert_eq!(
        tone(ApiValue::from_event(&Event::Dist(dist)).unwrap()),
        ToneState {
            dist: Some(dist),
            ..ToneState::default()
        }
    );

    let octave = OctaveState {
        switch: 1,
        dry: 2,
        wet: 3,
    };
    assert_eq!(
        tone(ApiValue::from_event(&Event::Octave(octave)).unwrap()),
        ToneState {
            octave: Some(octave),
            ..ToneState::default()
        }
    );

    let fx = FxState {
        switch: 1,
        kind: 2,
        pre_delay: 3,
        level: 4,
        rate: 5,
        depth: 6,
        range: 7,
        mix: 8,
    };
    assert_eq!(
        tone(ApiValue::from_event(&Event::Fx(fx)).unwrap()),
        ToneState {
            fx: Some(fx),
            ..ToneState::default()
        }
    );

    let dry = DryState {
        switch: 1,
        level: 2,
    };
    assert_eq!(
        tone(ApiValue::from_event(&Event::Dry(dry)).unwrap()),
        ToneState {
            dry: Some(dry),
            ..ToneState::default()
        }
    );

    let delay = DelayState {
        switch: 1,
        kind: 2,
        time: 3,
        feedback: 4,
        level: 5,
    };
    assert_eq!(
        tone(ApiValue::from_event(&Event::Delay(delay)).unwrap()),
        ToneState {
            delay: Some(delay),
            ..ToneState::default()
        }
    );

    let reverb = ReverbState {
        switch: 1,
        kind: 2,
        decay: 3,
        pre_delay: 4,
        lp: 5,
        hp: 6,
        level: 7,
    };
    assert_eq!(
        tone(ApiValue::from_event(&Event::Reverb(reverb)).unwrap()),
        ToneState {
            reverb: Some(reverb),
            ..ToneState::default()
        }
    );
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
