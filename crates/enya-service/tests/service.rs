use enya_ble_api::{BleError, DeviceId, ScanEvent};
use enya_client::{ApiValue, DeviceSelector, DeviceSummary, StateIssueReason};
use enya_core::{CommandId, SafetyLevel, WirelessPairState};
use enya_mock::{
    CannedTransport, NEXG_SE_BLE_NAME, NEXG_SE_DEVICE_ID, NEXG2_BLE_NAME, NEXG2_DEVICE_ID,
};
use enya_protocol::command_map::nexg2::Nexg2CommandMap;
use enya_service::{Service, ServiceConfig, ServiceError, ServiceStatus};
use std::sync::Arc;
use std::time::Duration;
use tokio::time::{sleep, timeout};

const TEST_COMMANDS: &str = include_str!("../src/mock_commands.toml");
const PARTIAL_COMMANDS: &str = include_str!("fixtures/stage2-commands-partial.toml");
const VERIFIED_PROFILES: &str = include_str!("fixtures/stage2-models-verified.toml");

async fn test_service(
    devices: Vec<(String, Option<String>)>,
) -> (Arc<Service>, Arc<CannedTransport>) {
    test_service_with_profiles(devices, ServiceConfig::embedded().profiles_toml).await
}

async fn test_service_with_profiles(
    devices: Vec<(String, Option<String>)>,
    profiles_toml: &'static str,
) -> (Arc<Service>, Arc<CannedTransport>) {
    let transport = Arc::new(CannedTransport::with_devices(devices));
    let config = ServiceConfig {
        command_map_toml: TEST_COMMANDS,
        profiles_toml,
        default_scan_timeout: Duration::from_millis(100),
        ..ServiceConfig::embedded()
    };
    let service = Arc::new(Service::new(transport.clone(), config).unwrap());
    (service, transport)
}

async fn test_service_with_command_map(
    command_map_toml: &'static str,
    executor_timeout: Duration,
) -> (Arc<Service>, Arc<CannedTransport>) {
    let transport = Arc::new(CannedTransport::nexg2());
    let config = ServiceConfig {
        command_map_toml,
        default_scan_timeout: Duration::from_millis(100),
        executor_timeout,
        ..ServiceConfig::embedded()
    };
    let service = Arc::new(Service::new(transport.clone(), config).unwrap());
    (service, transport)
}

async fn nexg2_service() -> (Arc<Service>, Arc<CannedTransport>) {
    test_service_with_profiles(
        vec![(
            NEXG2_DEVICE_ID.to_string(),
            Some(NEXG2_BLE_NAME.to_string()),
        )],
        VERIFIED_PROFILES,
    )
    .await
}

async fn test_service_with_timeout(
    executor_timeout: Duration,
) -> (Arc<Service>, Arc<CannedTransport>) {
    test_service_with_command_map(TEST_COMMANDS, executor_timeout).await
}

async fn nexg_se_service() -> (Arc<Service>, Arc<CannedTransport>) {
    test_service(vec![(
        NEXG_SE_DEVICE_ID.to_string(),
        Some(NEXG_SE_BLE_NAME.to_string()),
    )])
    .await
}

fn find<'a>(devices: &'a [DeviceSummary], id: &str) -> &'a DeviceSummary {
    devices
        .iter()
        .find(|device| device.id == id)
        .expect("device present in scan result")
}

#[tokio::test]
async fn scan_returns_deduplicated_devices() {
    let (service, _transport) = test_service(vec![
        (
            NEXG_SE_DEVICE_ID.to_string(),
            Some(NEXG_SE_BLE_NAME.to_string()),
        ),
        (
            NEXG_SE_DEVICE_ID.to_string(),
            Some(NEXG_SE_BLE_NAME.to_string()),
        ),
    ])
    .await;
    let devices = service.scan(Duration::from_millis(100)).await.unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].id, NEXG_SE_DEVICE_ID);
}

