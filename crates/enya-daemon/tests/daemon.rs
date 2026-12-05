#![cfg(debug_assertions)]

use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use enya_client::{
    API_VERSION, ApiErrorCode, ApiErrorDetails, ApiRequest, ApiResponse, ApiValue, CapabilityValue,
    Client, ClientError, ClientMessage, DeviceInfo, DeviceSelector, DeviceSummary, ProfileSource,
    ServerMessage, connect_or_spawn_with_daemon, lock_path_for, read_message, write_message,
};
use enya_core::CapabilityId;
use tempfile::TempDir;
use tokio::io::AsyncWriteExt;
use tokio::net::UnixStream;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::time::{Instant, sleep, timeout};

struct Daemon {
    child: Option<std::process::Child>,
    _dir: TempDir,
    socket: PathBuf,
}

impl Daemon {
    fn spawn() -> Self {
        Self::spawn_in(tempfile::tempdir().unwrap())
    }

    fn spawn_in(dir: TempDir) -> Self {
        let socket = dir.path().join("enya.sock");
        let child = Self::child(&socket, "--mock");
        Self {
            child: Some(child),
            _dir: dir,
            socket,
        }
    }

    fn spawn_nexg2() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("enya.sock");
        let child = Self::child(&socket, "--mock-nexg2");
        Self {
            child: Some(child),
            _dir: dir,
            socket,
        }
    }

    fn spawn_at(socket: PathBuf) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let child = Self::child(&socket, "--mock");
        Self {
            child: Some(child),
            _dir: dir,
            socket,
        }
    }

    fn spawn_with_db_path(path: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("enya.sock");
        let child = Command::new(env!("CARGO_BIN_EXE_enya-daemon"))
            .arg("--mock-nexg2")
            .arg("--socket-path")
            .arg(&socket)
            .arg("--db-path")
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn enya-daemon");
        Self {
            child: Some(child),
            _dir: dir,
            socket,
        }
    }

    fn child(socket: &Path, transport_flag: &str) -> Child {
        Command::new(env!("CARGO_BIN_EXE_enya-daemon"))
            .arg(transport_flag)
            .arg("--socket-path")
            .arg(socket)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn enya-daemon")
    }

    fn pid(&self) -> u32 {
        self.child.as_ref().unwrap().id()
    }

    fn try_wait(&mut self) -> Option<std::process::ExitStatus> {
        let child = self.child.as_mut()?;
        let status = child.try_wait().expect("query daemon status");
        if status.is_some() {
            self.child.take();
        }
        status
    }

    fn wait(&mut self) -> std::process::ExitStatus {
        self.child.take().unwrap().wait().unwrap()
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

async fn wait_for_socket(path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if path.exists() {
            return;
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("socket {} did not appear", path.display());
}

async fn wait_for_gone(path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if !path.exists() {
            return;
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("socket {} was not removed", path.display());
}

async fn raw_handshake(path: &Path) -> (OwnedReadHalf, OwnedWriteHalf) {
    let stream = UnixStream::connect(path).await.expect("connect to daemon");
    let (mut reader, mut writer) = stream.into_split();
    write_message(
        &mut writer,
        &ClientMessage::Request {
            request_id: 0,
            request: ApiRequest::Hello {
                version: API_VERSION,
            },
        },
    )
    .await
    .unwrap();
    match read_message::<_, ServerMessage>(&mut reader).await.unwrap() {
        ServerMessage::Response {
            request_id,
            response,
        } => {
            assert_eq!(request_id, 0);
            match response {
                ApiResponse::Hello { version, .. } => assert_eq!(version, API_VERSION),
                other => panic!("unexpected handshake response: {other:?}"),
            }
        }
    }
    (reader, writer)
}

async fn connect_client(socket: &Path) -> Client {
    Client::connect(socket).await.expect("connect client")
}

async fn status_of(client: &Client) -> (u32, bool) {
    match client.call(ApiRequest::Status).await.unwrap() {
        ApiResponse::Status { pid, connected, .. } => (pid, connected),
        other => panic!("unexpected status response: {other:?}"),
    }
}

async fn scan(client: &Client, timeout_ms: u64) -> Vec<DeviceSummary> {
    match client.call(ApiRequest::Scan { timeout_ms }).await.unwrap() {
        ApiResponse::Devices { devices } => devices,
        other => panic!("unexpected scan response: {other:?}"),
    }
}

async fn connect_auto(client: &Client) -> DeviceSummary {
    match client
        .call(ApiRequest::Connect {
            selector: DeviceSelector::Auto,
        })
        .await
        .unwrap()
    {
        ApiResponse::Connected { device } => device,
        other => panic!("unexpected connect response: {other:?}"),
    }
}

async fn info(client: &Client) -> DeviceInfo {
    match client.call(ApiRequest::Info).await.unwrap() {
        ApiResponse::Info { info } => info,
        other => panic!("unexpected info response: {other:?}"),
    }
}

async fn get(client: &Client, path: &str, bank: Option<u8>, preset: Option<u8>) -> ApiValue {
    match client
        .call(ApiRequest::Get {
            path: path.into(),
            bank,
            preset,
        })
        .await
        .unwrap()
    {
        ApiResponse::Value { value } => value,
        other => panic!("unexpected get response: {other:?}"),
    }
}

async fn shutdown(client: &Client) {
    match client.call(ApiRequest::Shutdown).await.unwrap() {
        ApiResponse::Ok => {}
        other => panic!("unexpected shutdown response: {other:?}"),
    }
}

fn mode_of(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn inode_of(path: &Path) -> u64 {
    std::fs::metadata(path).unwrap().ino()
}

fn write_stale_lock(socket: &Path) {
    let lock = lock_path_for(socket);
    std::fs::write(&lock, r#"{"pid":4294967295,"start_time":1}"#).unwrap();
    std::fs::set_permissions(&lock, std::fs::Permissions::from_mode(0o600)).unwrap();
}

#[tokio::test]
async fn socket_and_lock_are_private() {
    let daemon = Daemon::spawn();
    wait_for_socket(&daemon.socket).await;
    let (_reader, _writer) = raw_handshake(&daemon.socket).await;
    assert_eq!(mode_of(&daemon.socket), 0o600);
    let lock = lock_path_for(&daemon.socket);
    assert_eq!(mode_of(&lock), 0o600);
}

#[tokio::test]
async fn hello_and_status() {
    let daemon = Daemon::spawn();
    wait_for_socket(&daemon.socket).await;
    let client = connect_client(&daemon.socket).await;
    let (pid, connected) = status_of(&client).await;
    assert_eq!(pid, daemon.pid());
    assert!(!connected);
}

#[tokio::test]
async fn scan_connect_info_and_get() {
    let daemon = Daemon::spawn();
    wait_for_socket(&daemon.socket).await;
    let client = connect_client(&daemon.socket).await;

    let devices = scan(&client, 100).await;
    let found = devices
        .iter()
        .find(|device| device.id == "mock-nexg-se")
        .expect("mock device in scan results");
    assert_eq!(found.name.as_deref(), Some("NEXG SE System"));

    let device = connect_auto(&client).await;
    assert_eq!(device.id, "mock-nexg-se");

    let info = info(&client).await;
    assert_eq!(info.version.app_version, "4.3.1");
    assert_eq!(info.global.battery, 75);

    assert_eq!(
        get(&client, "mixer.console", None, None).await,
        ApiValue::SoundConsole(enya_core::SoundConsoleState {
            switch: 1,
            kind: 2,
            gt_in: 3,
            channels: Some(enya_core::MixerChannels {
                line_out: 50,
                line_in: 60,
                otg: 70,
                mic: 80,
                hp: 90,
                bt: 40,
                gt: 30
            }),
        })
    );
    assert_eq!(
        get(&client, "preset.tone_name", Some(2), Some(3)).await,
        ApiValue::ToneName(enya_core::ToneNameState {
            bank: 2,
            preset: 3,
            name: "Tone 2-3".into(),
        })
    );
}

#[tokio::test]
async fn request_before_hello_is_rejected() {
    let daemon = Daemon::spawn();
    wait_for_socket(&daemon.socket).await;
    let stream = UnixStream::connect(&daemon.socket).await.unwrap();
    let (mut reader, mut writer) = stream.into_split();
    write_message(
        &mut writer,
        &ClientMessage::Request {
            request_id: 1,
            request: ApiRequest::Status,
        },
    )
    .await
    .unwrap();
    match read_message::<_, ServerMessage>(&mut reader).await.unwrap() {
        ServerMessage::Response {
            request_id,
            response,
        } => {
            assert_eq!(request_id, 1);
            match response {
                ApiResponse::Error { code, .. } => assert_eq!(code, ApiErrorCode::VersionMismatch),
                other => panic!("unexpected response: {other:?}"),
            }
        }
    }
}

#[tokio::test]
async fn hello_version_mismatch_is_rejected() {
    let daemon = Daemon::spawn();
    wait_for_socket(&daemon.socket).await;
    let stream = UnixStream::connect(&daemon.socket).await.unwrap();
    let (mut reader, mut writer) = stream.into_split();
    write_message(
        &mut writer,
        &ClientMessage::Request {
            request_id: 0,
            request: ApiRequest::Hello {
                version: API_VERSION + 1,
            },
        },
    )
    .await
    .unwrap();
    match read_message::<_, ServerMessage>(&mut reader).await.unwrap() {
        ServerMessage::Response {
            request_id,
            response,
        } => {
            assert_eq!(request_id, 0);
            match response {
                ApiResponse::Error { code, .. } => assert_eq!(code, ApiErrorCode::VersionMismatch),
                other => panic!("unexpected response: {other:?}"),
            }
        }
    }
}

#[tokio::test]
async fn request_id_zero_after_handshake_closes_connection() {
    let daemon = Daemon::spawn();
    wait_for_socket(&daemon.socket).await;
    let (mut reader, mut writer) = raw_handshake(&daemon.socket).await;
    write_message(
        &mut writer,
        &ClientMessage::Request {
            request_id: 0,
            request: ApiRequest::Status,
        },
    )
    .await
    .unwrap();
    match read_message::<_, ServerMessage>(&mut reader).await.unwrap() {
        ServerMessage::Response {
            request_id,
            response,
        } => {
            assert_eq!(request_id, 0);
            match response {
                ApiResponse::Error { code, .. } => assert_eq!(code, ApiErrorCode::VersionMismatch),
                other => panic!("unexpected response: {other:?}"),
            }
        }
    }
    let closed = timeout(
        Duration::from_secs(2),
        read_message::<_, ServerMessage>(&mut reader),
    )
    .await
    .expect("the daemon must close the connection after request id 0");
    assert!(closed.is_err(), "expected the connection to close");
}

#[tokio::test]
async fn silent_client_does_not_block_another() {
    let daemon = Daemon::spawn();
    wait_for_socket(&daemon.socket).await;
    let silent = UnixStream::connect(&daemon.socket).await.unwrap();
    let client = connect_client(&daemon.socket).await;
    let (pid, _) = timeout(Duration::from_secs(2), status_of(&client))
        .await
        .expect("status while a silent client is connected");
    assert_eq!(pid, daemon.pid());
    drop(silent);
}

#[tokio::test]
async fn slow_reader_does_not_block_another() {
    let daemon = Daemon::spawn();
    wait_for_socket(&daemon.socket).await;
    let (reader, writer) = raw_handshake(&daemon.socket).await;
    let flood = tokio::spawn(async move {
        let mut writer = writer;
        for request_id in 1..=100_000u64 {
            write_message(
                &mut writer,
                &ClientMessage::Request {
                    request_id,
                    request: ApiRequest::Status,
                },
            )
            .await
            .expect("write flood request");
        }
    });
    sleep(Duration::from_millis(200)).await;
    assert!(
        !flood.is_finished(),
        "the flood client must be blocked on the unread socket"
    );

    let client = connect_client(&daemon.socket).await;
    let (pid, _) = timeout(Duration::from_secs(2), status_of(&client))
        .await
        .expect("status while another client floods the daemon");
    assert_eq!(pid, daemon.pid());

    flood.abort();
    drop(reader);
}

#[tokio::test]
async fn client_disconnect_mid_request_keeps_daemon_alive() {
    let daemon = Daemon::spawn();
    wait_for_socket(&daemon.socket).await;
    let client = connect_client(&daemon.socket).await;
    scan(&client, 100).await;
    connect_auto(&client).await;
    assert_eq!(info(&client).await.version.app_version, "4.3.1");

    let (reader, mut writer) = raw_handshake(&daemon.socket).await;
    write_message(
        &mut writer,
        &ClientMessage::Request {
            request_id: 1,
            request: ApiRequest::Disconnect,
        },
    )
    .await
    .unwrap();
    drop(writer);
    drop(reader);

    let prober = connect_client(&daemon.socket).await;
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        match prober.call(ApiRequest::Info).await {
            Err(ClientError::Api(error)) if error.code == ApiErrorCode::NotConnected => break,
            Ok(_) => {
                assert!(
                    Instant::now() < deadline,
                    "the disconnect side effect was cancelled"
                );
                sleep(Duration::from_millis(10)).await;
            }
            Err(other) => panic!("unexpected info error: {other}"),
        }
    }

    connect_auto(&prober).await;
    assert_eq!(info(&prober).await.version.app_version, "4.3.1");
}

#[tokio::test]
async fn client_disconnect_during_scan_keeps_daemon_alive() {
    let daemon = Daemon::spawn();
    wait_for_socket(&daemon.socket).await;
    let (reader, mut writer) = raw_handshake(&daemon.socket).await;
    write_message(
        &mut writer,
        &ClientMessage::Request {
            request_id: 1,
            request: ApiRequest::Scan { timeout_ms: 3000 },
        },
    )
    .await
    .unwrap();
    drop(writer);
    drop(reader);

    let client = connect_client(&daemon.socket).await;
    let (pid, _) = timeout(Duration::from_millis(900), status_of(&client))
        .await
        .expect("status while the dropped scan is still running");
    assert_eq!(pid, daemon.pid());

    let devices = timeout(Duration::from_secs(5), scan(&client, 100))
        .await
        .expect("scan after the dropped scan finished");
    assert!(devices.iter().any(|device| device.id == "mock-nexg-se"));
}

#[tokio::test]
async fn zero_length_record_closes_only_that_client() {
    let daemon = Daemon::spawn();
    wait_for_socket(&daemon.socket).await;
    let (reader, mut writer) = raw_handshake(&daemon.socket).await;
    writer.write_all(&0u32.to_be_bytes()).await.unwrap();
    drop(writer);
    drop(reader);

    let client = connect_client(&daemon.socket).await;
    let (pid, _) = timeout(Duration::from_secs(2), status_of(&client))
        .await
        .expect("status after a zero-length record");
    assert_eq!(pid, daemon.pid());
}

#[tokio::test]
async fn lock_contention_leaves_one_daemon() {
    let daemon = Daemon::spawn();
    wait_for_socket(&daemon.socket).await;
    let inode = inode_of(&daemon.socket);

    let mut second = Daemon::spawn_at(daemon.socket.clone());
    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(status) = second.try_wait() {
            break status;
        }
        assert!(Instant::now() < deadline, "the losing daemon did not exit");
        sleep(Duration::from_millis(10)).await;
    };
    assert!(status.success(), "the losing daemon must exit successfully");
    assert_eq!(
        inode_of(&daemon.socket),
        inode,
        "the losing daemon must not replace the socket"
    );

    for _ in 0..2 {
        let client = connect_client(&daemon.socket).await;
        let (pid, _) = status_of(&client).await;
        assert_eq!(pid, daemon.pid());
    }
}

#[tokio::test]
async fn racing_daemons_leave_one_winner() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("enya.sock");
    write_stale_lock(&socket);

    let mut first = Daemon::spawn_at(socket.clone());
    let mut second = Daemon::spawn_at(socket.clone());
    let first_pid = first.pid();
    let second_pid = second.pid();

    let deadline = Instant::now() + Duration::from_secs(5);
    let pid = loop {
        let first_exit = first.try_wait();
        let second_exit = second.try_wait();
        match (first_exit, second_exit) {
            (Some(status), None) => {
                assert!(status.success(), "the losing daemon must exit successfully");
                break second_pid;
            }
            (None, Some(status)) => {
                assert!(status.success(), "the losing daemon must exit successfully");
                break first_pid;
            }
            (Some(_), Some(_)) => panic!("both daemons exited"),
            (None, None) => {
                assert!(
                    Instant::now() < deadline,
                    "no daemon exited within 5 seconds"
                );
                sleep(Duration::from_millis(10)).await;
            }
        }
    };

    wait_for_socket(&socket).await;
    let client = connect_client(&socket).await;
    let (reported, _) = status_of(&client).await;
    assert_eq!(reported, pid);
}

#[tokio::test]
async fn leftover_lock_with_dead_pid_is_recovered() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("enya.sock");
    write_stale_lock(&socket);

    let daemon = Daemon::spawn_in(dir);
    wait_for_socket(&daemon.socket).await;
    let client = connect_client(&daemon.socket).await;
    let (pid, _) = status_of(&client).await;
    assert_eq!(pid, daemon.pid());
}

#[tokio::test]
async fn shutdown_removes_socket_and_keeps_lock() {
    let mut daemon = Daemon::spawn();
    wait_for_socket(&daemon.socket).await;
    let client = connect_client(&daemon.socket).await;
    shutdown(&client).await;
    wait_for_gone(&daemon.socket).await;
    assert!(lock_path_for(&daemon.socket).exists());

    let status = tokio::task::spawn_blocking(move || daemon.wait())
        .await
        .unwrap();
    assert!(status.success(), "the daemon must exit successfully");
}

#[tokio::test]
async fn capabilities_state_presets_round_trip() {
    let daemon = Daemon::spawn_nexg2();
    wait_for_socket(&daemon.socket).await;
    let client = connect_client(&daemon.socket).await;
    scan(&client, 100).await;
    connect_auto(&client).await;
    let (capabilities, hardware_verified) =
        match client.call(ApiRequest::Capabilities).await.unwrap() {
            ApiResponse::Capabilities {
                capabilities,
                hardware_verified,
                ..
            } => (capabilities, hardware_verified),
            other => panic!("unexpected capabilities response: {other:?}"),
        };
    assert!(hardware_verified);
    assert!(
        capabilities
            .iter()
            .any(|view| view.capability.id.0 == "preset.grid")
    );
    let (state, missing) = match client.call(ApiRequest::State).await.unwrap() {
        ApiResponse::State { state, missing } => (state, missing),
        other => panic!("unexpected state response: {other:?}"),
    };
    assert!(missing.is_empty());
    assert_eq!(state.active_state, Some(1));
    let names = match client.call(ApiRequest::Presets).await.unwrap() {
        ApiResponse::Presets { names } => names,
        other => panic!("unexpected presets response: {other:?}"),
    };
    assert_eq!(names.len(), 20);
}

#[tokio::test]
async fn daemon_routes_tone_request() {
    let daemon = Daemon::spawn_nexg2();
    wait_for_socket(&daemon.socket).await;
    let client = connect_client(&daemon.socket).await;
    scan(&client, 100).await;
    connect_auto(&client).await;
    match client.call(ApiRequest::Tone).await.unwrap() {
        ApiResponse::Tone { tone, .. } => assert!(tone.dist.is_some()),
        other => panic!("unexpected tone response: {other:?}"),
    }
}

#[tokio::test]
async fn daemon_routes_tone_screen_request() {
    let daemon = Daemon::spawn_nexg2();
    wait_for_socket(&daemon.socket).await;
    let client = connect_client(&daemon.socket).await;
    scan(&client, 100).await;
    connect_auto(&client).await;
    match client.call(ApiRequest::ToneScreen).await.unwrap() {
        ApiResponse::ToneScreen {
            tone, active_state, ..
        } => {
            assert!(tone.dist.is_some());
            assert_eq!(active_state, Some(1));
        }
        other => panic!("unexpected tone screen response: {other:?}"),
    }
}

#[tokio::test]
async fn set_capability_and_preset_actions_round_trip() {
    let daemon = Daemon::spawn_nexg2();
    wait_for_socket(&daemon.socket).await;
    let client = connect_client(&daemon.socket).await;
    scan(&client, 100).await;
    connect_auto(&client).await;
    match client
        .call(ApiRequest::SetCapability {
            id: CapabilityId("mixer.line_out".into()),
            value: CapabilityValue::Integer(51),
            allow_destructive: false,
        })
        .await
        .unwrap()
    {
        ApiResponse::Value {
            value: ApiValue::Capability(CapabilityValue::Integer(51)),
        } => {}
        other => panic!("unexpected set response: {other:?}"),
    }
    match client
        .call(ApiRequest::PresetSelect { bank: 1, preset: 3 })
        .await
        .unwrap()
    {
        ApiResponse::Value {
            value: ApiValue::ToneSet(set),
        } => assert_eq!(set.presets, [1, 3, 3, 4]),
        other => panic!("unexpected select response: {other:?}"),
    }
    match client
        .call(ApiRequest::PresetRename {
            bank: 0,
            preset: 0,
            name: "Clean Tone".into(),
            allow_destructive: true,
        })
        .await
        .unwrap()
    {
        ApiResponse::Value {
            value: ApiValue::ToneName(name),
        } => assert_eq!(name.name, "Clean Tone"),
        other => panic!("unexpected rename response: {other:?}"),
    }
}

#[tokio::test]
async fn library_requests_work_without_a_guitar() {
    let daemon = Daemon::spawn_nexg2();
    wait_for_socket(&daemon.socket).await;
    let client = connect_client(&daemon.socket).await;

    match client
        .call(ApiRequest::LibraryList {
            offset: 0,
            limit: 50,
        })
        .await
        .unwrap()
    {
        ApiResponse::LibraryList { presets, total } => {
            assert!(presets.is_empty());
            assert_eq!(total, 0);
        }
        other => panic!("unexpected list response: {other:?}"),
    }

    match client
        .call(ApiRequest::LibraryGet {
            id: "missing".into(),
        })
        .await
        .unwrap_err()
    {
        ClientError::Api(error) => {
            assert_eq!(error.code, ApiErrorCode::Library);
            assert!(matches!(
                error.details,
                Some(ApiErrorDetails::Reason { reason }) if reason == "library.not_found"
            ));
        }
        other => panic!("unexpected get error: {other:?}"),
    }
}

#[tokio::test]
async fn factory_presets_does_not_need_a_guitar() {
    let daemon = Daemon::spawn();
    wait_for_socket(&daemon.socket).await;
    let client = connect_client(&daemon.socket).await;

    match client.call(ApiRequest::FactoryPresets).await.unwrap() {
        ApiResponse::FactoryPresets {
            device,
            presets,
            writes_verified,
        } => {
            assert_eq!(presets.len(), 20);
            assert!(writes_verified);
            assert!(!device.model.is_empty());
            assert_eq!(
                (presets[0].bank, presets[0].preset, presets[0].name.as_str()),
                (0, 0, "Dread")
            );
            assert_eq!(
                (
                    presets[19].bank,
                    presets[19].preset,
                    presets[19].name.as_str()
                ),
                (3, 4, "Pad")
            );
        }
        other => panic!("unexpected factory presets response: {other:?}"),
    }

    match client
        .call(ApiRequest::FactoryRestore {
            bank: 0,
            preset: 0,
            allow_destructive: false,
        })
        .await
        .unwrap_err()
    {
        ClientError::Api(error) => assert_eq!(error.code, ApiErrorCode::ConfirmationRequired),
        other => panic!("unexpected factory restore error: {other:?}"),
    }
}

#[tokio::test]
async fn library_editor_requests_work_without_a_guitar() {
    let daemon = Daemon::spawn_nexg2();
    wait_for_socket(&daemon.socket).await;
    let client = connect_client(&daemon.socket).await;

    let created = match client
        .call(ApiRequest::LibraryCreate {
            name: "Editor Proof".into(),
            tone: None,
        })
        .await
        .unwrap()
    {
        ApiResponse::LibraryPreset { preset } => preset,
        other => panic!("unexpected create response: {other:?}"),
    };
    assert_eq!(created.name, "Editor Proof");
    assert_eq!(created.tone.dry.as_ref().unwrap().level, 100);

    match client
        .call(ApiRequest::LibraryCapabilities {
            preset_id: Some(created.id.clone()),
        })
        .await
        .unwrap()
    {
        ApiResponse::LibraryCapabilities {
            profile_source,
            neutral_tone,
            ..
        } => {
            assert_eq!(profile_source, ProfileSource::Default);
            assert_eq!(neutral_tone.dry.unwrap().level, 100);
        }
        other => panic!("unexpected capabilities response: {other:?}"),
    }

    let mut edited = created.tone;
    edited.dist.as_mut().unwrap().gain = 66;
    let updated = match client
        .call(ApiRequest::LibraryUpdate {
            id: created.id.clone(),
            tone: edited,
            expected_updated_at: Some(created.updated_at.clone()),
        })
        .await
        .unwrap()
    {
        ApiResponse::LibraryPreset { preset } => preset,
        other => panic!("unexpected update response: {other:?}"),
    };
    assert_eq!(updated.tone.dist.unwrap().gain, 66);

    let error = client
        .call(ApiRequest::LibraryUpdate {
            id: created.id,
            tone: created.tone,
            expected_updated_at: Some("2000-01-01T00:00:00Z".into()),
        })
        .await
        .unwrap_err();
    match error {
        ClientError::Api(error) => {
            assert_eq!(error.code, ApiErrorCode::Library);
            assert!(matches!(
                error.details,
                Some(ApiErrorDetails::Reason { reason })
                    if reason == "library.conflict"
            ));
        }
        other => panic!("unexpected update error: {other:?}"),
    }
}

#[tokio::test]
async fn pull_push_and_crud_round_trip_through_the_daemon() {
    let daemon = Daemon::spawn_nexg2();
    wait_for_socket(&daemon.socket).await;
    let client = connect_client(&daemon.socket).await;
    scan(&client, 100).await;
    connect_auto(&client).await;

    let pulled = match client
        .call(ApiRequest::PresetPull { bank: 1, preset: 0 })
        .await
        .unwrap()
    {
        ApiResponse::PresetPull { preset } => preset,
        other => panic!("unexpected pull response: {other:?}"),
    };
    assert_eq!(pulled.source.as_ref().unwrap().bank, 1);

    match client
        .call(ApiRequest::PresetPush {
            id: pulled.id.clone(),
            bank: 1,
            preset: 2,
            allow_destructive: true,
        })
        .await
        .unwrap()
    {
        ApiResponse::PresetPush { result } => {
            assert_eq!(result.bank, 1);
            assert_eq!(result.preset, 2);
            assert_eq!(result.name, pulled.name);
        }
        other => panic!("unexpected push response: {other:?}"),
    }

    match client
        .call(ApiRequest::LibraryList {
            offset: 0,
            limit: 50,
        })
        .await
        .unwrap()
    {
        ApiResponse::LibraryList { presets, total } => {
            assert_eq!(total, 1);
            assert_eq!(presets[0].id, pulled.id);
        }
        other => panic!("unexpected list response: {other:?}"),
    }

    match client
        .call(ApiRequest::LibraryRename {
            id: pulled.id.clone(),
            name: "Lead".into(),
        })
        .await
        .unwrap()
    {
        ApiResponse::LibraryRename { preset } => assert_eq!(preset.name, "Lead"),
        other => panic!("unexpected rename response: {other:?}"),
    }

    let copied = match client
        .call(ApiRequest::LibraryCopy {
            id: pulled.id.clone(),
        })
        .await
        .unwrap()
    {
        ApiResponse::LibraryCopy { preset } => preset,
        other => panic!("unexpected copy response: {other:?}"),
    };
    assert_ne!(copied.id, pulled.id);

    match client
        .call(ApiRequest::LibraryDelete {
            id: copied.id,
            allow_destructive: true,
        })
        .await
        .unwrap()
    {
        ApiResponse::Ok => {}
        other => panic!("unexpected delete response: {other:?}"),
    }

    match client
        .call(ApiRequest::LibraryGet { id: pulled.id })
        .await
        .unwrap()
    {
        ApiResponse::LibraryPreset { preset } => assert_eq!(preset.name, "Lead"),
        other => panic!("unexpected get response: {other:?}"),
    }
}

#[tokio::test]
async fn import_and_export_round_trip_through_the_daemon() {
    let daemon = Daemon::spawn_nexg2();
    wait_for_socket(&daemon.socket).await;
    let client = connect_client(&daemon.socket).await;
    scan(&client, 100).await;
    connect_auto(&client).await;

    let pulled = match client
        .call(ApiRequest::PresetPull { bank: 1, preset: 0 })
        .await
        .unwrap()
    {
        ApiResponse::PresetPull { preset } => preset,
        other => panic!("unexpected pull response: {other:?}"),
    };

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.json");
    let path = path.to_str().unwrap().to_string();

    match client
        .call(ApiRequest::LibraryExport {
            path: path.clone(),
            ids: None,
            overwrite: true,
        })
        .await
        .unwrap()
    {
        ApiResponse::LibraryExport { exported } => assert_eq!(exported, 1),
        other => panic!("unexpected export response: {other:?}"),
    }

    match client
        .call(ApiRequest::LibraryExport {
            path: path.clone(),
            ids: None,
            overwrite: false,
        })
        .await
        .unwrap_err()
    {
        ClientError::Api(error) => assert!(matches!(
            error.details,
            Some(ApiErrorDetails::Reason { reason }) if reason == "library.file_exists"
        )),
        other => panic!("unexpected export error: {other:?}"),
    }

    client
        .call(ApiRequest::LibraryDelete {
            id: pulled.id,
            allow_destructive: true,
        })
        .await
        .unwrap();

    match client
        .call(ApiRequest::LibraryImport { path })
        .await
        .unwrap()
    {
        ApiResponse::LibraryImport { result } => {
            assert_eq!(result.imported, 1);
            assert_eq!(result.renamed, 0);
        }
        other => panic!("unexpected import response: {other:?}"),
    }

    match client
        .call(ApiRequest::LibraryList {
            offset: 0,
            limit: 50,
        })
        .await
        .unwrap()
    {
        ApiResponse::LibraryList { presets, total } => {
            assert_eq!(total, 1);
            assert_eq!(presets[0].name, pulled.name);
        }
        other => panic!("unexpected list response: {other:?}"),
    }
}

#[tokio::test]
async fn broken_library_keeps_the_guitar_working() {
    let daemon =
        Daemon::spawn_with_db_path(&format!("/proc/enya-daemon-{}.sqlite3", std::process::id()));
    wait_for_socket(&daemon.socket).await;
    let client = connect_client(&daemon.socket).await;

    let (_, connected) = status_of(&client).await;
    assert!(!connected);
    scan(&client, 100).await;
    connect_auto(&client).await;

    match client.call(ApiRequest::Tone).await.unwrap() {
        ApiResponse::Tone { tone, .. } => assert!(tone.comp.is_some()),
        other => panic!("unexpected tone response: {other:?}"),
    }

    match client
        .call(ApiRequest::LibraryList {
            offset: 0,
            limit: 50,
        })
        .await
        .unwrap_err()
    {
        ClientError::Api(error) => {
            assert_eq!(error.code, ApiErrorCode::Library);
            assert!(matches!(
                error.details,
                Some(ApiErrorDetails::Reason { reason }) if reason == "library.unavailable"
            ));
        }
        other => panic!("unexpected library error: {other:?}"),
    }
}

#[tokio::test]
async fn daemon_rejects_a_symlink_import() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real.json");
    std::fs::write(&real, "{}").unwrap();
    let link = dir.path().join("link.json");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let db = dir.path().join("library.sqlite3");
    let daemon = Daemon::spawn_with_db_path(db.to_str().unwrap());
    wait_for_socket(&daemon.socket).await;
    let client = connect_client(&daemon.socket).await;
    match client
        .call(ApiRequest::LibraryImport {
            path: link.to_str().unwrap().to_string(),
        })
        .await
        .unwrap_err()
    {
        ClientError::Api(error) => {
            assert_eq!(error.code, ApiErrorCode::Library);
            assert!(matches!(
                error.details,
                Some(ApiErrorDetails::Reason { reason }) if reason == "library.invalid_path"
            ));
        }
        other => panic!("unexpected import error: {other:?}"),
    }
}

#[tokio::test]
async fn auto_spawn_from_client_helper() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("enya.sock");
    let wrapper = dir.path().join("enya-daemon-mock");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nexec '{}' --mock \"$@\"\n",
            env!("CARGO_BIN_EXE_enya-daemon")
        ),
    )
    .unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();

    let client = connect_or_spawn_with_daemon(&socket, Some(&wrapper))
        .await
        .expect("spawn the daemon through the wrapper");
    let (pid, connected) = status_of(&client).await;
    assert!(pid > 0);
    assert!(!connected);

    shutdown(&client).await;
    wait_for_gone(&socket).await;
}