#[tokio::test]
async fn scan_merges_rssi_update_without_losing_name() {
    let (service, transport) = nexg_se_service().await;
    let scanner = tokio::spawn({
        let service = service.clone();
        async move { service.scan(Duration::from_millis(1000)).await }
    });
    let started = tokio::time::Instant::now();
    while transport.event_subscriber_count() == 0 {
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "scan never subscribed to transport events"
        );
        sleep(Duration::from_millis(5)).await;
    }
    transport.push_scan(ScanEvent::Updated {
        id: DeviceId(NEXG_SE_DEVICE_ID.into()),
        name: None,
        rssi: Some(-70),
    });
    let devices = scanner.await.unwrap().unwrap();
    let device = find(&devices, NEXG_SE_DEVICE_ID);
    assert_eq!(device.name.as_deref(), Some(NEXG_SE_BLE_NAME));
    assert_eq!(device.rssi, Some(-70));
}

#[tokio::test]
async fn scan_survives_lagged_events() {
    let (service, transport) = nexg_se_service().await;
    let scanner = tokio::spawn({
        let service = service.clone();
        async move { service.scan(Duration::from_millis(1000)).await }
    });
    let started = tokio::time::Instant::now();
    while transport.event_subscriber_count() == 0 {
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "scan never subscribed to transport events"
        );
        sleep(Duration::from_millis(5)).await;
    }
    for _ in 0..200 {
        transport.push_scan(ScanEvent::Updated {
            id: DeviceId(NEXG_SE_DEVICE_ID.into()),
            name: Some(NEXG_SE_BLE_NAME.into()),
            rssi: Some(-60),
        });
    }
    let devices = scanner.await.unwrap().unwrap();
    assert!(devices.iter().any(|device| device.id == NEXG_SE_DEVICE_ID));
}

#[tokio::test]
async fn connect_by_id_fills_device_info() {
    let (service, _transport) = nexg_se_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service
        .connect(DeviceSelector::Id {
            id: NEXG_SE_DEVICE_ID.into(),
        })
        .await
        .unwrap();
    let info = service.info().await.unwrap();
    assert_eq!(info.version.device_name, "NEXG SE");
    assert_eq!(info.version.app_version, "4.3.1");
    assert_eq!(info.active_state, Some(1));
    assert_eq!(info.identity.device_id, "0102030405060708");
    assert_eq!(info.global.battery, 75);
}

#[tokio::test]
async fn connect_by_ble_name() {
    let (service, _transport) = nexg_se_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    let summary = service
        .connect(DeviceSelector::BleName {
            name: NEXG_SE_BLE_NAME.into(),
        })
        .await
        .unwrap();
    assert_eq!(summary.id, NEXG_SE_DEVICE_ID);
    assert!(service.status().connected);
}

#[tokio::test]
async fn connect_auto_accepts_nexg2_profile() {
    let (service, _transport) =
        test_service(vec![("mock-nexg2".into(), Some("NEXG2 System".into()))]).await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    let summary = service.connect(DeviceSelector::Auto).await.unwrap();
    assert_eq!(summary.id, "mock-nexg2");
    assert_eq!(summary.name.as_deref(), Some("NEXG2 System"));
    assert_eq!(service.info().await.unwrap().version.device_name, "NEXG SE");
}

#[tokio::test]
async fn connect_auto_accepts_nexg2n_profile() {
    let (service, _transport) =
        test_service(vec![("mock-nexg2n".into(), Some("NEXG2N System".into()))]).await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    let summary = service.connect(DeviceSelector::Auto).await.unwrap();
    assert_eq!(summary.id, "mock-nexg2n");
    assert_eq!(summary.name.as_deref(), Some("NEXG2N System"));
}

#[tokio::test]
async fn connect_rejects_unsupported_profile() {
    let (service, _transport) = test_service(vec![("x3".into(), Some("SP1S-G_BLE".into()))]).await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    let error = service
        .connect(DeviceSelector::BleName {
            name: "SP1S-G_BLE".into(),
        })
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::DeviceNotFound));
}

#[tokio::test]
async fn connect_failure_leaves_status_disconnected() {
    let (service, transport) = nexg_se_service().await;
    transport.fail_connect();
    let error = service.connect(DeviceSelector::Auto).await.unwrap_err();
    assert!(matches!(error, ServiceError::Ble(BleError::Transport(_))));
    assert!(!service.status().connected);
    assert_eq!(service.status().device, None);
    assert!(matches!(
        service.info().await.unwrap_err(),
        ServiceError::NotConnected
    ));
}

#[tokio::test]
async fn auto_selector_fails_with_zero_matches() {
    let (service, _transport) = test_service(Vec::new()).await;
    let error = service.connect(DeviceSelector::Auto).await.unwrap_err();
    assert!(matches!(error, ServiceError::DeviceNotFound));
}

#[tokio::test]
async fn auto_selector_fails_with_multiple_matches() {
    let (service, _transport) = test_service(vec![
        ("a".into(), Some(NEXG_SE_BLE_NAME.into())),
        ("b".into(), Some(NEXG_SE_BLE_NAME.into())),
    ])
    .await;
    let error = service.connect(DeviceSelector::Auto).await.unwrap_err();
    assert!(matches!(error, ServiceError::InvalidArgument(_)));
}

#[tokio::test]
async fn connect_to_different_device_is_invalid_argument() {
    let (service, _transport) = test_service(vec![
        ("a".into(), Some(NEXG_SE_BLE_NAME.into())),
        ("b".into(), Some(NEXG_SE_BLE_NAME.into())),
    ])
    .await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service
        .connect(DeviceSelector::Id { id: "a".into() })
        .await
        .unwrap();
    let error = service
        .connect(DeviceSelector::Id { id: "b".into() })
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::InvalidArgument(_)));
}

#[tokio::test]
async fn connect_twice_to_same_device_is_idempotent() {
    let (service, transport) = nexg_se_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let writes = transport.writes().len();
    let summary = service.connect(DeviceSelector::Auto).await.unwrap();
    assert_eq!(summary.id, NEXG_SE_DEVICE_ID);
    assert_eq!(transport.writes().len(), writes);
}

#[tokio::test]
async fn get_returns_every_supported_value() {
    let (service, _transport) = nexg_se_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    assert!(matches!(
        service.get("device.version", None, None).await.unwrap(),
        ApiValue::VersionInfo(version) if version.device_name == "NEXG SE"
    ));
    assert_eq!(
        service
            .get("device.active_state", None, None)
            .await
            .unwrap(),
        ApiValue::ActiveState(1)
    );
    assert!(matches!(
        service.get("device.identity", None, None).await.unwrap(),
        ApiValue::DeviceIdentity(identity) if identity.device_id == "0102030405060708"
    ));
    assert!(matches!(
        service.get("settings.global", None, None).await.unwrap(),
        ApiValue::GlobalSettings(settings) if settings.battery == 75 && settings.master_volume == 80
    ));
    assert!(matches!(
        service.get("mixer.console", None, None).await.unwrap(),
        ApiValue::SoundConsole(console) if console.switch == 1 && console.kind == 2 && console.gt_in == 3
    ));
    assert!(matches!(
        service.get("preset.tone_set", None, None).await.unwrap(),
        ApiValue::ToneSet(set) if set.bank == 2 && set.presets == [1, 2, 3, 4]
    ));
    assert!(matches!(
        service
            .get("preset.tone_name", Some(2), Some(3))
            .await
            .unwrap(),
        ApiValue::ToneName(name) if name.bank == 2 && name.preset == 3 && name.name == "Tone 2-3"
    ));
}

#[tokio::test]
async fn get_tone_name_requires_bank_and_preset() {
    let (service, _transport) = nexg_se_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let error = service
        .get("preset.tone_name", None, None)
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::MissingArgument("--bank")));
}

#[tokio::test]
async fn get_unknown_path_is_unknown_path() {
    let (service, _transport) = nexg_se_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let error = service.get("nope", None, None).await.unwrap_err();
    assert!(matches!(error, ServiceError::UnknownPath(path) if path == "nope"));
}

#[tokio::test]
async fn info_without_session_is_not_connected() {
    let (service, _transport) = nexg_se_service().await;
    assert!(matches!(
        service.info().await.unwrap_err(),
        ServiceError::NotConnected
    ));
}

#[tokio::test]
async fn disconnect_clears_session() {
    let (service, _transport) = nexg_se_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    service.disconnect().await.unwrap();
    assert!(matches!(
        service.info().await.unwrap_err(),
        ServiceError::NotConnected
    ));
    assert!(!service.status().connected);
}

#[tokio::test]
async fn disconnect_clears_status_when_transport_fails() {
    let (service, transport) = nexg_se_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    transport.fail_disconnect();
    let error = service.disconnect().await.unwrap_err();
    assert!(matches!(error, ServiceError::Ble(BleError::Transport(_))));
    assert!(!service.status().connected);
    assert!(matches!(
        service.info().await.unwrap_err(),
        ServiceError::NotConnected
    ));
}

#[tokio::test]
async fn shutdown_clears_session_and_status() {
    let (service, _transport) = nexg_se_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    service.shutdown().await;
    assert!(matches!(
        service.info().await.unwrap_err(),
        ServiceError::NotConnected
    ));
    assert!(!service.status().connected);
}

#[tokio::test]
async fn concurrent_gets_do_not_interleave() {
    let (service, transport) = nexg_se_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    transport.set_response_delay(Duration::from_millis(100));
    let (console, settings) = tokio::join!(
        service.get("mixer.console", None, None),
        service.get("settings.global", None, None),
    );
    assert!(matches!(
        console.unwrap(),
        ApiValue::SoundConsole(value) if value.switch == 1 && value.kind == 2 && value.gt_in == 3
    ));
    assert!(matches!(
        settings.unwrap(),
        ApiValue::GlobalSettings(value) if value.battery == 75 && value.master_volume == 80
    ));
    assert_eq!(transport.max_in_flight(), 1);
}

#[tokio::test]
async fn scan_timeout_above_limit_is_invalid_argument() {
    let (service, _transport) = nexg_se_service().await;
    let error = service.scan(Duration::from_secs(31)).await.unwrap_err();
    assert!(matches!(error, ServiceError::InvalidArgument(_)));
}

#[tokio::test]
async fn scan_zero_timeout_is_invalid_argument() {
    let (service, _transport) = nexg_se_service().await;
    let error = service.scan(Duration::ZERO).await.unwrap_err();
    assert!(matches!(error, ServiceError::InvalidArgument(_)));
}

#[tokio::test]
async fn status_is_readable_during_scan() {
    let (service, _transport) = nexg_se_service().await;
    let scanner = tokio::spawn({
        let service = service.clone();
        async move { service.scan(Duration::from_millis(1000)).await }
    });
    sleep(Duration::from_millis(100)).await;
    let status = timeout(Duration::from_millis(200), async { service.status() })
        .await
        .expect("status must not wait for the scan");
    assert_eq!(
        status,
        ServiceStatus {
            connected: false,
            device: None
        }
    );
    scanner.await.unwrap().unwrap();
}

#[test]
fn mock_command_maps_parse() {
    assert!(Nexg2CommandMap::from_toml(TEST_COMMANDS).is_ok());
    assert!(Nexg2CommandMap::from_toml(PARTIAL_COMMANDS).is_ok());
    assert!(
        Nexg2CommandMap::from_toml(include_str!("fixtures/stage2-commands-single-mode.toml"))
            .is_ok()
    );
    assert!(
        Nexg2CommandMap::from_toml(include_str!("fixtures/stage2-commands-per-bank.toml")).is_ok()
    );
}

#[tokio::test]
async fn state_returns_the_full_snapshot() {
    let (service, _transport) = nexg2_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let snapshot = service.state().await.unwrap();
    assert!(snapshot.missing.is_empty());
    assert_eq!(snapshot.state.active_state, Some(1));
    assert_eq!(snapshot.state.reset_status, Some(1));
    assert_eq!(
        snapshot.state.wireless,
        Some(WirelessPairState {
            fs_status: 2,
            mic_status: 0
        })
    );
    assert_eq!(
        snapshot
            .state
            .mixer
            .as_ref()
            .unwrap()
            .channels
            .as_ref()
            .unwrap()
            .line_out,
        50
    );
}

#[tokio::test]
async fn state_returns_partial_data_on_a_command_timeout() {
    let (service, transport) = test_service_with_timeout(Duration::from_millis(50)).await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    // drop the last read so the timeout quarantine cannot delay a later step
    transport.drop_response_once(0x1024);
    let snapshot = service.state().await.unwrap();
    assert_eq!(snapshot.state.wireless, None);
    assert_eq!(snapshot.state.reset_status, Some(1));
    assert!(snapshot.missing.iter().any(|issue| {
        issue.reason == StateIssueReason::Timeout
            && issue.paths.iter().any(|p| p.0 == "wireless.fs_status")
    }));
    assert!(snapshot.missing.iter().any(|issue| {
        issue.reason == StateIssueReason::Timeout
            && issue.paths.iter().any(|p| p.0 == "wireless.mic_status")
    }));
    assert_eq!(snapshot.state.active_state, Some(1));
}

#[tokio::test]
async fn state_reads_eight_commands_and_no_names() {
    let (service, transport) = nexg2_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let before = transport.writes().len();
    service.state().await.unwrap();
    assert_eq!(transport.writes().len() - before, 8);
}

#[tokio::test]
async fn presets_returns_twenty_names_and_fails_on_a_partial_read() {
    let (service, transport) = test_service_with_timeout(Duration::from_millis(50)).await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    assert_eq!(service.presets().await.unwrap().len(), 20);
    transport.drop_response_once(0x1032);
    assert!(service.presets().await.is_err());
}

#[tokio::test]
async fn scan_marks_supported_devices() {
    let (service, _transport) = test_service(vec![
        (NEXG_SE_DEVICE_ID.into(), Some(NEXG_SE_BLE_NAME.into())),
        ("x3".into(), Some("SP1S-G_BLE".into())),
    ])
    .await;
    let devices = service.scan(Duration::from_millis(100)).await.unwrap();
    assert!(
        devices
            .iter()
            .find(|d| d.id == NEXG_SE_DEVICE_ID)
            .unwrap()
            .supported
    );
    assert!(!devices.iter().find(|d| d.id == "x3").unwrap().supported);
}

#[tokio::test]
async fn capabilities_expose_the_stage2_manifest() {
    let (service, _transport) = nexg2_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let info = service.capabilities().await.unwrap();
    assert!(info.hardware_verified);
    let line_out = info
        .capabilities
        .iter()
        .find(|v| v.capability.id.0 == "mixer.line_out")
        .unwrap();
    let set = line_out.actions.set.as_ref().unwrap();
    assert_eq!(set.command, Some(CommandId::SetSoundConsole));
    for path in [
        "mixer.switch",
        "mixer.type",
        "mixer.gt_in",
        "mixer.channels.line_out",
        "mixer.channels.line_in",
        "mixer.channels.otg",
        "mixer.channels.mic",
        "mixer.channels.hp",
        "mixer.channels.bt",
        "mixer.channels.gt",
    ] {
        assert!(
            set.required_state_paths.iter().any(|p| p.0 == path),
            "missing {path}"
        );
    }
}

#[tokio::test]
async fn unverified_profile_keeps_read_metadata() {
    let (service, _transport) =
        test_service(vec![("mock-nexg2n".into(), Some("NEXG2N System".into()))]).await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let info = service.capabilities().await.unwrap();
    assert!(!info.hardware_verified);
    let battery = info
        .capabilities
        .iter()
        .find(|v| v.capability.id.0 == "device.battery")
        .unwrap();
    assert!(battery.actions.set.is_none());
    assert!(
        battery
            .required_state_paths
            .iter()
            .any(|p| p.0 == "global.battery")
    );
    let line_out = info
        .capabilities
        .iter()
        .find(|v| v.capability.id.0 == "mixer.line_out")
        .unwrap();
    assert!(line_out.actions.set.as_ref().unwrap().effect_verified);
}

#[tokio::test]
async fn preset_actions_expose_select_and_rename() {
    let (service, _transport) = nexg2_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let info = service.capabilities().await.unwrap();
    let grid = info
        .capabilities
        .iter()
        .find(|v| v.capability.id.0 == "preset.grid")
        .unwrap();
    assert_eq!(
        grid.actions.select.as_ref().unwrap().command,
        Some(CommandId::SetToneSet)
    );
    assert_eq!(
        grid.actions.rename.as_ref().unwrap().safety,
        SafetyLevel::Destructive
    );
}
