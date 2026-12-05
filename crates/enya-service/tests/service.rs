use enya_ble_api::transport::TransportTimeouts;
use enya_ble_api::{BleError, CharacteristicProperties, DeviceId, ScanEvent};
use enya_client::{
    ApiErrorCode, ApiErrorDetails, ApiValue, CapabilityValue, DeviceSelector, DeviceSummary,
    LibrarySource, ProfileSource, StateIssueReason,
};
use enya_core::{
    CapabilityId, CapabilityKind, CommandId, ProfileId, ProfileStore, SafetyLevel, ToneState,
    WirelessPairState,
};
use enya_mock::{
    CannedTransport, NEXG_SE_BLE_NAME, NEXG_SE_DEVICE_ID, NEXG2_BLE_NAME, NEXG2_DEVICE_ID,
};
use enya_protocol::codec::nexg2::Nexg2Codec;
use enya_protocol::command_map::nexg2::Nexg2CommandMap;
use enya_protocol::frame::{FrameCodec, RawFrame};
use enya_protocol::link::LinkError;
use enya_protocol::plan::PlanError;
use enya_service::{
    FactoryCatalog, Service, ServiceConfig, ServiceError, ServiceStatus, is_stage3_id, is_tools_id,
};
use std::sync::Arc;
use std::time::Duration;
use tokio::time::{sleep, timeout};

const TEST_COMMANDS: &str = include_str!("../../../docs/protocols/nexg2/commands.toml");
const TEST_OVERRIDES: &str = include_str!("fixtures/test-overrides.toml");
const PARTIAL_COMMANDS: &str = include_str!("fixtures/stage2-commands-partial.toml");
const VERIFIED_PROFILES: &str = include_str!("fixtures/stage2-models-verified.toml");
const FACTORY_PROFILES: &str = include_str!("fixtures/factory-models-verified.toml");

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
        db_path: Some(":memory:".into()),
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
        profiles_toml: VERIFIED_PROFILES,
        default_scan_timeout: Duration::from_millis(100),
        executor_timeout,
        db_path: Some(":memory:".into()),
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

fn transport_config(connect: Duration) -> ServiceConfig {
    ServiceConfig {
        default_scan_timeout: Duration::from_millis(100),
        transport_timeouts: TransportTimeouts {
            connect,
            discover: connect,
            subscribe: connect,
        },
        db_path: Some(":memory:".into()),
        ..ServiceConfig::embedded()
    }
}

async fn service_with_memory_library() -> (Arc<Service>, Arc<CannedTransport>) {
    let transport = Arc::new(CannedTransport::nexg2());
    let config = ServiceConfig {
        command_map_toml: TEST_COMMANDS,
        profiles_toml: ServiceConfig::embedded().profiles_toml,
        default_scan_timeout: Duration::from_millis(100),
        db_path: Some(":memory:".into()),
        executor_timeout: Duration::from_millis(100),
        ..ServiceConfig::mock()
    };
    let service = Arc::new(Service::new(transport.clone(), config).unwrap());
    (service, transport)
}

async fn nexg_se_service_with_memory_library() -> (Arc<Service>, Arc<CannedTransport>) {
    let transport = Arc::new(CannedTransport::nexg_se());
    let config = ServiceConfig {
        command_map_toml: TEST_COMMANDS,
        profiles_toml: VERIFIED_PROFILES,
        default_scan_timeout: Duration::from_millis(100),
        db_path: Some(":memory:".into()),
        ..ServiceConfig::mock()
    };
    let service = Arc::new(Service::new(transport.clone(), config).unwrap());
    (service, transport)
}

fn factory_nexg_se_service(transport: CannedTransport) -> Service {
    let config = ServiceConfig {
        command_map_toml: TEST_COMMANDS,
        profiles_toml: FACTORY_PROFILES,
        db_path: Some(":memory:".into()),
        ..ServiceConfig::mock()
    };
    Service::new(Arc::new(transport), config).unwrap()
}

fn factory_nexg_se_service_with_map(
    transport: CannedTransport,
    command_map: Nexg2CommandMap,
) -> Service {
    let config = ServiceConfig {
        command_map_toml: TEST_COMMANDS,
        profiles_toml: FACTORY_PROFILES,
        db_path: Some(":memory:".into()),
        ..ServiceConfig::mock()
    };
    Service::with_factory_catalog_for_test(
        Arc::new(transport),
        config,
        command_map,
        FactoryCatalog::embedded().map_err(|error| error.to_string()),
    )
    .unwrap()
}

fn complete_tone() -> ToneState {
    ToneState {
        guitar_eq: Some(Default::default()),
        voice_eq: Some(Default::default()),
        bt_eq: Some(Default::default()),
        voice_reverb: Some(Default::default()),
        comp: Some(Default::default()),
        dist: Some(Default::default()),
        octave: Some(Default::default()),
        fx: Some(Default::default()),
        dry: Some(Default::default()),
        delay: Some(Default::default()),
        reverb: Some(Default::default()),
    }
}

async fn nexg_se_service() -> (Arc<Service>, Arc<CannedTransport>) {
    test_service(vec![(
        NEXG_SE_DEVICE_ID.to_string(),
        Some(NEXG_SE_BLE_NAME.to_string()),
    )])
    .await
}

fn cap(id: &str) -> CapabilityId {
    CapabilityId(id.into())
}

async fn stage3_service() -> (Arc<Service>, Arc<CannedTransport>) {
    stage3_service_with_map(TEST_COMMANDS).await
}

#[allow(dead_code)]
async fn stage3_service_with_name(device_name: &str) -> (Arc<Service>, Arc<CannedTransport>) {
    let transport = Arc::new(CannedTransport::with_identity(device_name));
    let config = ServiceConfig {
        command_map_toml: TEST_COMMANDS,
        profiles_toml: ServiceConfig::embedded().profiles_toml,
        db_path: Some(":memory:".into()),
        ..ServiceConfig::embedded()
    };
    let service = Arc::new(Service::new(transport.clone(), config).unwrap());
    service.connect(DeviceSelector::Auto).await.unwrap();
    (service, transport)
}

async fn stage3_service_without_dist() -> (Arc<Service>, Arc<CannedTransport>) {
    let command_map = Nexg2CommandMap::from_toml(TEST_COMMANDS)
        .unwrap()
        .without_commands(&[CommandId::GetDist]);
    stage3_service_with_command_map(command_map, ServiceConfig::embedded().executor_timeout).await
}

async fn connected_service_with_dist() -> (Arc<Service>, Arc<CannedTransport>) {
    let (service, transport) = stage3_service().await;
    service.tone().await.unwrap();
    (service, transport)
}

async fn stage3_service_with_overrides() -> (Arc<Service>, Arc<CannedTransport>) {
    stage3_service_with_command_map(
        test_command_map_with_overrides(),
        ServiceConfig::embedded().executor_timeout,
    )
    .await
}

async fn stage3_service_with_overrides_and_timeout(
    executor_timeout: Duration,
) -> (Arc<Service>, Arc<CannedTransport>) {
    stage3_service_with_command_map(test_command_map_with_overrides(), executor_timeout).await
}

fn test_command_map_with_overrides() -> Nexg2CommandMap {
    Nexg2CommandMap::from_toml_with_overrides(TEST_COMMANDS, TEST_OVERRIDES).unwrap()
}

async fn stage3_service_with_map(
    command_map_toml: &'static str,
) -> (Arc<Service>, Arc<CannedTransport>) {
    let command_map = Nexg2CommandMap::from_toml(command_map_toml).unwrap();
    stage3_service_with_command_map(command_map, ServiceConfig::embedded().executor_timeout).await
}

async fn stage3_service_with_command_map(
    command_map: Nexg2CommandMap,
    executor_timeout: Duration,
) -> (Arc<Service>, Arc<CannedTransport>) {
    let transport = Arc::new(CannedTransport::nexg_se_identity());
    let config = ServiceConfig {
        profiles_toml: ServiceConfig::embedded().profiles_toml,
        executor_timeout,
        db_path: Some(":memory:".into()),
        ..ServiceConfig::embedded()
    };
    let service =
        Arc::new(Service::new_with_command_map(transport.clone(), config, command_map).unwrap());
    service.connect(DeviceSelector::Auto).await.unwrap();
    (service, transport)
}

async fn stage3_service_with_timeout(
    executor_timeout: Duration,
) -> (Arc<Service>, Arc<CannedTransport>) {
    let transport = Arc::new(CannedTransport::nexg_se_identity());
    let config = ServiceConfig {
        command_map_toml: TEST_COMMANDS,
        profiles_toml: ServiceConfig::embedded().profiles_toml,
        executor_timeout,
        db_path: Some(":memory:".into()),
        ..ServiceConfig::embedded()
    };
    let service = Arc::new(Service::new(transport.clone(), config).unwrap());
    service.connect(DeviceSelector::Auto).await.unwrap();
    (service, transport)
}

async fn stage3_service_with_snapshot_timeout(
    snapshot_timeout: Duration,
) -> (Arc<Service>, Arc<CannedTransport>) {
    let transport = Arc::new(CannedTransport::nexg_se_identity());
    let config = ServiceConfig {
        command_map_toml: TEST_COMMANDS,
        profiles_toml: ServiceConfig::embedded().profiles_toml,
        snapshot_timeout,
        db_path: Some(":memory:".into()),
        ..ServiceConfig::embedded()
    };
    let service = Arc::new(Service::new(transport.clone(), config).unwrap());
    service.connect(DeviceSelector::Auto).await.unwrap();
    (service, transport)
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

#[tokio::test(start_paused = true)]
async fn scan_while_connected_is_unavailable() {
    let (service, _transport) = nexg_se_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let error = service.scan(Duration::from_millis(100)).await.unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "connected"));
}

#[tokio::test(start_paused = true)]
async fn scan_while_connecting_is_unavailable() {
    let (service, transport) = nexg_se_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    transport.delay_connect(Duration::from_secs(30));
    let connect = tokio::spawn({
        let service = service.clone();
        async move { service.connect(DeviceSelector::Auto).await }
    });
    tokio::task::yield_now().await;
    let error = service.scan(Duration::from_millis(100)).await.unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "connecting"));
    tokio::time::advance(Duration::from_secs(31)).await;
    connect.await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn scan_waiting_on_the_guard_sees_connecting() {
    let (service, transport) = nexg_se_service().await;
    transport.delay_connect(Duration::from_secs(60));
    let first = tokio::spawn({
        let service = service.clone();
        async move { service.scan(Duration::from_secs(30)).await }
    });
    tokio::task::yield_now().await;
    let connect = tokio::spawn({
        let service = service.clone();
        async move { service.connect(DeviceSelector::Auto).await }
    });
    tokio::task::yield_now().await;
    let second = tokio::spawn({
        let service = service.clone();
        async move { service.scan(Duration::from_secs(30)).await }
    });
    tokio::time::advance(Duration::from_secs(31)).await;
    first.await.unwrap().unwrap();
    let error = second.await.unwrap().unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "connecting"));
    tokio::time::advance(Duration::from_secs(60)).await;
    connect.await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn long_scan_blocks_connect_until_it_finishes() {
    let (service, _transport) = nexg_se_service().await;
    let scan = tokio::spawn({
        let service = service.clone();
        async move { service.scan(Duration::from_secs(30)).await }
    });
    tokio::task::yield_now().await;
    let connect = tokio::spawn({
        let service = service.clone();
        async move { service.connect(DeviceSelector::Auto).await }
    });
    tokio::time::advance(Duration::from_secs(31)).await;
    scan.await.unwrap().unwrap();
    connect.await.unwrap().unwrap();
}

#[tokio::test]
async fn connect_without_prior_scan_succeeds() {
    let (service, _transport) = nexg_se_service().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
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
async fn service_connect_uses_the_transport_budget() {
    let transport = Arc::new(CannedTransport::nexg2());
    transport.delay_connect(Duration::from_secs(1));
    let service = Service::new(
        transport.clone(),
        transport_config(Duration::from_millis(100)),
    )
    .unwrap();
    let started = std::time::Instant::now();
    let error = service
        .connect(DeviceSelector::Id {
            id: NEXG2_DEVICE_ID.into(),
        })
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Ble(BleError::Timeout {
            operation: "connect"
        })
    ));
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[tokio::test]
async fn reconnect_uses_the_transport_budget() {
    let transport = Arc::new(CannedTransport::nexg2());
    let service = Service::new(
        transport.clone(),
        transport_config(Duration::from_millis(100)),
    )
    .unwrap();
    service
        .connect(DeviceSelector::Id {
            id: NEXG2_DEVICE_ID.into(),
        })
        .await
        .unwrap();
    transport.delay_connect(Duration::from_secs(1));
    transport.emit_disconnected();
    sleep(Duration::from_millis(10)).await;
    let started = std::time::Instant::now();
    let error = service.state().await.unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(matches!(
        error,
        ServiceError::Plan(PlanError::Link(LinkError::Transport(BleError::Timeout {
            operation: "connect"
        })))
    ));
}

#[tokio::test]
async fn fast_connect_is_unchanged() {
    let transport = Arc::new(CannedTransport::nexg2());
    let service = Service::new(
        transport.clone(),
        ServiceConfig {
            db_path: Some(":memory:".into()),
            ..ServiceConfig::embedded()
        },
    )
    .unwrap();
    let summary = service
        .connect(DeviceSelector::Id {
            id: NEXG2_DEVICE_ID.into(),
        })
        .await
        .unwrap();
    assert_eq!(summary.id, NEXG2_DEVICE_ID);
}

#[tokio::test]
async fn hanging_discover_returns_a_timeout() {
    let transport = Arc::new(CannedTransport::nexg2());
    transport.delay_discover(Duration::from_secs(1));
    let service = Service::new(
        transport.clone(),
        transport_config(Duration::from_millis(100)),
    )
    .unwrap();
    let error = service
        .connect(DeviceSelector::Id {
            id: NEXG2_DEVICE_ID.into(),
        })
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Ble(BleError::Timeout {
            operation: "discover"
        })
    ));
    // Pre-connect cleanup, the decorator's timeout disconnect, and the
    // service's own cleanup after connect_characteristics fails.
    assert_eq!(transport.disconnect_count(), 3);
}

#[tokio::test]
async fn missing_write_characteristic_is_gatt_cache_stale() {
    let (service, transport) = nexg_se_service().await;
    transport.omit_characteristic("0000ab0c-0000-1000-8000-00805f9b34fb");
    let error = service.connect(DeviceSelector::Auto).await.unwrap_err();
    assert!(matches!(error, ServiceError::GattCacheStale {
        characteristic: Some(ref c), property: None, ..
    } if c == "0000ab0c-0000-1000-8000-00805f9b34fb"));
    assert_eq!(error.code(), ApiErrorCode::Transport);
}

#[tokio::test]
async fn write_without_the_write_property_is_gatt_cache_stale() {
    let (service, transport) = nexg_se_service().await;
    transport.set_characteristic_properties(
        "0000ab0c-0000-1000-8000-00805f9b34fb",
        CharacteristicProperties {
            write: false,
            write_without_response: false,
            notify: false,
        },
    );
    let error = service.connect(DeviceSelector::Auto).await.unwrap_err();
    assert!(matches!(error, ServiceError::GattCacheStale {
        property: Some(ref p), ..
    } if p == "write"));
}

#[tokio::test]
async fn write_without_response_only_is_unsupported() {
    let (service, transport) = nexg_se_service().await;
    transport.set_characteristic_properties(
        "0000ab0c-0000-1000-8000-00805f9b34fb",
        CharacteristicProperties {
            write: false,
            write_without_response: true,
            notify: false,
        },
    );
    let error = service.connect(DeviceSelector::Auto).await.unwrap_err();
    assert!(matches!(error, ServiceError::Unsupported(message)
        if message.contains("write-without-response")));
}

#[tokio::test(start_paused = true)]
async fn empty_discovery_is_retried_once() {
    let (service, transport) = nexg_se_service().await;
    transport.empty_discover_times(1);
    service.connect(DeviceSelector::Auto).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn empty_discovery_twice_is_gatt_cache_stale() {
    let (service, transport) = nexg_se_service().await;
    transport.empty_discover_times(2);
    let error = service.connect(DeviceSelector::Auto).await.unwrap_err();
    assert!(matches!(
        error,
        ServiceError::GattCacheStale {
            characteristic: None,
            property: None,
            ..
        }
    ));
}

#[tokio::test]
async fn device_not_found_on_connect_scans_and_retries_once() {
    let (service, transport) = nexg_se_service().await;
    transport.fail_connect_once();
    service.connect(DeviceSelector::Auto).await.unwrap();
}

#[tokio::test]
async fn device_not_found_on_discover_scans_and_retries_once() {
    let (service, transport) = nexg_se_service().await;
    transport.fail_discover_once();
    service.connect(DeviceSelector::Auto).await.unwrap();
}

#[tokio::test]
async fn device_not_found_on_subscribe_scans_and_retries_once() {
    let (service, transport) = nexg_se_service().await;
    transport.fail_subscribe_once();
    service.connect(DeviceSelector::Auto).await.unwrap();
}

#[tokio::test]
async fn missing_notify_characteristic_is_gatt_cache_stale() {
    let (service, transport) = nexg_se_service().await;
    transport.omit_characteristic("0000ab0d-0000-1000-8000-00805f9b34fb");
    let error = service.connect(DeviceSelector::Auto).await.unwrap_err();
    assert!(matches!(error, ServiceError::GattCacheStale {
        characteristic: Some(ref c), property: None, ..
    } if c == "0000ab0d-0000-1000-8000-00805f9b34fb"));
}

#[tokio::test]
async fn notify_without_the_notify_property_is_gatt_cache_stale() {
    let (service, transport) = nexg_se_service().await;
    transport.set_characteristic_properties(
        "0000ab0d-0000-1000-8000-00805f9b34fb",
        CharacteristicProperties {
            write: false,
            write_without_response: false,
            notify: false,
        },
    );
    let error = service.connect(DeviceSelector::Auto).await.unwrap_err();
    assert!(matches!(error, ServiceError::GattCacheStale {
        property: Some(ref p), ..
    } if p == "notify"));
}

#[tokio::test(start_paused = true)]
async fn disconnect_timeout_does_not_block_the_next_connect() {
    let (service, transport) = nexg_se_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    transport.hang_disconnect();
    service.disconnect().await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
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
    service.disconnect().await.unwrap();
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
async fn snapshot_timeout_returns_unavailable() {
    let (service, transport) =
        stage3_service_with_snapshot_timeout(Duration::from_millis(100)).await;
    transport.set_response_delay(Duration::from_secs(1));
    let started = std::time::Instant::now();
    let error = service.state().await.unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "snapshot_timeout"));
    assert!(started.elapsed() < Duration::from_millis(500));
}

#[tokio::test]
async fn tone_and_presets_have_the_snapshot_budget() {
    // A fresh service per call: the first timeout leaves a canceled pending
    // that only Task 4 teaches the link to recover from.
    let (service, transport) =
        stage3_service_with_snapshot_timeout(Duration::from_millis(100)).await;
    transport.set_response_delay(Duration::from_secs(1));
    let started = std::time::Instant::now();
    let error = service.tone().await.unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "snapshot_timeout"));
    assert!(started.elapsed() < Duration::from_millis(500));

    let (service, transport) =
        stage3_service_with_snapshot_timeout(Duration::from_millis(100)).await;
    transport.set_response_delay(Duration::from_secs(1));
    let started = std::time::Instant::now();
    let error = service.presets().await.unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "snapshot_timeout"));
    assert!(started.elapsed() < Duration::from_millis(500));
}

#[tokio::test]
async fn a_waiting_snapshot_includes_the_lock_wait_in_its_budget() {
    let (service, transport) =
        stage3_service_with_snapshot_timeout(Duration::from_millis(100)).await;
    transport.set_response_delay(Duration::from_secs(1));
    let first = tokio::spawn({
        let service = service.clone();
        async move { service.state().await }
    });
    tokio::time::sleep(Duration::from_millis(5)).await;
    let started = std::time::Instant::now();
    let second = service.tone().await;
    assert!(
        matches!(second, Err(ServiceError::Unavailable(reason)) if reason == "snapshot_timeout")
    );
    // 5 ms of the 100 ms budget is left after the lock releases; a fresh
    // deadline would let the call run for another 100 ms.
    assert!(started.elapsed() < Duration::from_millis(150));
    let _ = first.await;
}

#[tokio::test]
async fn second_snapshot_succeeds_after_a_timeout() {
    let (service, transport) =
        stage3_service_with_snapshot_timeout(Duration::from_millis(500)).await;
    transport.set_response_delay(Duration::from_secs(10));
    let error = service.state().await.unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "snapshot_timeout"));

    transport.set_response_delay(Duration::ZERO);
    let snapshot = service.state().await.unwrap();
    assert_eq!(snapshot.state.active_state, Some(1));
}

#[tokio::test]
async fn second_snapshot_waits_for_a_busy_worker() {
    let (service, transport) = stage3_service_with_snapshot_timeout(Duration::from_secs(1)).await;
    transport.delay_write_chunk_once(Duration::from_millis(1500));
    let error = service.state().await.unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "snapshot_timeout"));

    let started = std::time::Instant::now();
    let snapshot = service.state().await.unwrap();
    assert_eq!(snapshot.state.active_state, Some(1));
    assert!(started.elapsed() < Duration::from_secs(2));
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
async fn state_reads_ten_commands_and_no_names() {
    let (service, transport) = nexg2_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let before = transport.writes().len();
    service.state().await.unwrap();
    assert_eq!(transport.writes().len() - before, 10);
    assert!(
        !written_frames(&transport)
            .iter()
            .any(|frame| frame.opcode == 0x1032),
        "state must not read the 20 tone names"
    );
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
async fn capabilities_hide_every_stage3_leaf_for_non_se() {
    let (service, _transport) = stage3_service_with_name("NEXG2").await;
    let caps = service.capabilities().await.unwrap();
    assert!(
        caps.capabilities
            .iter()
            .all(|view| !is_stage3_id(&view.capability.id.0))
    );
}

#[tokio::test]
async fn capabilities_hide_tools_on_the_nexg_se() {
    let (service, _transport) = stage3_service().await;
    let caps = service.capabilities().await.unwrap();
    assert!(
        caps.capabilities
            .iter()
            .all(|view| !is_tools_id(&view.capability.id.0)),
        "the NEXG SE has no drum machine, so tools must stay hidden"
    );
    assert!(
        caps.capabilities
            .iter()
            .any(|view| view.capability.id.0 == "global.master_volume"),
        "the other stage 3 controls must stay visible"
    );
}

#[tokio::test]
async fn capabilities_return_timeout_on_failed_version() {
    let (service, transport) = stage3_service_with_timeout(Duration::from_millis(50)).await;
    service.clear_version_for_test().await;
    transport.drop_response_once(0x0000);
    let error = service.capabilities().await.unwrap_err();
    assert_eq!(error.code(), ApiErrorCode::Timeout);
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

fn written_frames(transport: &CannedTransport) -> Vec<RawFrame> {
    let mut codec = Nexg2Codec::default();
    let mut frames = Vec::new();
    for write in transport.writes() {
        frames.extend(codec.decode(&write.bytes).unwrap());
    }
    frames
}

#[tokio::test]
async fn set_capability_channel_read_modify_write() {
    let (service, transport) = nexg2_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let value = service
        .set_capability(
            &CapabilityId("mixer.line_out".into()),
            CapabilityValue::Integer(51),
            false,
        )
        .await
        .unwrap();
    assert_eq!(value, CapabilityValue::Integer(51));
    let frame = written_frames(&transport)
        .into_iter()
        .find(|f| f.opcode == 0x0020)
        .unwrap();
    assert_eq!(&frame.payload[4..6], &[0, 51]);
    assert_eq!(&frame.payload[6..8], &[0, 60]);
}

#[tokio::test]
async fn set_capability_switch_leaves_the_mixer_channels_alone() {
    let (service, transport) = nexg2_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    service.state().await.unwrap();
    let before = service
        .test_snapshot()
        .await
        .state
        .mixer
        .unwrap()
        .channels
        .unwrap();
    let value = service
        .set_capability(
            &CapabilityId("mixer.switch".into()),
            CapabilityValue::Boolean(true),
            false,
        )
        .await
        .unwrap();
    assert_eq!(value, CapabilityValue::Boolean(true));
    let after = service
        .test_snapshot()
        .await
        .state
        .mixer
        .unwrap()
        .channels
        .unwrap();
    assert_eq!(before, after);
    assert!(
        !written_frames(&transport)
            .iter()
            .any(|frame| frame.opcode == 0x0020),
        "the switch must not rewrite the 18-byte mixer payload"
    );
}

#[tokio::test]
async fn set_capability_switch_uses_the_console_mode_command() {
    let (service, transport) = nexg2_service().await;
    transport.set_mixer_payload(vec![
        0, 2, 0, 3, 0, 50, 0, 60, 0, 70, 0, 80, 0, 90, 0, 40, 0, 30,
    ]);
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let value = service
        .set_capability(
            &CapabilityId("mixer.switch".into()),
            CapabilityValue::Boolean(true),
            false,
        )
        .await
        .unwrap();
    assert_eq!(value, CapabilityValue::Boolean(true));
    let frames = written_frames(&transport);
    assert!(
        frames
            .iter()
            .any(|frame| frame.opcode == 0x0019 && frame.payload == [1, 0, 0, 90]),
        "the switch must use the console mode command"
    );
    assert!(
        !frames.iter().any(|frame| frame.opcode == 0x0020),
        "the switch must not touch the 18-byte mixer payload"
    );
}

#[tokio::test]
async fn channel_write_keeps_the_console_switch() {
    let (service, _transport) = nexg2_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    service.state().await.unwrap();
    service
        .set_capability(
            &CapabilityId("mixer.switch".into()),
            CapabilityValue::Boolean(true),
            false,
        )
        .await
        .unwrap();
    service
        .set_capability(
            &CapabilityId("mixer.line_out".into()),
            CapabilityValue::Integer(50),
            false,
        )
        .await
        .unwrap();
    let mixer = service.test_snapshot().await.state.mixer.unwrap();
    assert_eq!(mixer.switch, 1, "a channel write must not clear the switch");
    assert_eq!(mixer.channels.unwrap().line_out, 50);
}

#[tokio::test]
async fn concurrent_mixer_writes_serialize_on_the_session() {
    let (service, transport) = nexg2_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let line_out = CapabilityId("mixer.line_out".into());
    let (a, b) = tokio::join!(
        service.set_capability(&line_out, CapabilityValue::Integer(51), false),
        service.set_capability(&line_out, CapabilityValue::Integer(52), false),
    );
    assert!(a.is_ok(), "first write: {a:?}");
    assert!(b.is_ok(), "second write: {b:?}");
    let ops: Vec<u16> = written_frames(&transport)
        .iter()
        .map(|f| f.opcode)
        .collect();
    let first_write = ops
        .iter()
        .position(|&op| op == 0x0020)
        .expect("a mixer write");
    let next_write = ops
        .iter()
        .skip(first_write + 1)
        .position(|&op| op == 0x0020)
        .map(|i| i + first_write + 1);
    let first_read = ops
        .iter()
        .skip(first_write + 1)
        .position(|&op| op == 0x1020)
        .map(|i| i + first_write + 1);
    assert!(first_read.is_some(), "the first write must be read back");
    if let Some(next) = next_write {
        assert!(
            first_read.unwrap() < next,
            "a second mixer write must wait for the first read-back"
        );
    }
}

#[tokio::test]
async fn set_capability_writes_each_channel_and_preserves_kind_and_gt_in() {
    let (service, transport) = nexg2_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let cases = [
        ("mixer.line_out", 4usize, 51u8),
        ("mixer.line_in", 6, 61),
        ("mixer.otg", 8, 71),
        ("mixer.mic", 10, 81),
        ("mixer.hp", 12, 91),
        ("mixer.bt", 14, 41),
        ("mixer.gt", 16, 31),
    ];
    for (id, offset, value) in cases {
        service
            .set_capability(
                &CapabilityId(id.into()),
                CapabilityValue::Integer(value as i64),
                false,
            )
            .await
            .unwrap();
        let frames = written_frames(&transport);
        let frame = frames.iter().rev().find(|f| f.opcode == 0x0020).unwrap();
        assert_eq!(
            &frame.payload[1..4],
            &[2, 0, 3],
            "kind and gt_in must be preserved for {id}"
        );
        assert_eq!(
            &frame.payload[offset..offset + 2],
            &[0, value],
            "{id} must be written at offset {offset}"
        );
        assert_eq!(
            frame.payload[0], 1,
            "a channel write must preserve the switch"
        );
    }
}

#[tokio::test]
async fn set_capability_rejects_out_of_range() {
    let (service, _transport) = nexg2_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    for value in [CapabilityValue::Integer(101), CapabilityValue::Integer(-1)] {
        assert!(matches!(
            service
                .set_capability(&CapabilityId("mixer.line_out".into()), value, false)
                .await
                .unwrap_err(),
            ServiceError::InvalidArgument(_)
        ));
    }
}

#[tokio::test]
async fn set_capability_rejects_unverified_profile() {
    let (service, _transport) =
        test_service(vec![("mock-nexg2n".into(), Some("NEXG2N System".into()))]).await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let error = service
        .set_capability(
            &CapabilityId("mixer.line_out".into()),
            CapabilityValue::Integer(51),
            false,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(_)));
}

#[tokio::test]
async fn set_capability_channels_require_the_full_mixer_state() {
    let (service, transport) = nexg2_service().await;
    transport.set_mixer_payload(vec![1, 2, 0, 3]);
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let error = service
        .set_capability(
            &CapabilityId("mixer.line_out".into()),
            CapabilityValue::Integer(51),
            false,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(error, ServiceError::Unavailable(_)),
        "a short mixer must refuse mixer.line_out"
    );
    let value = service
        .set_capability(
            &CapabilityId("mixer.switch".into()),
            CapabilityValue::Boolean(false),
            false,
        )
        .await
        .unwrap();
    assert_eq!(value, CapabilityValue::Boolean(false));
}

#[tokio::test]
async fn short_mixer_read_back_invalidates_and_is_unavailable() {
    let (service, transport) = nexg2_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    transport.short_mixer_after_write();
    let error = service
        .set_capability(
            &CapabilityId("mixer.line_out".into()),
            CapabilityValue::Integer(51),
            false,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(_)));
    let snapshot = service.test_snapshot().await;
    assert!(
        snapshot.state.mixer.is_none(),
        "a short read-back must not be compared against fabricated zeros"
    );
}

#[tokio::test(start_paused = true)]
async fn set_capability_pre_write_read_failure_is_unavailable() {
    let (service, transport) = test_service_with_timeout(Duration::from_millis(50)).await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    transport.drop_response_once(0x1020);
    let error = service
        .set_capability(
            &CapabilityId("mixer.line_out".into()),
            CapabilityValue::Integer(51),
            false,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(_)));
}

const SILENT_COMMANDS: &str = include_str!("fixtures/stage2-commands-silent-mixer.toml");

#[tokio::test(start_paused = true)]
async fn write_only_mixer_write_reads_back() {
    let (service, transport) =
        test_service_with_command_map(SILENT_COMMANDS, Duration::from_millis(100)).await;
    transport.silent_mixer_writes();
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let value = service
        .set_capability(
            &CapabilityId("mixer.line_out".into()),
            CapabilityValue::Integer(51),
            false,
        )
        .await
        .unwrap();
    assert_eq!(value, CapabilityValue::Integer(51));
    assert!(
        written_frames(&transport)
            .iter()
            .any(|f| f.opcode == 0x0020)
    );
}

#[tokio::test(start_paused = true)]
async fn write_only_mixer_read_back_mismatch_is_effect_not_applied() {
    let (service, transport) =
        test_service_with_command_map(SILENT_COMMANDS, Duration::from_millis(100)).await;
    transport.silent_mixer_writes();
    transport.ignore_mixer_writes();
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let error = service
        .set_capability(
            &CapabilityId("mixer.line_out".into()),
            CapabilityValue::Integer(51),
            false,
        )
        .await
        .unwrap_err();
    match error {
        ServiceError::EffectNotApplied {
            details: ApiErrorDetails::Capability { expected, actual },
        } => {
            assert_eq!(expected, CapabilityValue::Integer(51));
            assert_eq!(actual, CapabilityValue::Integer(50));
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn write_only_mixer_delayed_echo_is_ignored() {
    let (service, transport) =
        test_service_with_command_map(SILENT_COMMANDS, Duration::from_millis(100)).await;
    transport.silent_mixer_writes();
    transport.ignore_mixer_writes();
    transport.set_mixer_payload(vec![
        1, 2, 0, 3, 0, 52, 0, 60, 0, 70, 0, 80, 0, 90, 0, 40, 0, 30,
    ]);
    transport.delay_mixer_echo(Duration::from_millis(500));
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let error = service
        .set_capability(
            &CapabilityId("mixer.line_out".into()),
            CapabilityValue::Integer(51),
            false,
        )
        .await
        .unwrap_err();
    match error {
        ServiceError::EffectNotApplied {
            details: ApiErrorDetails::Capability { expected, actual },
        } => {
            assert_eq!(expected, CapabilityValue::Integer(51));
            assert_eq!(
                actual,
                CapabilityValue::Integer(52),
                "read-back must come from 0x1020, not the delayed 0x2020 echo"
            );
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn late_mixer_echo_during_read_is_not_success() {
    let (service, transport) =
        test_service_with_command_map(SILENT_COMMANDS, Duration::from_millis(1000)).await;
    transport.silent_mixer_writes();
    transport.ignore_mixer_writes();
    transport.set_mixer_payload(vec![
        1, 2, 0, 3, 0, 50, 0, 60, 0, 70, 0, 80, 0, 90, 0, 40, 0, 30,
    ]);
    transport.delay_mixer_echo(Duration::from_millis(4100));
    transport.delay_mixer_read(Duration::from_millis(200));
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let error = service
        .set_capability(
            &CapabilityId("mixer.line_out".into()),
            CapabilityValue::Integer(51),
            false,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(error, ServiceError::Unavailable(_)),
        "a late echo must not turn a failed write into success"
    );
    let snapshot = service.test_snapshot().await;
    assert!(
        snapshot.state.mixer.is_none(),
        "an ambiguous read-back invalidates the mixer"
    );
}

#[tokio::test(start_paused = true)]
async fn write_only_mixer_read_back_timeout_invalidates_the_mixer() {
    let (service, transport) =
        test_service_with_command_map(SILENT_COMMANDS, Duration::from_millis(50)).await;
    transport.silent_mixer_writes();
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    service.state().await.unwrap();
    transport.drop_response_once(0x1020);
    let error = service
        .set_capability(
            &CapabilityId("mixer.line_out".into()),
            CapabilityValue::Integer(51),
            false,
        )
        .await
        .unwrap_err();
    assert_eq!(error.code(), ApiErrorCode::Timeout);
    let snapshot = service.test_snapshot().await;
    assert!(
        snapshot.state.mixer.is_none(),
        "a failed write-only read-back must invalidate the mixer"
    );
}

#[tokio::test]
async fn set_capability_read_back_mismatch_is_effect_not_applied() {
    let (service, transport) = nexg2_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    transport.ignore_mixer_writes();
    let error = service
        .set_capability(
            &CapabilityId("mixer.line_out".into()),
            CapabilityValue::Integer(51),
            false,
        )
        .await
        .unwrap_err();
    match error {
        ServiceError::EffectNotApplied {
            details: ApiErrorDetails::Capability { expected, actual },
        } => {
            assert_eq!(expected, CapabilityValue::Integer(51));
            assert_eq!(
                actual,
                CapabilityValue::Integer(50),
                "read-back must come from 0x1020, not the 0x2020 request echo"
            );
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(
        service.test_snapshot().await.state.mixer.is_none(),
        "a read-back mismatch must clear the mixer"
    );
}

#[tokio::test]
async fn malformed_mixer_ack_invalidates_the_mixer() {
    let (service, transport) = nexg2_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    service.state().await.unwrap();
    transport.malformed_mixer_echo();
    let error = service
        .set_capability(
            &CapabilityId("mixer.line_out".into()),
            CapabilityValue::Integer(51),
            false,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::Plan(PlanError::Decode(_))));
    let snapshot = service.test_snapshot().await;
    assert!(
        snapshot.state.mixer.is_none(),
        "a malformed ack must invalidate the mixer"
    );
}

#[tokio::test(start_paused = true)]
async fn set_capability_write_timeout_removes_mixer_state() {
    let (service, transport) = test_service_with_timeout(Duration::from_millis(50)).await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    transport.drop_response_once(0x0020);
    let error = service
        .set_capability(
            &CapabilityId("mixer.line_out".into()),
            CapabilityValue::Integer(51),
            false,
        )
        .await
        .unwrap_err();
    assert_eq!(error.code(), ApiErrorCode::Timeout);
    let before = transport.writes().len();
    tokio::time::advance(Duration::from_secs(3)).await;
    service
        .set_capability(
            &CapabilityId("mixer.line_in".into()),
            CapabilityValue::Integer(61),
            false,
        )
        .await
        .unwrap();
    let frames = {
        let mut codec = Nexg2Codec::default();
        let mut frames = Vec::new();
        for write in &transport.writes()[before..] {
            frames.extend(codec.decode(&write.bytes).unwrap());
        }
        frames
    };
    let read = frames
        .iter()
        .position(|f| f.opcode == 0x1020)
        .expect("mixer re-read after timeout");
    let write = frames
        .iter()
        .position(|f| f.opcode == 0x0020)
        .expect("mixer write after re-read");
    assert!(read < write);
}

const SINGLE_MODE_COMMANDS: &str = include_str!("fixtures/stage2-commands-single-mode.toml");
const PER_BANK_COMMANDS: &str = include_str!("fixtures/stage2-commands-per-bank.toml");

#[tokio::test]
async fn preset_select_preserves_other_banks() {
    let (service, _transport) = nexg2_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let selected = service.preset_select(1, 3).await.unwrap();
    assert_eq!(selected.bank, 1);
    assert_eq!(selected.presets, [1, 3, 3, 4]);
}

#[tokio::test]
async fn preset_select_sends_single_mode_before_the_tone_set() {
    let (service, transport) =
        test_service_with_command_map(SINGLE_MODE_COMMANDS, Duration::from_millis(100)).await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    service.preset_select(1, 3).await.unwrap();
    let frames = written_frames(&transport);
    let mode = frames
        .iter()
        .position(|f| f.opcode == 0x0023)
        .expect("mode write");
    let tone_set = frames
        .iter()
        .position(|f| f.opcode == 0x0031)
        .expect("tone-set write");
    assert!(mode < tone_set);
    assert_eq!(frames[mode].payload, vec![5, 0]);
}

#[tokio::test]
async fn preset_select_sends_per_bank_mode_before_the_tone_set() {
    let (service, transport) =
        test_service_with_command_map(PER_BANK_COMMANDS, Duration::from_millis(100)).await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    service.preset_select(1, 3).await.unwrap();
    let frames = written_frames(&transport);
    let mode = frames
        .iter()
        .position(|f| f.opcode == 0x0023)
        .expect("mode write");
    let tone_set = frames
        .iter()
        .position(|f| f.opcode == 0x0031)
        .expect("tone-set write");
    assert!(mode < tone_set);
    assert_eq!(frames[mode].payload, vec![0, 0]);
}

#[tokio::test]
async fn preset_actions_reject_out_of_range_indices() {
    let (service, _transport) = nexg2_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    for (bank, preset) in [(4, 0), (0, 5)] {
        assert!(matches!(
            service.preset_select(bank, preset).await.unwrap_err(),
            ServiceError::InvalidArgument(_)
        ));
        assert!(matches!(
            service
                .preset_rename(bank, preset, "Clean", true)
                .await
                .unwrap_err(),
            ServiceError::InvalidArgument(_)
        ));
    }
}

#[tokio::test]
async fn preset_select_without_a_mode_does_not_send_0x0023() {
    let (service, transport) = nexg2_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    service.preset_select(1, 3).await.unwrap();
    let frames = written_frames(&transport);
    assert!(
        !frames.iter().any(|f| f.opcode == 0x0023),
        "no mode required"
    );
    assert!(frames.iter().any(|f| f.opcode == 0x0031));
}

#[tokio::test]
async fn preset_select_read_back_mismatch_is_effect_not_applied() {
    let (service, transport) = nexg2_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    transport.ignore_tone_set_writes();
    let error = service.preset_select(1, 3).await.unwrap_err();
    assert!(matches!(error, ServiceError::EffectNotApplied { .. }));
}

#[tokio::test]
async fn preset_select_rejects_unverified_profile() {
    let (service, _transport) =
        test_service(vec![("mock-nexg2n".into(), Some("NEXG2N System".into()))]).await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let error = service.preset_select(0, 0).await.unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(_)));
}

#[tokio::test]
async fn preset_select_rejects_inactive_guitar() {
    let (service, transport) = nexg2_service().await;
    transport.set_active_state(0);
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let error = service.preset_select(0, 0).await.unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(_)));
    let frames = written_frames(&transport);
    assert!(
        !frames
            .iter()
            .any(|f| f.opcode == 0x0023 || f.opcode == 0x0031),
        "inactive guitar must not receive a tone write"
    );
}

#[tokio::test]
async fn preset_select_rechecks_active_state_before_the_tone_set() {
    let (service, transport) = nexg2_service().await;
    transport.set_active_state_after_reads(1, 0);
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let error = service.preset_select(0, 0).await.unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(_)));
    assert_eq!(
        written_frames(&transport)
            .iter()
            .filter(|f| f.opcode == 0x0031)
            .count(),
        0
    );
}

#[tokio::test]
async fn preset_select_rechecks_active_state_before_the_mode_write() {
    let (service, transport) =
        test_service_with_command_map(SINGLE_MODE_COMMANDS, Duration::from_millis(100)).await;
    transport.set_active_state_after_reads(1, 0);
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let error = service.preset_select(1, 3).await.unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(_)));
    let frames = written_frames(&transport);
    assert_eq!(
        frames
            .iter()
            .filter(|f| f.opcode == 0x0023 || f.opcode == 0x0031)
            .count(),
        0
    );
}

#[tokio::test]
async fn preset_select_rechecks_active_state_before_the_tone_set_after_the_mode() {
    let (service, transport) =
        test_service_with_command_map(SINGLE_MODE_COMMANDS, Duration::from_millis(100)).await;
    transport.set_active_state_after_reads(2, 0);
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let error = service.preset_select(1, 3).await.unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(_)));
    let frames = written_frames(&transport);
    assert_eq!(frames.iter().filter(|f| f.opcode == 0x0023).count(), 1);
    assert_eq!(frames.iter().filter(|f| f.opcode == 0x0031).count(), 0);
}

#[tokio::test]
async fn preset_select_disabled_for_partial_mode() {
    let (service, transport) =
        test_service_with_command_map(PARTIAL_COMMANDS, Duration::from_millis(50)).await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let before = transport.writes().len();
    let error = service.preset_select(0, 0).await.unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(_)));
    assert_eq!(
        transport.writes().len(),
        before,
        "partial mode must not send 0x0031"
    );
}

#[tokio::test]
async fn preset_rename_requires_confirmation() {
    let (service, _transport) = nexg2_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let error = service
        .preset_rename(0, 0, "Dread", false)
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::ConfirmationRequired));
}

#[tokio::test]
async fn preset_rename_rejects_unverified_profile() {
    let (service, _transport) =
        test_service(vec![("mock-nexg2n".into(), Some("NEXG2N System".into()))]).await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    let error = service
        .preset_rename(0, 0, "Clean", true)
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(_)));
}

#[tokio::test]
async fn preset_rename_validates_the_name() {
    let (service, _transport) = nexg2_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    for name in ["", " leading", "trailing ", "0123456789abcdefg", "Пресет"] {
        assert!(matches!(
            service.preset_rename(0, 0, name, true).await.unwrap_err(),
            ServiceError::InvalidArgument(_)
        ));
    }
    assert!(
        service
            .preset_rename(0, 0, "Clean Tone", true)
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn preset_rename_read_back_mismatch_is_effect_not_applied() {
    let (service, transport) = nexg2_service().await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    transport.ignore_tone_name_writes();
    let error = service
        .preset_rename(0, 0, "Clean", true)
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::EffectNotApplied { .. }));
}

#[tokio::test(start_paused = true)]
async fn preset_rename_is_not_retried_after_a_timeout() {
    let (service, transport) = test_service_with_timeout(Duration::from_millis(50)).await;
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    transport.drop_response_once(0x0032);
    let error = service
        .preset_rename(0, 0, "Clean", true)
        .await
        .unwrap_err();
    assert_eq!(error.code(), ApiErrorCode::Timeout);
    assert_eq!(
        written_frames(&transport)
            .iter()
            .filter(|f| f.opcode == 0x0032)
            .count(),
        1
    );
}

#[tokio::test(start_paused = true)]
async fn preset_select_timeout_clears_the_tone_set() {
    let transport = Arc::new(CannedTransport::nexg2());
    let service = Service::new(transport.clone(), ServiceConfig::mock()).unwrap();
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    service.state().await.unwrap();
    transport.drop_response_once(0x0031);
    let error = service.preset_select(1, 3).await.unwrap_err();
    assert_eq!(error.code(), ApiErrorCode::Timeout);
    let snapshot = service.test_snapshot().await;
    assert!(snapshot.state.tone_set.is_none());
    assert!(
        snapshot.state.mixer.is_some(),
        "preset select must not clear the mixer"
    );
    assert_eq!(
        written_frames(&transport)
            .iter()
            .filter(|f| f.opcode == 0x0031)
            .count(),
        1
    );
    assert_eq!(
        written_frames(&transport)
            .iter()
            .filter(|f| f.opcode == 0x0023)
            .count(),
        0
    );
}

#[tokio::test(start_paused = true)]
async fn preset_rename_timeout_removes_the_cached_name() {
    let transport = Arc::new(CannedTransport::nexg2());
    let service = Service::new(transport.clone(), ServiceConfig::mock()).unwrap();
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    service.presets().await.unwrap();
    let snapshot = service.test_snapshot().await;
    assert_eq!(snapshot.preset_cache.len(), 20);
    service.state().await.unwrap();
    let snapshot = service.test_snapshot().await;
    assert_eq!(
        snapshot.preset_cache.len(),
        20,
        "state must not clear the preset cache"
    );
    transport.drop_response_once(0x0032);
    assert!(service.preset_rename(0, 0, "Clean", true).await.is_err());
    let snapshot = service.test_snapshot().await;
    assert_eq!(snapshot.preset_cache.len(), 19);
    assert!(
        !snapshot
            .preset_cache
            .iter()
            .any(|name| name.bank == 0 && name.preset == 0)
    );
    assert!(
        snapshot.state.mixer.is_some(),
        "preset rename must not clear the mixer"
    );
}

#[tokio::test]
async fn canned_transport_identity_is_nexg_se() {
    let (service, _transport) = stage3_service().await;
    let info = service.info().await.unwrap();
    assert_eq!(info.version.device_name, "ENYA_NEXG_SE");
}

#[tokio::test]
async fn stage3_service_reads_dist_from_canned_transport() {
    let (service, _transport) = stage3_service().await;
    let tone = service.tone().await.unwrap().tone;
    assert_eq!(tone.dist.unwrap().gain, 30);
}

#[tokio::test]
async fn state_refresh_preserves_tone_snapshots() {
    let (service, _transport) = connected_service_with_dist().await;
    service.tools().await.unwrap();
    service.clone_eq().await.unwrap();
    service.state().await.unwrap();
    let snapshot = service.state().await.unwrap();
    assert_eq!(snapshot.state.tone.unwrap().dist.unwrap().gain, 30);
    assert!(snapshot.state.tools.is_some());
    assert!(snapshot.state.clone_eq.is_some());
    assert!(snapshot.state.lamp.is_some());
}

#[tokio::test]
async fn tone_reports_unsupported_block_without_failing() {
    let (service, _transport) = stage3_service_without_dist().await;
    let snapshot = service.tone().await.unwrap();
    assert!(
        snapshot
            .missing
            .iter()
            .any(|issue| issue.reason == StateIssueReason::Unsupported)
    );
    assert!(snapshot.tone.guitar_eq.is_some());
}

#[tokio::test]
async fn preset_select_clears_tone_and_clone_cache() {
    let (service, _transport) = connected_service_with_dist().await;
    service.clone_eq().await.unwrap();
    service.preset_select(1, 0).await.unwrap();
    let snapshot = service.state().await.unwrap();
    assert!(snapshot.state.tone.is_none());
    assert!(snapshot.state.clone_eq.is_none());
}

#[tokio::test]
async fn clone_eq_write_preserves_other_gains() {
    let (service, _transport) = stage3_service().await;
    service.clone_eq().await.unwrap();
    service
        .set_capability(
            &cap("tone.eq.clone.gain0"),
            CapabilityValue::Integer(13),
            false,
        )
        .await
        .unwrap();
    let clone = service.clone_eq().await.unwrap().clone_eq;
    assert_eq!(clone.gains[0], 13);
    assert_eq!(clone.gains[1], 12);
    assert_eq!(clone.freqs[0], 31);
}

#[tokio::test]
async fn clone_gain_above_twenty_four_is_rejected() {
    let (service, _transport) = stage3_service().await;
    let error = service
        .set_capability(
            &cap("tone.eq.clone.gain0"),
            CapabilityValue::Integer(25),
            false,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::InvalidArgument(_)));
}

#[tokio::test]
async fn set_dist_gain_preserves_other_fields() {
    let (service, _transport) = connected_service_with_dist().await;
    let value = service
        .set_capability(
            &cap("tone.effects.dist.gain"),
            CapabilityValue::Integer(40),
            false,
        )
        .await
        .unwrap();
    assert_eq!(value, CapabilityValue::Integer(40));
    let tone = service.tone().await.unwrap().tone;
    let dist = tone.dist.unwrap();
    assert_eq!(dist.gain, 40);
    assert_eq!(dist.level, 10);
    assert_eq!(dist.tone, 50);
    assert_eq!(dist.mix, 100);
}

#[tokio::test]
async fn stage3_write_rejects_non_se() {
    let (service, _transport) = stage3_service_with_name("NEXG2").await;
    let error = service
        .set_capability(
            &cap("tone.effects.dist.gain"),
            CapabilityValue::Integer(40),
            false,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "device_identity"));
}

#[tokio::test]
async fn stage3_write_reads_the_identity_when_missing() {
    let (service, _transport) = connected_service_with_dist().await;
    service.clear_version_for_test().await;
    let value = service
        .set_capability(
            &cap("tone.effects.dist.gain"),
            CapabilityValue::Integer(40),
            false,
        )
        .await
        .unwrap();
    assert_eq!(value, CapabilityValue::Integer(40));
}

#[tokio::test]
async fn stage3_write_fails_identity_when_the_version_read_fails() {
    let (service, transport) = stage3_service_with_timeout(Duration::from_millis(50)).await;
    service.clear_version_for_test().await;
    transport.drop_response_once(0x0000);
    let error = service
        .set_capability(
            &cap("tone.effects.dist.gain"),
            CapabilityValue::Integer(40),
            false,
        )
        .await
        .unwrap_err();
    assert_eq!(error.code(), ApiErrorCode::Timeout);
    assert!(
        !transport
            .writes()
            .iter()
            .any(|write| write.bytes.get(4..6) == Some(&[0x00, 0x13])),
        "SetDist was sent without a fresh base"
    );
}

#[tokio::test]
async fn eq_band_above_twenty_four_is_rejected() {
    let (service, _transport) = connected_service_with_dist().await;
    let error = service
        .set_capability(
            &cap("tone.eq.guitar.band0"),
            CapabilityValue::Integer(25),
            false,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::InvalidArgument(_)));
}

#[tokio::test]
async fn guitar_eq_band_write_preserves_other_bands_and_level() {
    let (service, _transport) = connected_service_with_dist().await;
    service
        .set_capability(
            &cap("tone.eq.guitar.band0"),
            CapabilityValue::Integer(11),
            false,
        )
        .await
        .unwrap();
    let eq = service.tone().await.unwrap().tone.guitar_eq.unwrap();
    assert_eq!(eq.bands[0], 11);
    assert_eq!(eq.bands[1], 10);
    assert_eq!(eq.level, 60);
    assert_eq!(eq.switch, 1);
}

#[tokio::test]
async fn fx_type_change_does_not_copy_the_old_pair() {
    let (service, transport) = connected_service_with_dist().await;
    service
        .set_capability(
            &cap("tone.effects.fx.type"),
            CapabilityValue::Text("1".into()),
            false,
        )
        .await
        .unwrap();
    let frames = written_frames(&transport);
    let fx_write = frames
        .iter()
        .rev()
        .find(|frame| frame.opcode == 0x0015)
        .unwrap();
    assert_eq!(&fx_write.payload[2..6], &[0, 0, 0, 0]);
    let fx = service.tone().await.unwrap().tone.fx.unwrap();
    assert_eq!(fx.kind, 1);
    assert_eq!(fx.depth, 0);
    assert_eq!(fx.rate, 0);
}

#[tokio::test]
async fn enum_text_is_converted_to_wire_value() {
    let (service, _transport) = connected_service_with_dist().await;
    let value = service
        .set_capability(
            &cap("tone.effects.fx.type"),
            CapabilityValue::Text("3".into()),
            false,
        )
        .await
        .unwrap();
    assert_eq!(value, CapabilityValue::Text("3".into()));
}

#[tokio::test]
async fn delay_type_enum_is_written_as_a_number() {
    let (service, _transport) = connected_service_with_dist().await;
    let value = service
        .set_capability(
            &cap("tone.effects.delay.type"),
            CapabilityValue::Text("1".into()),
            false,
        )
        .await
        .unwrap();
    assert_eq!(value, CapabilityValue::Text("1".into()));
    let delay = service.tone().await.unwrap().tone.delay.unwrap();
    assert_eq!(delay.kind, 1);
    assert_eq!(delay.time, 500);
}

#[tokio::test]
async fn read_back_mismatch_reports_effect_not_applied() {
    let (service, transport) = connected_service_with_dist().await;
    transport.ignore_write_once(0x0013);
    let error = service
        .set_capability(
            &cap("tone.effects.dist.gain"),
            CapabilityValue::Integer(40),
            false,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::EffectNotApplied { .. }));
}

#[tokio::test]
async fn ambiguous_read_back_is_rejected() {
    let (service, transport) = connected_service_with_dist().await;
    transport.queue_tone_payload(0x1013, vec![0, 0, 0, 10, 0, 30, 0, 50, 0, 100]);
    let error = service
        .set_capability(
            &cap("tone.effects.dist.gain"),
            CapabilityValue::Integer(40),
            false,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "ambiguous_read_back"));
}

#[tokio::test]
async fn comp_write_preserves_other_fields() {
    let (service, _transport) = connected_service_with_dist().await;
    service
        .set_capability(
            &cap("tone.effects.comp.attack"),
            CapabilityValue::Integer(120),
            false,
        )
        .await
        .unwrap();
    let comp = service.tone().await.unwrap().tone.comp.unwrap();
    assert_eq!(comp.attack, 120);
    assert_eq!(comp.release, 10);
    assert_eq!(comp.level, 50);
    assert_eq!(comp.ratio, 5);
    assert_eq!(comp.threshold, 50);
    assert_eq!(comp.switch, 0);
}

#[tokio::test]
async fn octave_write_preserves_other_fields() {
    let (service, _transport) = connected_service_with_dist().await;
    service
        .set_capability(
            &cap("tone.effects.octave.dry"),
            CapabilityValue::Integer(80),
            false,
        )
        .await
        .unwrap();
    let octave = service.tone().await.unwrap().tone.octave.unwrap();
    assert_eq!(octave.dry, 80);
    assert_eq!(octave.wet, 50);
    assert_eq!(octave.switch, 0);
}

#[tokio::test]
async fn dry_write_preserves_other_fields() {
    let (service, _transport) = connected_service_with_dist().await;
    service
        .set_capability(
            &cap("tone.effects.dry.level"),
            CapabilityValue::Integer(90),
            false,
        )
        .await
        .unwrap();
    let dry = service.tone().await.unwrap().tone.dry.unwrap();
    assert_eq!(dry.level, 90);
    assert_eq!(dry.switch, 1);
}

#[tokio::test]
async fn fx_value_write_preserves_the_current_type_fields() {
    let (service, _transport) = connected_service_with_dist().await;
    service
        .set_capability(
            &cap("tone.effects.fx.depth"),
            CapabilityValue::Integer(70),
            false,
        )
        .await
        .unwrap();
    let fx = service.tone().await.unwrap().tone.fx.unwrap();
    assert_eq!(fx.depth, 70);
    assert_eq!(fx.rate, 75);
    assert_eq!(fx.pre_delay, 50);
    assert_eq!(fx.level, 60);
    assert_eq!(fx.kind, 0);
}

#[tokio::test]
async fn reverb_write_preserves_other_fields() {
    let (service, _transport) = connected_service_with_dist().await;
    service
        .set_capability(
            &cap("tone.effects.reverb.decay"),
            CapabilityValue::Integer(40),
            false,
        )
        .await
        .unwrap();
    let reverb = service.tone().await.unwrap().tone.reverb.unwrap();
    assert_eq!(reverb.decay, 40);
    assert_eq!(reverb.kind, 1);
    assert_eq!(reverb.pre_delay, 20);
    assert_eq!(reverb.lp, 90);
    assert_eq!(reverb.hp, 30);
    assert_eq!(reverb.level, 60);
    assert_eq!(reverb.switch, 1);
}

#[tokio::test]
async fn fx_type_change_rejects_fields_from_other_types() {
    let (service, _transport) = connected_service_with_dist().await;
    service
        .set_capability(
            &cap("tone.effects.fx.type"),
            CapabilityValue::Text("1".into()),
            false,
        )
        .await
        .unwrap();
    let error = service
        .set_capability(
            &cap("tone.effects.fx.pre_delay"),
            CapabilityValue::Integer(10),
            false,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "not_applicable"));
}

#[tokio::test]
async fn tone_write_sends_only_the_changed_block() {
    let (service, transport) = connected_service_with_dist().await;
    service
        .set_capability(
            &cap("tone.effects.dist.gain"),
            CapabilityValue::Integer(40),
            false,
        )
        .await
        .unwrap();
    let writes: Vec<u16> = written_frames(&transport)
        .into_iter()
        .map(|frame| frame.opcode)
        .filter(|opcode| *opcode != 0x0000 && *opcode < 0x1000)
        .collect();
    assert_eq!(writes, vec![0x0013]);
}

#[tokio::test]
async fn guitar_eq_write_keeps_the_voice_and_bt_blocks() {
    let (service, _transport) = connected_service_with_dist().await;
    service
        .set_capability(
            &cap("tone.eq.guitar.band0"),
            CapabilityValue::Integer(11),
            false,
        )
        .await
        .unwrap();
    let tone = service.test_snapshot().await.state.tone.unwrap();
    assert_eq!(tone.voice_eq.unwrap().bands[0], 7);
    assert_eq!(tone.bt_eq.unwrap().bands[0], 12);
    assert_eq!(tone.voice_reverb.unwrap().level, 50);
}

#[tokio::test]
async fn voice_eq_write_preserves_other_bands() {
    let (service, _transport) = connected_service_with_dist().await;
    service
        .set_capability(
            &cap("tone.eq.voice.band0"),
            CapabilityValue::Integer(8),
            false,
        )
        .await
        .unwrap();
    let eq = service.tone().await.unwrap().tone.voice_eq.unwrap();
    assert_eq!(eq.bands[0], 8);
    assert_eq!(eq.bands[1], 12);
    assert_eq!(eq.switch, 1);
    assert_eq!(eq.level, 60);
}

#[tokio::test]
async fn bt_eq_write_preserves_other_bands() {
    let (service, _transport) = connected_service_with_dist().await;
    service
        .set_capability(
            &cap("tone.eq.bluetooth.band0"),
            CapabilityValue::Integer(13),
            false,
        )
        .await
        .unwrap();
    let eq = service.tone().await.unwrap().tone.bt_eq.unwrap();
    assert_eq!(eq.bands[0], 13);
    assert_eq!(eq.bands[1], 12);
    assert_eq!(eq.switch, 1);
    assert_eq!(eq.level, 60);
}

#[tokio::test]
async fn voice_reverb_write_preserves_type_and_switch() {
    let (service, _transport) = connected_service_with_dist().await;
    service
        .set_capability(
            &cap("tone.eq.voice_reverb.level"),
            CapabilityValue::Integer(49),
            false,
        )
        .await
        .unwrap();
    let tone = service.tone().await.unwrap().tone;
    let reverb = tone.voice_reverb.unwrap();
    assert_eq!(reverb.level, 49);
    assert_eq!(reverb.kind, 0);
    assert_eq!(reverb.switch, 1);
}

#[tokio::test]
async fn read_back_timeout_invalidates_the_block() {
    let (service, transport) = stage3_service_with_timeout(Duration::from_millis(50)).await;
    service.tone().await.unwrap();
    transport.drop_response_once(0x1013);
    let error = service
        .set_capability(
            &cap("tone.effects.dist.gain"),
            CapabilityValue::Integer(40),
            false,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "state_missing"));
    let snapshot = service.test_snapshot().await;
    assert!(snapshot.state.tone.and_then(|tone| tone.dist).is_none());
}

#[tokio::test]
async fn write_timeout_invalidates_the_block() {
    let (service, transport) = stage3_service_with_timeout(Duration::from_millis(50)).await;
    service.tone().await.unwrap();
    transport.drop_response_once(0x0013);
    let error = service
        .set_capability(
            &cap("tone.effects.dist.gain"),
            CapabilityValue::Integer(40),
            false,
        )
        .await
        .unwrap_err();
    assert_eq!(error.code(), ApiErrorCode::Timeout);
    let snapshot = service.test_snapshot().await;
    assert!(snapshot.state.tone.and_then(|tone| tone.dist).is_none());
}

#[tokio::test]
async fn global_write_compares_changed_field_and_keeps_battery() {
    let (service, _transport) = connected_service_with_dist().await;
    let value = service
        .set_capability(
            &cap("global.master_volume"),
            CapabilityValue::Integer(9),
            false,
        )
        .await
        .unwrap();
    assert_eq!(value, CapabilityValue::Integer(9));
    let state = service.state().await.unwrap().state;
    let global = state.global.unwrap();
    assert_eq!(global.master_volume, 9);
    assert_eq!(global.screen_light, 60);
    assert_eq!(global.battery, 2);
}

#[tokio::test]
async fn global_enum_is_written_as_a_number() {
    let (service, _transport) = connected_service_with_dist().await;
    let value = service
        .set_capability(
            &cap("global.language"),
            CapabilityValue::Text("1".into()),
            false,
        )
        .await
        .unwrap();
    assert_eq!(value, CapabilityValue::Text("1".into()));
    let global = service.test_snapshot().await.state.global.unwrap();
    assert_eq!(global.language, 1);
    assert_eq!(global.master_volume, 8);
}

#[tokio::test]
async fn global_auto_close_enum_is_written_as_text() {
    let (service, _transport) = connected_service_with_dist().await;
    let value = service
        .set_capability(
            &cap("global.auto_close_time"),
            CapabilityValue::Text("120".into()),
            false,
        )
        .await
        .unwrap();
    assert_eq!(value, CapabilityValue::Text("120".into()));
    let global = service.test_snapshot().await.state.global.unwrap();
    assert_eq!(global.auto_close_time, 120);
    // mock baseline, hardware baseline is master 9 / battery 3
    assert_eq!(global.master_volume, 8);
    assert_eq!(global.battery, 2);

    let sixty = service
        .set_capability(
            &cap("global.auto_close_time"),
            CapabilityValue::Text("60".into()),
            false,
        )
        .await
        .unwrap();
    assert_eq!(sixty, CapabilityValue::Text("60".into()));
    let after_sixty = service.test_snapshot().await.state.global.unwrap();
    assert_eq!(after_sixty.auto_close_time, 60);

    let zero = service
        .set_capability(
            &cap("global.auto_close_time"),
            CapabilityValue::Text("0".into()),
            false,
        )
        .await
        .unwrap();
    assert_eq!(zero, CapabilityValue::Text("0".into()));

    let error = service
        .set_capability(
            &cap("global.auto_close_time"),
            CapabilityValue::Text("45".into()),
            false,
        )
        .await
        .unwrap_err();
    assert_eq!(error.code(), ApiErrorCode::InvalidArgument);
}

#[tokio::test]
async fn global_write_read_back_mismatch_reports_effect_not_applied() {
    let (service, transport) = connected_service_with_dist().await;
    transport.ignore_write_once(0x0021);
    let error = service
        .set_capability(
            &cap("global.master_volume"),
            CapabilityValue::Integer(9),
            false,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::EffectNotApplied { .. }));
}

#[tokio::test]
async fn lamp_write_preserves_mode_and_other_channels() {
    let (service, _transport) = connected_service_with_dist().await;
    service
        .set_capability(&cap("lamp.red"), CapabilityValue::Integer(254), false)
        .await
        .unwrap();
    let state = service.state().await.unwrap().state;
    let lamp = state.lamp.unwrap();
    assert_eq!(lamp.red, 254);
    assert_eq!(lamp.mode, 0);
    assert_eq!(lamp.green, 76);
    assert_eq!(lamp.blue, 108);
}

#[tokio::test]
async fn lamp_mode_enum_is_written_as_a_number() {
    let (service, _transport) = connected_service_with_dist().await;
    let value = service
        .set_capability(&cap("lamp.mode"), CapabilityValue::Text("1".into()), false)
        .await
        .unwrap();
    assert_eq!(value, CapabilityValue::Text("1".into()));
    let lamp = service.state().await.unwrap().state.lamp.unwrap();
    assert_eq!(lamp.mode, 1);
    assert_eq!(lamp.red, 255);
    assert_eq!(lamp.green, 76);
    assert_eq!(lamp.blue, 108);
}

#[tokio::test]
async fn lamp_write_ambiguous_read_back_is_rejected() {
    let (service, transport) = connected_service_with_dist().await;
    service.state().await.unwrap();
    transport.queue_tone_payload(0x1022, vec![0, 255, 76, 108]);
    let error = service
        .set_capability(&cap("lamp.red"), CapabilityValue::Integer(254), false)
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "ambiguous_read_back"));
}

#[tokio::test]
async fn production_manifest_rejects_tools_write() {
    let (service, _transport) = connected_service_with_dist().await;
    let error = service
        .set_capability(
            &cap("tools.loop_volume"),
            CapabilityValue::Integer(13),
            false,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "effect_verified"));
}

#[tokio::test]
async fn override_manifest_allows_tools_write() {
    let (service, _transport) = stage3_service_with_overrides().await;
    service
        .set_capability(
            &cap("tools.loop_volume"),
            CapabilityValue::Integer(13),
            false,
        )
        .await
        .unwrap();
    assert_eq!(service.tools().await.unwrap().tools.loop_volume, 13);
}

#[test]
fn overrides_change_only_the_listed_field() {
    let production = Nexg2CommandMap::from_toml(TEST_COMMANDS).unwrap();
    let overridden =
        Nexg2CommandMap::from_toml_with_overrides(TEST_COMMANDS, TEST_OVERRIDES).unwrap();
    let mut expected = production.spec(CommandId::SetTools).unwrap().clone();
    assert!(!expected.effect_verified);
    expected.effect_verified = true;
    assert_eq!(overridden.spec(CommandId::SetTools), Some(&expected));
    assert_eq!(
        overridden.fixture(CommandId::SetTools),
        production.fixture(CommandId::SetTools)
    );
    for (id, spec) in production.iter() {
        if id != CommandId::SetTools {
            assert_eq!(overridden.spec(id), Some(spec), "{id:?}");
        }
    }
}

#[tokio::test]
async fn tools_write_preserves_bpm_wire_value() {
    let (service, _transport) = stage3_service_with_overrides().await;
    service
        .set_capability(
            &cap("tools.loop_volume"),
            CapabilityValue::Integer(13),
            false,
        )
        .await
        .unwrap();
    let tools = service.tools().await.unwrap().tools;
    assert_eq!(tools.loop_volume, 13);
    assert_eq!(tools.bpm, 80);
    assert_eq!(tools.drum_volume, 14);
}

#[tokio::test]
async fn tools_toggle_is_written_as_a_number() {
    let (service, transport) = stage3_service_with_overrides().await;
    let value = service
        .set_capability(
            &cap("tools.drum_follow"),
            CapabilityValue::Boolean(false),
            false,
        )
        .await
        .unwrap();
    assert_eq!(value, CapabilityValue::Boolean(false));
    let tools = service.test_snapshot().await.state.tools.unwrap();
    assert_eq!(tools.drum_follow, 0);
    let write = written_frames(&transport)
        .into_iter()
        .rev()
        .find(|frame| frame.opcode == 0x0028)
        .unwrap();
    assert_eq!(write.payload[0], 0);
    assert_eq!(write.payload[6], 0);
}

#[tokio::test]
async fn tools_write_timeout_invalidates_the_block() {
    let (service, transport) =
        stage3_service_with_overrides_and_timeout(Duration::from_millis(50)).await;
    transport.drop_response_once(0x1028);
    let error = service
        .set_capability(
            &cap("tools.loop_volume"),
            CapabilityValue::Integer(13),
            false,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "state_missing"));
    assert!(service.test_snapshot().await.state.tools.is_none());
}

#[tokio::test]
async fn setting_writes_reject_non_se() {
    let (service, _transport) = stage3_service_with_name("NEXG2").await;
    let error = service
        .set_capability(&cap("lamp.red"), CapabilityValue::Integer(254), false)
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "device_identity"));
}

#[tokio::test]
async fn wireless_pair_is_rejected_until_effect_verified() {
    let (service, _transport) = connected_service_with_dist().await;
    let error = service.wireless_pair(1, 0, true).await.unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "effect_verified"));
}

#[tokio::test]
async fn wireless_pair_requires_confirmation() {
    let (service, _transport) = connected_service_with_dist().await;
    let error = service.wireless_pair(1, 0, false).await.unwrap_err();
    assert!(matches!(error, ServiceError::ConfirmationRequired));
}

#[tokio::test]
async fn wireless_pair_rejects_non_se() {
    let (service, _transport) = stage3_service_with_name("NEXG2").await;
    let error = service.wireless_pair(1, 0, true).await.unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "device_identity"));
}

#[tokio::test]
async fn failed_resync_keeps_needs_resync_and_retries_on_next_call() {
    let (service, transport) = stage3_service_with_timeout(Duration::from_millis(50)).await;
    service.clear_version_for_test().await;
    transport.drop_response_once(0x0000);
    let error = service.info().await.unwrap_err();
    assert_eq!(error.code(), ApiErrorCode::Timeout);
    assert!(
        service.test_snapshot().await.needs_resync,
        "a failed resync must keep needs_resync set"
    );
    let info = service.info().await.unwrap();
    assert_eq!(info.version.device_name, "ENYA_NEXG_SE");
    assert!(!service.test_snapshot().await.needs_resync);
}

#[tokio::test]
async fn cleared_version_triggers_resync_without_a_dirty_event() {
    let (service, _transport) = stage3_service().await;
    service.clear_version_for_test().await;
    let info = service.info().await.unwrap();
    assert_eq!(info.version.device_name, "ENYA_NEXG_SE");
}

#[tokio::test]
async fn capabilities_return_timeout_on_failed_resync_version() {
    let (service, transport) = stage3_service_with_timeout(Duration::from_millis(50)).await;
    service.clear_version_for_test().await;
    transport.drop_response_once(0x0000);
    let error = service.capabilities().await.unwrap_err();
    assert_eq!(error.code(), ApiErrorCode::Timeout);
}

#[tokio::test]
async fn capabilities_clean_up_on_device_not_found_during_resync() {
    let (service, transport) = stage3_service_with_timeout(Duration::from_millis(50)).await;
    service.clear_version_for_test().await;
    transport.fail_next_write_with(BleError::DeviceNotFound(DeviceId("mock-nexg-se".into())));
    let error = service.capabilities().await.unwrap_err();
    assert!(matches!(error, ServiceError::NotConnected));
    service.connect(DeviceSelector::Auto).await.unwrap();
}

#[tokio::test]
async fn reconnect_invalidates_non_base_blocks() {
    let (service, transport) = stage3_service().await;
    service.tone().await.unwrap();
    service.tools().await.unwrap();
    service.clone_eq().await.unwrap();
    transport.emit_disconnected();
    tokio::task::yield_now().await;
    let info = service.info().await.unwrap();
    assert_eq!(info.version.device_name, "ENYA_NEXG_SE");
    let snapshot = service.test_snapshot().await;
    assert!(snapshot.state.tone.is_none());
    assert!(snapshot.state.tools.is_none());
    assert!(snapshot.state.clone_eq.is_none());
}

#[tokio::test]
async fn resync_mixed_generation_does_not_mix_global() {
    let (service, transport) = stage3_service().await;
    service.clear_version_for_test().await;
    transport.set_global_payload(vec![0x2a, 0x3c, 0x1e, 0x00, 0x01, 0x05]);
    // Connect already consumed response 1 of GetDeviceId; the resync read is next.
    transport.disconnect_on_nth_response(0x1005, 2);
    let info = service.info().await.unwrap();
    assert_eq!(info.version.device_name, "ENYA_NEXG_SE");
    let snapshot = service.test_snapshot().await;
    let global = snapshot.state.global.expect("global missing after resync");
    assert_eq!(global.master_volume, 42);
    assert_eq!(global.battery, 5);
    assert!(!snapshot.needs_resync);
    assert!(
        transport.response_count(0x0000) >= 2,
        "resync was not repeated after the mid-resync disconnect"
    );
}

#[tokio::test]
async fn connect_early_return_leaves_needs_resync() {
    let (service, transport) = stage3_service().await;
    transport.emit_disconnected();
    tokio::task::yield_now().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    assert!(service.test_snapshot().await.needs_resync);
    let info = service.info().await.unwrap();
    assert_eq!(info.version.device_name, "ENYA_NEXG_SE");
    assert!(!service.test_snapshot().await.needs_resync);
}

#[tokio::test]
async fn set_capability_with_dropped_version_gets_timeout_and_no_write() {
    let (service, transport) = stage3_service_with_timeout(Duration::from_millis(50)).await;
    service.clear_version_for_test().await;
    transport.drop_response_once(0x0000);
    let error = service
        .set_capability(&cap("lamp.red"), CapabilityValue::Integer(254), false)
        .await
        .unwrap_err();
    assert_eq!(error.code(), ApiErrorCode::Timeout);
    assert!(
        !transport
            .writes()
            .iter()
            .any(|write| write.bytes.get(4..6) == Some(&[0x00, 0x22])),
        "SetLamp was sent without a fresh base"
    );
}

#[tokio::test]
async fn tone_gets_device_not_found_and_connect_recovers() {
    let (service, transport) = stage3_service().await;
    service.state().await.unwrap();
    service.tone().await.unwrap();
    service.tools().await.unwrap();
    service.clone_eq().await.unwrap();
    transport.fail_next_write_with(BleError::DeviceNotFound(DeviceId("mock-nexg-se".into())));
    let error = service.tone().await.unwrap_err();
    assert!(matches!(error, ServiceError::NotConnected));
    service.connect(DeviceSelector::Auto).await.unwrap();
    let snapshot = service.test_snapshot().await;
    assert!(snapshot.state.tone.is_none());
    assert!(snapshot.state.tools.is_none());
    assert!(snapshot.state.clone_eq.is_none());
    assert!(snapshot.state.mixer.is_none());
    assert!(snapshot.state.lamp.is_none());
}

#[tokio::test]
async fn tone_gets_closed_and_connect_recovers() {
    let (service, _transport) = stage3_service().await;
    service.state().await.unwrap();
    service.tone().await.unwrap();
    service.tools().await.unwrap();
    service.clone_eq().await.unwrap();
    service.test_kill_link().await;
    let error = service.tone().await.unwrap_err();
    assert!(matches!(error, ServiceError::NotConnected));
    service.connect(DeviceSelector::Auto).await.unwrap();
    let snapshot = service.test_snapshot().await;
    assert!(snapshot.state.tone.is_none());
    assert!(snapshot.state.tools.is_none());
    assert!(snapshot.state.clone_eq.is_none());
    assert!(snapshot.state.mixer.is_none());
    assert!(snapshot.state.lamp.is_none());
}

#[tokio::test]
async fn set_lamp_gets_device_not_found_on_write_and_connect_recovers() {
    let (service, transport) = stage3_service().await;
    service.state().await.unwrap();
    service.tone().await.unwrap();
    service.tools().await.unwrap();
    service.clone_eq().await.unwrap();
    transport.fail_write_with_on_call(BleError::DeviceNotFound(DeviceId("mock-nexg-se".into())), 1);
    let error = service
        .set_capability(&cap("lamp.red"), CapabilityValue::Integer(254), false)
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::NotConnected));
    service.connect(DeviceSelector::Auto).await.unwrap();
    let snapshot = service.test_snapshot().await;
    assert!(snapshot.state.tone.is_none());
    assert!(snapshot.state.tools.is_none());
    assert!(snapshot.state.clone_eq.is_none());
    assert!(snapshot.state.mixer.is_none());
    assert!(snapshot.state.lamp.is_none());
}

#[tokio::test]
async fn silent_dirty_resyncs_before_the_next_write() {
    let (service, transport) = stage3_service().await;
    service.test_emit_link_events(1).await;
    let info = service.info().await.unwrap();
    assert_eq!(info.version.device_name, "ENYA_NEXG_SE");
    assert!(!service.test_snapshot().await.needs_resync);
    assert!(
        transport.response_count(0x0000) >= 2,
        "the pending NeedsResync did not force a resync"
    );
    service.test_emit_link_events(1).await;
    let value = service
        .set_capability(&cap("lamp.red"), CapabilityValue::Integer(254), false)
        .await
        .unwrap();
    assert_eq!(value, CapabilityValue::Integer(254));
    assert!(!service.test_snapshot().await.needs_resync);
    assert!(
        transport.response_count(0x0000) >= 3,
        "the second NeedsResync did not force a resync"
    );
    assert!(
        transport.response_count(0x1022) >= 1,
        "lamp was not re-read"
    );
}

#[tokio::test]
async fn lagged_service_receiver_resyncs_on_the_next_method() {
    let (service, transport) = stage3_service().await;
    service.test_emit_link_events(100).await;
    let info = service.info().await.unwrap();
    assert_eq!(info.version.device_name, "ENYA_NEXG_SE");
    assert!(!service.test_snapshot().await.needs_resync);
    assert!(
        transport.response_count(0x0000) >= 2,
        "a lagged receiver did not force a resync"
    );
}

#[tokio::test]
async fn wireless_pair_resyncs_before_the_effect_check() {
    let (service, transport) = stage3_service().await;
    transport.emit_disconnected();
    tokio::task::yield_now().await;
    let error = service.wireless_pair(1, 0, true).await.unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "effect_verified"));
    assert!(!service.test_snapshot().await.needs_resync);
    assert!(transport.response_count(0x0000) >= 2);
}

#[tokio::test]
async fn state_does_not_mix_two_connections() {
    let (service, transport) = stage3_service().await;
    service.tone().await.unwrap();
    service.tools().await.unwrap();
    service.clone_eq().await.unwrap();
    transport.disconnect_on_nth_response(0x1022, 1);
    let state = service.state().await.unwrap();
    assert!(state.state.global.is_some());
    assert!(state.state.mixer.is_some());
    assert!(state.state.lamp.is_some());
    assert!(state.state.tone.is_none());
    assert!(state.state.tools.is_none());
    assert!(state.state.clone_eq.is_none());
    assert!(service.test_snapshot().await.needs_resync);
    assert!(
        transport.response_count(0x0000) >= 2,
        "state was not repeated after the mid-read disconnect"
    );
    let value = service
        .set_capability(&cap("lamp.red"), CapabilityValue::Integer(254), false)
        .await
        .unwrap();
    assert_eq!(value, CapabilityValue::Integer(254));
    assert!(!service.test_snapshot().await.needs_resync);
}

#[tokio::test]
async fn presets_survive_a_reconnect_and_mark_needs_resync() {
    let (service, transport) = stage3_service().await;
    transport.disconnect_on_nth_response(0x1032, 1);
    let presets = service.presets().await.unwrap();
    assert!(!presets.is_empty());
    assert!(service.test_snapshot().await.needs_resync);
    let value = service
        .set_capability(&cap("lamp.red"), CapabilityValue::Integer(254), false)
        .await
        .unwrap();
    assert_eq!(value, CapabilityValue::Integer(254));
    assert!(!service.test_snapshot().await.needs_resync);
}

#[tokio::test]
async fn state_two_triggers_returns_resync_without_committing() {
    let (service, transport) = stage3_service().await;
    let before = service.test_snapshot().await;
    transport.disconnect_on_nth_response(0x1020, 1);
    transport.disconnect_on_nth_response(0x1020, 3);
    let error = service.state().await.unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "resync"));
    let snapshot = service.test_snapshot().await;
    assert!(snapshot.needs_resync);
    assert_eq!(
        snapshot.state, before.state,
        "a partial state accumulator was committed"
    );
}

#[tokio::test]
async fn state_timeout_keeps_previous_version_and_marks_resync() {
    let (service, transport) = stage3_service().await;
    let before = service.test_snapshot().await;
    assert!(before.state.version.is_some());
    transport.drop_response_once(0x0000);
    let snapshot = service.state().await.unwrap();
    assert_eq!(snapshot.state.version, before.state.version);
    assert!(snapshot.missing.iter().any(|issue| {
        issue.reason == StateIssueReason::Timeout
            && issue
                .paths
                .iter()
                .any(|path| path.0.starts_with("version."))
    }));
    assert!(service.test_snapshot().await.needs_resync);
}

#[tokio::test]
async fn tone_two_triggers_returns_resync_without_committing() {
    let (service, transport) = stage3_service().await;
    transport.disconnect_on_nth_response(0x1011, 1);
    transport.disconnect_on_nth_response(0x1011, 3);
    let error = service.tone().await.unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "resync"));
    let snapshot = service.test_snapshot().await;
    assert!(snapshot.needs_resync);
    assert!(
        snapshot.state.tone.is_none(),
        "a partial tone accumulator was committed"
    );
}

#[tokio::test]
async fn presets_two_triggers_returns_resync_without_committing() {
    let (service, transport) = stage3_service().await;
    transport.disconnect_on_nth_response(0x1032, 1);
    transport.disconnect_on_nth_response(0x1032, 22);
    let error = service.presets().await.unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "resync"));
    let snapshot = service.test_snapshot().await;
    assert!(snapshot.needs_resync);
    assert!(
        snapshot.preset_cache.is_empty(),
        "a partial preset map was committed"
    );
}

#[tokio::test]
async fn set_guitar_eq_missing_tone_and_shutdown_on_pre_read_cleans_up() {
    let (service, _transport) = stage3_service().await;
    service.test_fail_next_link_error(LinkError::Shutdown).await;
    let error = service
        .set_capability(
            &cap("tone.eq.guitar.band0"),
            CapabilityValue::Integer(10),
            false,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::NotConnected));
    service.connect(DeviceSelector::Auto).await.unwrap();
}

#[tokio::test]
async fn set_tools_shutdown_on_pre_read_cleans_up() {
    let (service, _transport) = stage3_service_with_overrides().await;
    service.test_fail_next_link_error(LinkError::Shutdown).await;
    let error = service
        .set_capability(
            &cap("tools.loop_volume"),
            CapabilityValue::Integer(50),
            false,
        )
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::NotConnected));
    service.connect(DeviceSelector::Auto).await.unwrap();
}

#[tokio::test]
async fn set_mixer_shutdown_on_pre_read_cleans_up() {
    let (service, _transport) = stage3_service().await;
    service.test_fail_next_link_error(LinkError::Shutdown).await;
    let error = service
        .set_capability(&cap("mixer.line_out"), CapabilityValue::Integer(50), false)
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::NotConnected));
    service.connect(DeviceSelector::Auto).await.unwrap();
}

#[tokio::test]
async fn tone_survives_a_reconnect_and_marks_needs_resync() {
    let (service, transport) = stage3_service().await;
    transport.disconnect_on_nth_response(0x1011, 1);
    let tone = service.tone().await.unwrap();
    assert!(tone.tone.guitar_eq.is_some());
    assert!(service.test_snapshot().await.needs_resync);
    let value = service
        .set_capability(&cap("lamp.red"), CapabilityValue::Integer(254), false)
        .await
        .unwrap();
    assert_eq!(value, CapabilityValue::Integer(254));
    assert!(!service.test_snapshot().await.needs_resync);
}

#[tokio::test]
async fn tone_screen_reads_fourteen_commands() {
    let (service, transport) = connected_service_with_dist().await;
    let before = transport.writes().len();
    let screen = service.tone_screen().await.unwrap();
    assert_eq!(screen.active_state, Some(1));
    assert_eq!(screen.tone_set.unwrap().bank, 2);
    assert_eq!(screen.preset_name.unwrap().name, "Tone 2-3");
    assert_eq!(transport.writes().len() - before, 14);
}

#[tokio::test]
async fn tone_screen_retries_after_a_mid_read_disconnect() {
    let (service, transport) = connected_service_with_dist().await;
    let reads_before = transport.response_count(0x1013);
    transport.disconnect_on_nth_response(0x1013, reads_before + 1);
    let screen = service.tone_screen().await.unwrap();
    assert_eq!(screen.active_state, Some(1));
    assert_eq!(screen.preset_name.unwrap().name, "Tone 2-3");
    // One dropped response, one executor retry after the reconnect, and a
    // full second attempt because finish_read saw the reconnect.
    assert_eq!(transport.response_count(0x1013), reads_before + 3);
}

#[tokio::test]
async fn tone_screen_keeps_the_set_when_the_name_fails() {
    let (service, transport) = stage3_service_with_timeout(Duration::from_millis(50)).await;
    transport.drop_response_once(0x1032);
    let screen = service.tone_screen().await.unwrap();
    assert!(screen.tone_set.is_some());
    assert!(screen.preset_name.is_none());
}

#[tokio::test]
async fn set_lamp_with_device_not_found_on_pre_read_cleans_up() {
    let (service, transport) = stage3_service().await;
    transport.fail_next_write_with(BleError::DeviceNotFound(DeviceId("mock-nexg-se".into())));
    let error = service
        .set_capability(&cap("lamp.red"), CapabilityValue::Integer(254), false)
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::NotConnected));
    service.connect(DeviceSelector::Auto).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn dropped_response_invalidates_every_write_branch() {
    enum Block {
        Tone,
        Global,
        Lamp,
        Tools,
        CloneEq,
        Mixer,
    }
    let cases = [
        (
            "tone.eq.guitar.band0",
            CapabilityValue::Integer(10),
            0x0011,
            Block::Tone,
        ),
        (
            "global.master_volume",
            CapabilityValue::Integer(9),
            0x0021,
            Block::Global,
        ),
        (
            "lamp.red",
            CapabilityValue::Integer(50),
            0x0022,
            Block::Lamp,
        ),
        (
            "tools.loop_volume",
            CapabilityValue::Integer(50),
            0x0028,
            Block::Tools,
        ),
        (
            "tone.eq.clone.gain0",
            CapabilityValue::Integer(10),
            0x001A,
            Block::CloneEq,
        ),
        (
            "mixer.line_out",
            CapabilityValue::Integer(50),
            0x0020,
            Block::Mixer,
        ),
        (
            "mixer.switch",
            CapabilityValue::Boolean(true),
            0x0019,
            Block::Mixer,
        ),
    ];
    for (id, value, opcode, block) in cases {
        let (service, transport) = stage3_service_with_overrides().await;
        service.tone().await.unwrap();
        transport.drop_response_once(opcode);
        let _ = service.set_capability(&cap(id), value, false).await;
        let snapshot = service.test_snapshot().await;
        match block {
            Block::Tone => assert!(
                snapshot
                    .state
                    .tone
                    .and_then(|tone| tone.guitar_eq)
                    .is_none(),
                "guitar_eq survived a dropped SetGuitarEq"
            ),
            Block::Global => assert!(snapshot.state.global.is_none()),
            Block::Lamp => assert!(snapshot.state.lamp.is_none()),
            Block::Tools => assert!(snapshot.state.tools.is_none()),
            Block::CloneEq => assert!(snapshot.state.clone_eq.is_none()),
            Block::Mixer => assert!(snapshot.state.mixer.is_none()),
        }
    }
}

#[tokio::test]
async fn preset_select_clears_tone_chain_on_write_error() {
    let (service, transport) = stage3_service().await;
    service.state().await.unwrap();
    service.tone().await.unwrap();
    service.clone_eq().await.unwrap();
    transport.drop_response_once(0x0031);
    let _ = service.preset_select(1, 2).await;
    let snapshot = service.test_snapshot().await;
    assert!(snapshot.state.tone.is_none());
    assert!(snapshot.state.clone_eq.is_none());
    assert!(snapshot.state.tone_set.is_none());
}

#[tokio::test]
async fn preset_select_clears_tone_chain_on_read_back_error() {
    let (service, transport) = stage3_service().await;
    service.state().await.unwrap();
    service.tone().await.unwrap();
    service.clone_eq().await.unwrap();
    // Response 1 is the state() read, 2 is refresh_expected, 3 is the read-back.
    transport.drop_nth_response(0x1031, 3);
    let _ = service.preset_select(1, 2).await;
    let snapshot = service.test_snapshot().await;
    assert!(snapshot.state.tone.is_none());
    assert!(snapshot.state.clone_eq.is_none());
    assert!(snapshot.state.tone_set.is_none());
}

#[tokio::test]
async fn preset_select_clears_tone_chain_on_mismatch() {
    let (service, transport) = stage3_service().await;
    service.state().await.unwrap();
    service.tone().await.unwrap();
    service.clone_eq().await.unwrap();
    transport.ignore_tone_set_writes();
    let error = service.preset_select(1, 2).await.unwrap_err();
    assert!(matches!(error, ServiceError::EffectNotApplied { .. }));
    let snapshot = service.test_snapshot().await;
    assert!(snapshot.state.tone.is_none());
    assert!(snapshot.state.clone_eq.is_none());
    assert!(snapshot.state.tone_set.is_none());
}

#[tokio::test]
async fn preset_select_clears_tone_chain_on_mode_error() {
    let transport = Arc::new(CannedTransport::nexg_se_identity());
    let config = ServiceConfig {
        command_map_toml: include_str!("fixtures/stage2-commands-single-mode.toml"),
        profiles_toml: VERIFIED_PROFILES,
        default_scan_timeout: Duration::from_millis(100),
        db_path: Some(":memory:".into()),
        ..ServiceConfig::embedded()
    };
    let service = Arc::new(Service::new(transport.clone(), config).unwrap());
    service.connect(DeviceSelector::Auto).await.unwrap();
    service.state().await.unwrap();
    service.tone().await.unwrap();
    service.clone_eq().await.unwrap();
    assert!(service.test_snapshot().await.state.tone_set.is_some());
    service
        .test_fail_link_error_on_opcode(0x0023, LinkError::ResponseTimeout)
        .await;
    let error = service.preset_select(1, 2).await.unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Plan(PlanError::Link(LinkError::ResponseTimeout))
    ));
    let snapshot = service.test_snapshot().await;
    assert!(snapshot.state.tone.is_none());
    assert!(snapshot.state.clone_eq.is_none());
    assert!(snapshot.state.tone_set.is_none());
}

#[tokio::test]
async fn preset_select_two_triggers_returns_resync_without_committing() {
    let (service, transport) = stage3_service().await;
    service.state().await.unwrap();
    service.tone().await.unwrap();
    service.clone_eq().await.unwrap();
    // Response 1 is the state() read, 2 is refresh_expected, 3 is its retry, 4 is the re-read.
    transport.disconnect_on_nth_response(0x1031, 2);
    transport.disconnect_on_nth_response(0x1031, 4);
    let error = service.preset_select(1, 2).await.unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "resync"));
    let snapshot = service.test_snapshot().await;
    assert!(snapshot.state.tone.is_none());
    assert!(snapshot.state.clone_eq.is_none());
    assert!(snapshot.state.tone_set.is_none());
}

#[tokio::test(start_paused = true)]
async fn switch_pre_read_error_clears_the_mixer() {
    let (service, transport) = stage3_service_with_timeout(Duration::from_millis(50)).await;
    service.state().await.unwrap();
    assert!(service.test_snapshot().await.state.mixer.is_some());
    transport.drop_response_once(0x1019);
    let error = service
        .set_capability(&cap("mixer.switch"), CapabilityValue::Boolean(true), false)
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "state_missing"));
    assert!(service.test_snapshot().await.state.mixer.is_none());
}

#[tokio::test(start_paused = true)]
async fn switch_timeout_clears_the_mixer() {
    let (service, transport) = stage3_service_with_timeout(Duration::from_millis(50)).await;
    service.state().await.unwrap();
    assert!(service.test_snapshot().await.state.mixer.is_some());
    transport.drop_response_once(0x0019);
    let error = service
        .set_capability(&cap("mixer.switch"), CapabilityValue::Boolean(true), false)
        .await
        .unwrap_err();
    assert_eq!(error.code(), ApiErrorCode::Timeout);
    assert!(service.test_snapshot().await.state.mixer.is_none());
}

#[tokio::test]
async fn switch_mismatch_clears_the_mixer() {
    let (service, transport) = stage3_service().await;
    service.state().await.unwrap();
    assert!(service.test_snapshot().await.state.mixer.is_some());
    transport.set_console_mode_payload(vec![0, 0, 0, 90]);
    // The pre-read pops the last queued payload, the first read-back pops the
    // next one and the second read-back falls back to the stored write.
    transport.queue_console_mode_payload(vec![0, 0, 0, 80]);
    transport.queue_console_mode_payload(vec![0, 0, 0, 90]);
    let error = service
        .set_capability(&cap("mixer.switch"), CapabilityValue::Boolean(true), false)
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "ambiguous_read_back"));
    assert!(service.test_snapshot().await.state.mixer.is_none());
}

#[tokio::test]
async fn switch_expected_mismatch_clears_the_mixer() {
    let (service, transport) = stage3_service().await;
    service.state().await.unwrap();
    assert!(service.test_snapshot().await.state.mixer.is_some());
    transport.set_console_mode_payload(vec![0, 0, 0, 0]);
    // Pre-read plus both read-backs; all three report switch off.
    transport.queue_console_mode_payload(vec![0, 0, 0, 0]);
    transport.queue_console_mode_payload(vec![0, 0, 0, 0]);
    transport.queue_console_mode_payload(vec![0, 0, 0, 0]);
    let error = service
        .set_capability(&cap("mixer.switch"), CapabilityValue::Boolean(true), false)
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        ServiceError::EffectNotApplied {
            details: ApiErrorDetails::Capability {
                expected: CapabilityValue::Boolean(true),
                actual: CapabilityValue::Boolean(false)
            }
        }
    ));
    assert!(service.test_snapshot().await.state.mixer.is_none());
}

#[tokio::test(start_paused = true)]
async fn set_mixer_read_back_old_after_reconnect_clears_the_mixer() {
    let (service, transport) = stage3_service().await;
    transport.ignore_mixer_writes();
    transport.disconnect_on_nth_response(0x1020, 2);
    let error = service
        .set_capability(&cap("mixer.line_out"), CapabilityValue::Integer(51), false)
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::EffectNotApplied { .. }));
    assert!(service.test_snapshot().await.state.mixer.is_none());
}

#[tokio::test(start_paused = true)]
async fn set_mixer_read_back_expected_after_reconnect_clears_the_mixer() {
    let (service, transport) = stage3_service().await;
    transport.disconnect_on_nth_response(0x1020, 2);
    let error = service
        .set_capability(&cap("mixer.line_out"), CapabilityValue::Integer(50), false)
        .await
        .unwrap_err();
    assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "resync"));
    assert!(service.test_snapshot().await.state.mixer.is_none());
}

#[tokio::test(start_paused = true)]
async fn set_mixer_retries_once_with_fresh_state() {
    let (service, transport) = stage3_service().await;
    service.test_emit_link_events(1).await;
    service
        .test_fail_link_error_on_opcode(0x0020, LinkError::NeedsReconnect)
        .await;
    let value = service
        .set_capability(&cap("mixer.line_out"), CapabilityValue::Integer(51), false)
        .await
        .unwrap();
    assert_eq!(value, CapabilityValue::Integer(51));
    assert!(
        transport.response_count(0x1020) >= 2,
        "the mixer was not re-read before the retry"
    );
    assert!(
        transport
            .writes()
            .iter()
            .any(|write| write.bytes.get(4..6) == Some(&[0x00, 0x20])),
        "the retried mixer write is missing"
    );
}

#[tokio::test]
async fn tone_read_modify_write_retries_with_fresh_state() {
    let (service, transport) = stage3_service().await;
    // The first pre-read returns a stale band1; the retry must re-read it.
    let stale = vec![
        1, 0, 0, 10, 0, 5, 0, 8, 0, 7, 0, 6, 0, 5, 0, 4, 0, 3, 0, 2, 0, 1, 0, 0,
    ];
    transport.set_tone_payload(
        0x1011,
        vec![
            1, 0, 0, 10, 0, 9, 0, 8, 0, 7, 0, 6, 0, 5, 0, 4, 0, 3, 0, 2, 0, 1, 0, 0,
        ],
    );
    transport.queue_tone_payload(0x1011, stale);
    service
        .test_fail_link_error_on_opcode(0x0011, LinkError::NeedsReconnect)
        .await;
    let value = service
        .set_capability(
            &cap("tone.eq.guitar.band0"),
            CapabilityValue::Integer(10),
            false,
        )
        .await
        .unwrap();
    assert_eq!(value, CapabilityValue::Integer(10));
    assert!(
        transport.response_count(0x1011) >= 2,
        "the tone block was not re-read before the retry"
    );
    let write = transport
        .writes()
        .into_iter()
        .rfind(|write| write.bytes.get(4..6) == Some(&[0x00, 0x11]))
        .expect("SetGuitarEq write");
    assert_eq!(write.bytes[8..10], [0x00, 0x0a], "band0");
    assert_eq!(
        write.bytes[10..12],
        [0x00, 0x09],
        "band1 from the fresh pre-read"
    );
}

#[tokio::test]
async fn tone_read_modify_write_second_failure_returns() {
    let (service, _transport) = stage3_service().await;
    service
        .test_fail_link_error_on_opcode(0x0011, LinkError::NeedsReconnect)
        .await;
    service
        .test_fail_link_error_on_opcode(0x0011, LinkError::NeedsReconnect)
        .await;
    let error = service
        .set_capability(
            &cap("tone.eq.guitar.band0"),
            CapabilityValue::Integer(10),
            false,
        )
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Plan(PlanError::Link(LinkError::NeedsReconnect))
    ));
    assert!(service.test_snapshot().await.state.tone.is_none());
}

#[tokio::test(start_paused = true)]
async fn preset_select_mode_reconnect_rereads_active_and_tone_set() {
    let transport = Arc::new(CannedTransport::nexg_se_identity());
    let config = ServiceConfig {
        command_map_toml: include_str!("fixtures/stage2-commands-single-mode.toml"),
        profiles_toml: VERIFIED_PROFILES,
        default_scan_timeout: Duration::from_millis(100),
        db_path: Some(":memory:".into()),
        ..ServiceConfig::embedded()
    };
    let service = Arc::new(Service::new(transport.clone(), config).unwrap());
    service.connect(DeviceSelector::Auto).await.unwrap();
    let second = vec![0, 1, 3, 4, 5];
    transport.set_tone_set_payload_after_reads(1, second.clone());
    transport.disconnect_after_write(0x0023);
    let selected = service.preset_select(1, 2).await.unwrap();
    assert_eq!(selected.bank, 1);
    let set_tone_set = transport
        .writes()
        .into_iter()
        .rfind(|write| write.bytes.get(4..6) == Some(&[0x00, 0x31]))
        .expect("SetToneSet write");
    assert_eq!(set_tone_set.bytes[6], 1, "bank byte");
    assert_eq!(set_tone_set.bytes[7], 1, "preset0 from the re-read");
    assert_eq!(set_tone_set.bytes[8], 2, "preset1 is the requested preset");
    assert_eq!(set_tone_set.bytes[9], 4, "preset2 from the re-read");
    assert_eq!(set_tone_set.bytes[10], 5, "preset3 from the re-read");
}

#[tokio::test(start_paused = true)]
async fn preset_select_no_mode_reconnect_rereads_tone_set() {
    let (service, transport) = stage3_service().await;
    let second = vec![0, 1, 3, 4, 5];
    transport.set_tone_set_payload_after_reads(1, second.clone());
    transport.disconnect_on_nth_response(0x1031, 1);
    service.preset_select(1, 2).await.unwrap();
    let set_tone_set = transport
        .writes()
        .into_iter()
        .rfind(|write| write.bytes.get(4..6) == Some(&[0x00, 0x31]))
        .expect("SetToneSet write");
    assert_eq!(set_tone_set.bytes[7], 1, "preset0 from the re-read");
    assert_eq!(set_tone_set.bytes[8], 2, "preset1 is the requested preset");
    assert_eq!(set_tone_set.bytes[9], 4, "preset2 from the re-read");
    assert_eq!(set_tone_set.bytes[10], 5, "preset3 from the re-read");
}

#[tokio::test(start_paused = true)]
async fn quarantine_waits_and_retries_once() {
    let (service, transport) = stage3_service().await;
    service.state().await.unwrap();
    assert!(service.test_snapshot().await.state.lamp.is_some());
    transport.drop_response_once(0x1021);
    let error = service
        .get("settings.global", None, None)
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Plan(PlanError::Link(LinkError::ResponseTimeout))
    ));
    service
        .test_fail_link_error_on_opcode(
            0x0022,
            LinkError::Quarantined {
                until: tokio::time::Instant::now() + Duration::from_secs(1),
            },
        )
        .await;
    let error = service
        .set_capability(&cap("lamp.red"), CapabilityValue::Integer(254), false)
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Plan(PlanError::Link(LinkError::Quarantined { .. }))
    ));
    let snapshot = service.test_snapshot().await;
    assert!(snapshot.state.lamp.is_none());
    assert!(
        transport.response_count(0x1022) >= 2,
        "the lamp was not re-read before the retry"
    );
}

#[tokio::test]
async fn library_list_works_without_a_guitar() {
    let (service, _transport) = service_with_memory_library().await;
    let (presets, total) = service.library_list(0, 50).await.unwrap();
    assert!(presets.is_empty());
    assert_eq!(total, 0);
}

#[tokio::test]
async fn library_list_rejects_a_bad_limit() {
    let (service, _transport) = service_with_memory_library().await;
    for limit in [0, 501] {
        let error = service.library_list(0, limit).await.unwrap_err();
        assert!(matches!(
            error,
            ServiceError::Library { reason, .. } if reason == "library.invalid_value"
        ));
    }
}

#[tokio::test]
async fn library_delete_requires_confirmation() {
    let (service, _transport) = service_with_memory_library().await;
    let error = service.library_delete("id", false).await.unwrap_err();
    assert!(matches!(error, ServiceError::ConfirmationRequired));
}

#[tokio::test]
async fn library_crud_round_trips_through_the_service() {
    let (service, _transport) = service_with_memory_library().await;
    let id = service
        .test_insert_library_preset("Solo", complete_tone())
        .await
        .unwrap();
    let (presets, total) = service.library_list(0, 50).await.unwrap();
    assert_eq!(total, 1);
    assert_eq!(presets[0].name, "Solo");
    let renamed = service.library_rename(&id, "Lead").await.unwrap();
    assert_eq!(renamed.name, "Lead");
    let copied = service.library_copy(&id).await.unwrap();
    assert_eq!(copied.name, "Lead 2");
    service.library_delete(&copied.id, true).await.unwrap();
    let loaded = service.library_get(&id).await.unwrap();
    assert_eq!(loaded.name, "Lead");
    service.library_delete(&id, true).await.unwrap();
    assert!(matches!(
        service.library_get(&id).await.unwrap_err(),
        ServiceError::Library { reason, .. } if reason == "library.not_found"
    ));
}

#[tokio::test]
async fn pull_copies_the_active_slot() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    transport.set_tone_name(1, 0, "Solo");
    let pulled = service.preset_pull(1, 0).await.unwrap();
    assert_eq!(pulled.name, "Solo");
    assert_eq!(pulled.source.as_ref().unwrap().bank, 1);
    assert_eq!(pulled.source.as_ref().unwrap().preset, 0);
    assert_eq!(pulled.captured_at.as_ref().unwrap().len(), 20);
    assert!(pulled.tone.guitar_eq.is_some());
    assert!(pulled.tone.comp.is_some());
    assert!(pulled.tone.reverb.is_some());
    assert!(
        transport
            .writes()
            .iter()
            .any(|write| write.bytes.get(4..6) == Some(&[0x00, 0x31]))
    );
    assert!(
        !transport
            .writes()
            .iter()
            .any(|write| write.bytes.get(4..6) == Some(&[0x00, 0x32]))
    );
    let (_, total) = service.library_list(0, 50).await.unwrap();
    assert_eq!(total, 1);
}

#[tokio::test]
async fn pull_leaves_the_guitar_on_the_pulled_slot() {
    let (service, _transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    service.preset_pull(1, 0).await.unwrap();
    let state = service.state().await.unwrap().state;
    let tone_set = state.tone_set.unwrap();
    assert_eq!(tone_set.bank, 1);
    assert_eq!(tone_set.presets[1], 0);
}

#[tokio::test]
async fn pull_rejects_an_incomplete_tone() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    transport.drop_response_once(0x1012);
    let error = service.preset_pull(1, 0).await.unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Library { reason, .. } if reason == "library.incomplete_tone"
    ));
    let (_, total) = service.library_list(0, 50).await.unwrap();
    assert_eq!(total, 0);
}

#[tokio::test]
async fn pull_rejects_a_preset_change_before_the_tone_read() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    transport.set_tone_set_payload_after_reads(2, vec![1, 0, 0, 2, 0]);
    let error = service.preset_pull(1, 0).await.unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Library { reason, .. } if reason == "library.preset_changed"
    ));
    let (_, total) = service.library_list(0, 50).await.unwrap();
    assert_eq!(total, 0);
}

#[tokio::test]
async fn pull_rejects_a_preset_change_after_the_tone_read() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    transport.set_tone_set_payload_after_reads(3, vec![1, 0, 0, 2, 0]);
    let error = service.preset_pull(1, 0).await.unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Library { reason, .. } if reason == "library.preset_changed"
    ));
    let (_, total) = service.library_list(0, 50).await.unwrap();
    assert_eq!(total, 0);
}

#[tokio::test]
async fn pull_falls_back_when_the_slot_name_is_not_ascii() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    // The decoder trims spaces, so a non-ASCII name is the stable invalid case.
    transport.set_tone_name(1, 0, "Пресет");
    let pulled = service.preset_pull(1, 0).await.unwrap();
    assert_eq!(pulled.name, "1:0");
}

#[tokio::test]
async fn pull_without_a_session_is_not_connected() {
    let (service, _transport) = service_with_memory_library().await;
    assert!(matches!(
        service.preset_pull(1, 0).await.unwrap_err(),
        ServiceError::NotConnected
    ));
}

#[tokio::test]
async fn pull_without_hardware_verification_is_unavailable() {
    let (service, _transport) = nexg_se_service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let error = service.preset_pull(1, 0).await.unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Unavailable(reason) if reason == "hardware_verified"
    ));
}

#[tokio::test]
async fn a_second_pull_fails_fast_with_transfer_in_progress() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    transport.set_response_delay(Duration::from_millis(50));
    let first = tokio::spawn({
        let service = service.clone();
        async move { service.preset_pull(1, 0).await }
    });
    tokio::time::sleep(Duration::from_millis(10)).await;
    let second = service.preset_pull(1, 0).await.unwrap_err();
    assert!(matches!(
        second,
        ServiceError::Library { reason, .. } if reason == "library.transfer_in_progress"
    ));
    first.await.unwrap().unwrap();
}

#[tokio::test]
async fn the_transfer_guard_is_released_after_a_pull() {
    let (service, _transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    service.preset_pull(1, 0).await.unwrap();
    service.preset_pull(1, 0).await.unwrap();
}

#[tokio::test]
async fn the_transfer_guard_is_released_after_a_failed_pull() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    transport.drop_response_once(0x1012);
    let error = service.preset_pull(1, 0).await.unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Library { reason, .. } if reason == "library.incomplete_tone"
    ));
    service.preset_pull(1, 0).await.unwrap();
}

#[tokio::test]
async fn broken_database_degrades_only_the_library() {
    let transport = Arc::new(CannedTransport::nexg2());
    let config = ServiceConfig {
        command_map_toml: TEST_COMMANDS,
        profiles_toml: VERIFIED_PROFILES,
        db_path: Some(format!("/proc/enya-panel-{}.sqlite3", std::process::id()).into()),
        ..ServiceConfig::mock()
    };
    let service = Arc::new(Service::new(transport, config).unwrap());
    assert!(!service.status().connected);
    let error = service.library_list(0, 50).await.unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Library { reason, .. } if reason == "library.unavailable"
    ));
}

#[tokio::test]
async fn locked_database_degrades_only_the_library() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.sqlite3");
    let _first = Service::new(
        Arc::new(CannedTransport::nexg2()),
        ServiceConfig {
            db_path: Some(path.clone()),
            ..ServiceConfig::mock()
        },
    )
    .unwrap();
    let service = Arc::new(
        Service::new(
            Arc::new(CannedTransport::nexg2()),
            ServiceConfig {
                db_path: Some(path),
                ..ServiceConfig::mock()
            },
        )
        .unwrap(),
    );
    service.connect(DeviceSelector::Auto).await.unwrap();
    assert!(service.tone().await.unwrap().tone.comp.is_some());
    let error = service.library_list(0, 50).await.unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Library { reason, .. } if reason == "library.locked"
    ));
}

#[tokio::test]
async fn newer_schema_degrades_only_the_library() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.sqlite3");
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.pragma_update(None, "user_version", 999).unwrap();
    }
    let service = Arc::new(
        Service::new(
            Arc::new(CannedTransport::nexg2()),
            ServiceConfig {
                db_path: Some(path),
                ..ServiceConfig::mock()
            },
        )
        .unwrap(),
    );
    service.connect(DeviceSelector::Auto).await.unwrap();
    assert!(service.tone().await.unwrap().tone.comp.is_some());
    let error = service.library_list(0, 50).await.unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Library { reason, .. } if reason == "library.newer_schema"
    ));
}

#[tokio::test]
async fn push_writes_all_blocks_and_renames_the_slot() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let pulled = service.preset_pull(1, 0).await.unwrap();
    let result = service.preset_push(&pulled.id, 1, 2, true).await.unwrap();
    assert_eq!(result.bank, 1);
    assert_eq!(result.preset, 2);
    assert_eq!(result.name, pulled.name);
    assert!(result.tone.comp.is_some());
    for opcode in [
        0x0011, 0x0012, 0x0013, 0x0014, 0x0015, 0x0016, 0x0017, 0x0018, 0x0025, 0x0026, 0x0027,
    ] {
        assert!(
            transport
                .writes()
                .iter()
                .any(|write| write.bytes.get(4..6) == Some(&[0x00, opcode])),
            "missing write for {opcode:#06x}"
        );
    }
    assert!(
        transport
            .writes()
            .iter()
            .any(|write| write.bytes.get(4..6) == Some(&[0x00, 0x32]))
    );
}

#[tokio::test]
async fn preset_push_checks_tone_set_after_last_block_before_rename() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let id = service
        .test_insert_library_preset("Solo", complete_tone())
        .await
        .unwrap();
    transport.set_tone_set_payload_after_reads(14, vec![1, 0, 0, 2, 0]);
    let error = service.preset_push(&id, 1, 2, true).await.unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Library { reason, .. } if reason == "library.preset_changed"
    ));
    assert!(
        !transport
            .writes()
            .iter()
            .any(|write| write.bytes.get(4..6) == Some(&[0x00, 0x32])),
        "no name write after the preset changed"
    );
}

#[tokio::test]
async fn preset_push_checks_tone_set_after_select_before_first_block() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let id = service
        .test_insert_library_preset("Solo", complete_tone())
        .await
        .unwrap();
    transport.set_tone_set_payload_after_reads(2, vec![1, 0, 0, 2, 0]);
    let error = service.preset_push(&id, 1, 2, true).await.unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Library { reason, .. } if reason == "library.preset_changed"
    ));
    let wrote_block = transport.writes().iter().any(|write| {
        let Some(opcode) = write.bytes.get(4..6) else {
            return false;
        };
        opcode[0] == 0x00 && matches!(opcode[1], 0x11..=0x18 | 0x25..=0x27)
    });
    assert!(
        !wrote_block,
        "no block write after the post-select check failed"
    );
    let snapshot = service.test_snapshot().await;
    assert!(snapshot.state.tone.is_none());
    assert!(snapshot.state.tone_set.is_none());
}

#[tokio::test]
async fn preset_push_populates_state_tone_and_tone_set() {
    let (service, _transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let pulled = service.preset_pull(1, 0).await.unwrap();
    let result = service.preset_push(&pulled.id, 1, 2, true).await.unwrap();
    let snapshot = service.test_snapshot().await;
    let tone = snapshot.state.tone.expect("state.tone after a push");
    assert_eq!(tone, result.tone, "state.tone equals the read-back");
    let tone_set = snapshot
        .state
        .tone_set
        .expect("state.tone_set after a push");
    assert_eq!(tone_set.bank, 1);
    assert_eq!(tone_set.presets[1], 2);
}

#[tokio::test]
async fn preset_push_partial_error_state_includes_written_block() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let mut tone = complete_tone();
    tone.comp = Some(enya_core::CompState {
        switch: 1,
        attack: 30,
        release: 20,
        level: 30,
        ratio: 5,
        threshold: 40,
    });
    let id = service
        .test_insert_library_preset("Solo", tone)
        .await
        .unwrap();
    transport.ignore_write_once(0x0012);
    let error = service.preset_push(&id, 1, 2, true).await.unwrap_err();
    assert!(matches!(
        error,
        ServiceError::EffectNotApplied {
            details: ApiErrorDetails::ToneBlock { block, reason }
        } if block == "comp" && reason == "mismatch"
    ));
    let snapshot = service.test_snapshot().await;
    let state_tone = snapshot
        .state
        .tone
        .expect("written blocks are cached on failure");
    assert_eq!(
        state_tone.comp,
        Some(enya_core::CompState {
            switch: 0,
            attack: 10,
            release: 10,
            level: 50,
            ratio: 5,
            threshold: 50,
        }),
        "state.tone.comp is the read-back, not the target"
    );
    assert!(state_tone.guitar_eq.is_some());
    assert!(state_tone.voice_eq.is_some());
    assert!(state_tone.bt_eq.is_some());
    assert!(state_tone.voice_reverb.is_some());
    assert!(state_tone.dist.is_none());
    assert!(state_tone.octave.is_none());
    assert!(state_tone.fx.is_none());
    assert!(state_tone.dry.is_none());
    assert!(state_tone.delay.is_none());
    assert!(state_tone.reverb.is_none());
    let tone_set = snapshot.state.tone_set.expect("last observed set");
    assert_eq!(tone_set.bank, 1);
    assert_eq!(tone_set.presets[1], 2);
}

#[tokio::test]
async fn push_reports_a_rename_failure_after_the_tone_is_written() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let id = service
        .test_insert_library_preset("Solo", complete_tone())
        .await
        .unwrap();
    transport.ignore_write_once(0x0032);
    let error = service.preset_push(&id, 1, 2, true).await.unwrap_err();
    assert!(matches!(
        error,
        ServiceError::EffectNotApplied {
            details: ApiErrorDetails::ToneName { expected, actual }
        } if expected.name == "Solo" && actual.name != "Solo"
    ));
    assert!(
        transport
            .writes()
            .iter()
            .any(|write| write.bytes.get(4..6) == Some(&[0x00, 0x11])),
        "the tone blocks were written before the rename failed"
    );
}

#[tokio::test]
async fn push_normalizes_a_dead_session_on_the_select_write() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let id = service
        .test_insert_library_preset("Solo", complete_tone())
        .await
        .unwrap();
    transport.fail_next_write_with(BleError::DeviceNotFound(DeviceId(NEXG2_DEVICE_ID.into())));
    let error = service.preset_push(&id, 1, 2, true).await.unwrap_err();
    assert!(matches!(error, ServiceError::NotConnected));
    assert!(!service.status().connected);
}

#[tokio::test]
async fn push_requires_confirmation() {
    let (service, _transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let pulled = service.preset_pull(1, 0).await.unwrap();
    assert!(matches!(
        service
            .preset_push(&pulled.id, 1, 2, false)
            .await
            .unwrap_err(),
        ServiceError::ConfirmationRequired
    ));
}

#[tokio::test]
async fn push_without_a_session_is_not_connected() {
    let (service, _transport) = service_with_memory_library().await;
    let id = service
        .test_insert_library_preset("Solo", complete_tone())
        .await
        .unwrap();
    assert!(matches!(
        service.preset_push(&id, 1, 2, true).await.unwrap_err(),
        ServiceError::NotConnected
    ));
}

#[tokio::test]
async fn push_without_hardware_verification_is_unavailable() {
    let (service, _transport) = nexg_se_service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let id = service
        .test_insert_library_preset("Solo", complete_tone())
        .await
        .unwrap();
    assert!(matches!(
        service.preset_push(&id, 1, 2, true).await.unwrap_err(),
        ServiceError::Unavailable(reason) if reason == "hardware_verified"
    ));
}

#[tokio::test]
async fn insert_rejects_an_incomplete_record_before_a_push_can_start() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let before = transport.writes().len();
    let mut tone = complete_tone();
    tone.comp = None;
    let error = service
        .test_insert_library_preset("Solo", tone)
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Library { reason, .. } if reason == "library.incomplete_tone"
    ));
    assert_eq!(transport.writes().len(), before);
}

#[tokio::test]
async fn push_rejects_an_invalid_fx_kind_before_writing() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let before = transport.writes().len();
    let mut tone = complete_tone();
    tone.fx.as_mut().unwrap().kind = 7;
    let id = service
        .test_insert_library_preset("Solo", tone)
        .await
        .unwrap();
    let error = service.preset_push(&id, 1, 2, true).await.unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Library { reason, .. } if reason == "library.invalid_value"
    ));
    assert_eq!(transport.writes().len(), before);
}

#[tokio::test]
async fn push_rejects_an_out_of_range_value_before_writing() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let before = transport.writes().len();
    let mut tone = complete_tone();
    tone.dist.as_mut().unwrap().gain = 999;
    let id = service
        .test_insert_library_preset("Solo", tone)
        .await
        .unwrap();
    let error = service.preset_push(&id, 1, 2, true).await.unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Library { reason, .. } if reason == "library.invalid_value"
    ));
    assert_eq!(transport.writes().len(), before);
}

#[tokio::test]
async fn push_rejects_an_unverified_tone_command_before_writing() {
    let transport = Arc::new(CannedTransport::nexg2());
    let config = ServiceConfig {
        command_map_toml: include_str!("fixtures/stage3-commands-unverified-comp.toml"),
        profiles_toml: VERIFIED_PROFILES,
        db_path: Some(":memory:".into()),
        ..ServiceConfig::mock()
    };
    let service = Arc::new(Service::new(transport.clone(), config).unwrap());
    service.connect(DeviceSelector::Auto).await.unwrap();
    let before = transport.writes().len();
    let id = service
        .test_insert_library_preset("Solo", complete_tone())
        .await
        .unwrap();
    let error = service.preset_push(&id, 1, 2, true).await.unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Unavailable(reason) if reason == "effect_verified"
    ));
    assert_eq!(transport.writes().len(), before);
}

#[tokio::test]
async fn push_reports_the_block_that_did_not_stick() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let mut tone = complete_tone();
    tone.comp = Some(enya_core::CompState {
        switch: 1,
        attack: 10,
        release: 20,
        level: 30,
        ratio: 5,
        threshold: 40,
    });
    let original = tone;
    let id = service
        .test_insert_library_preset("Solo", tone)
        .await
        .unwrap();
    // The ignored write is acknowledged but does not update the stored payload.
    transport.ignore_write_once(0x0012);
    let error = service.preset_push(&id, 1, 2, true).await.unwrap_err();
    assert!(matches!(
        error,
        ServiceError::EffectNotApplied {
            details: ApiErrorDetails::ToneBlock { block, reason }
        } if block == "comp" && reason == "mismatch"
    ));
    assert_eq!(
        service.library_get(&id).await.unwrap().tone,
        original,
        "a failed push must not change the local record"
    );
}

#[tokio::test]
async fn push_reports_an_ambiguous_read_back_with_the_block() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let id = service
        .test_insert_library_preset("Solo", complete_tone())
        .await
        .unwrap();
    transport.queue_tone_payload(0x1012, vec![0, 0, 0, 1, 0, 2, 0, 3, 0, 4, 0, 5]);
    transport.queue_tone_payload(0x1012, vec![0, 0, 0, 1, 0, 2, 0, 3, 0, 4, 0, 6]);
    let error = service.preset_push(&id, 1, 2, true).await.unwrap_err();
    assert!(matches!(
        error,
        ServiceError::EffectNotApplied {
            details: ApiErrorDetails::ToneBlock { block, reason }
        } if block == "comp" && reason == "read_back_failed"
    ));
}

#[tokio::test]
async fn push_reports_a_read_back_failure_with_the_block() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let id = service
        .test_insert_library_preset("Solo", complete_tone())
        .await
        .unwrap();
    let next = transport.response_count(0x1012) + 2;
    transport.drop_nth_response(0x1012, next);
    let error = service.preset_push(&id, 1, 2, true).await.unwrap_err();
    assert!(matches!(
        error,
        ServiceError::EffectNotApplied {
            details: ApiErrorDetails::ToneBlock { block, reason }
        } if block == "comp" && reason == "read_back_failed"
    ));
}

#[tokio::test]
async fn push_uses_the_target_type_for_read_only_blocks() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    transport.set_tone_payload(0x1011, eq_payload(1, 3, [9; 10], 60));
    let mut tone = complete_tone_with_eq_kind(7);
    tone.guitar_eq.as_mut().unwrap().switch = 1;
    let id = service
        .test_insert_library_preset("Solo", tone)
        .await
        .unwrap();
    service.preset_push(&id, 1, 2, true).await.unwrap();
    let write = transport
        .writes()
        .into_iter()
        .find(|write| write.bytes.get(4..6) == Some(&[0x00, 0x11]))
        .expect("set_guitar_eq write");
    assert_eq!(write.bytes[7], 3, "target type");
}

#[tokio::test]
async fn push_uses_the_snapshot_kind_for_delay_reverb_and_fx() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let mut tone = complete_tone();
    tone.fx.as_mut().unwrap().switch = 1;
    tone.fx.as_mut().unwrap().kind = 3;
    tone.fx.as_mut().unwrap().rate = 75;
    tone.fx.as_mut().unwrap().depth = 13;
    tone.delay.as_mut().unwrap().switch = 1;
    tone.delay.as_mut().unwrap().kind = 1;
    tone.reverb.as_mut().unwrap().switch = 1;
    tone.reverb.as_mut().unwrap().kind = 1;
    let id = service
        .test_insert_library_preset("Solo", tone)
        .await
        .unwrap();
    service.preset_push(&id, 1, 2, true).await.unwrap();
    let fx_writes: Vec<_> = transport
        .writes()
        .into_iter()
        .filter(|write| write.bytes.get(4..6) == Some(&[0x00, 0x15]))
        .collect();
    assert_eq!(fx_writes.len(), 2, "type write then payload write");
    assert_eq!(fx_writes[0].bytes[7], 3, "fx kind");
    assert_eq!(
        u16::from_be_bytes([fx_writes[0].bytes[14], fx_writes[0].bytes[15]]),
        0,
        "the type write zeroes the value slots"
    );
    assert_eq!(
        u16::from_be_bytes([fx_writes[1].bytes[10], fx_writes[1].bytes[11]]),
        75,
        "rate from the snapshot"
    );
    assert_eq!(
        u16::from_be_bytes([fx_writes[1].bytes[12], fx_writes[1].bytes[13]]),
        13,
        "depth from the snapshot"
    );
    assert_eq!(
        u16::from_be_bytes([fx_writes[1].bytes[14], fx_writes[1].bytes[15]]),
        0,
        "mix from the snapshot"
    );
    let delay = transport
        .writes()
        .into_iter()
        .find(|write| write.bytes.get(4..6) == Some(&[0x00, 0x17]))
        .expect("set_delay write");
    assert_eq!(delay.bytes[7], 1, "delay kind");
    let reverb = transport
        .writes()
        .into_iter()
        .find(|write| write.bytes.get(4..6) == Some(&[0x00, 0x18]))
        .expect("set_reverb write");
    assert_eq!(reverb.bytes[7], 1, "reverb kind");
}

#[tokio::test]
async fn push_writes_only_the_applicable_fx_fields_for_kinds_zero_to_two() {
    for kind in 0..=2u8 {
        let (service, transport) = service_with_memory_library().await;
        service.connect(DeviceSelector::Auto).await.unwrap();
        let mut tone = complete_tone();
        {
            let fx = tone.fx.as_mut().unwrap();
            fx.switch = 1;
            fx.kind = kind;
            fx.pre_delay = 11;
            fx.level = 12;
            fx.depth = 14;
            fx.rate = 13;
            fx.range = 15;
            fx.mix = 16;
        }
        let id = service
            .test_insert_library_preset("Solo", tone)
            .await
            .unwrap();
        service.preset_push(&id, 1, 2, true).await.unwrap();
        let writes: Vec<_> = transport
            .writes()
            .into_iter()
            .filter(|write| write.bytes.get(4..6) == Some(&[0x00, 0x15]))
            .collect();
        assert_eq!(
            writes.len(),
            2,
            "kind {kind}: type write then payload write"
        );
        let payload = &writes[1].bytes;
        let word = |offset: usize| u16::from_be_bytes([payload[offset], payload[offset + 1]]);
        assert_eq!(payload[7], kind, "fx kind");
        match kind {
            0 => {
                assert_eq!(word(8), 11, "pre_delay");
                assert_eq!(word(10), 12, "level");
                assert_eq!(word(12), 14, "depth");
                assert_eq!(word(14), 13, "rate");
            }
            1 | 2 => {
                // Types 1 and 2 take the 8-byte form; the device echoes ten
                // bytes but the trailing slot is not part of the write.
                assert_eq!(payload.len(), 15, "8-byte fx payload");
                assert_eq!(word(8), 14, "depth");
                assert_eq!(word(10), 13, "rate");
            }
            _ => unreachable!(),
        }
    }
}

#[tokio::test]
async fn push_accepts_a_disabled_block_with_different_values() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let mut tone = complete_tone();
    tone.comp.as_mut().unwrap().switch = 0;
    let id = service
        .test_insert_library_preset("Solo", tone)
        .await
        .unwrap();
    let disabled = vec![0, 0, 0, 99, 0, 99, 0, 99, 0, 99, 0, 99];
    transport.queue_tone_payload(0x1012, disabled.clone());
    transport.queue_tone_payload(0x1012, disabled);
    service.preset_push(&id, 1, 2, true).await.unwrap();
}

#[tokio::test]
async fn push_aborts_when_the_preset_changes_before_a_block() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let id = service
        .test_insert_library_preset("Solo", complete_tone())
        .await
        .unwrap();
    transport.set_tone_set_payload_after_reads(3, vec![1, 0, 0, 2, 0]);
    let error = service.preset_push(&id, 1, 2, true).await.unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Library { reason, .. } if reason == "library.preset_changed"
    ));
    assert!(
        !transport
            .writes()
            .iter()
            .any(|write| write.bytes.get(4..6) == Some(&[0x00, 0x12])),
        "no comp write after the preset changed"
    );
}

#[tokio::test]
async fn push_aborts_before_rename_when_the_preset_changes() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let id = service
        .test_insert_library_preset("Solo", complete_tone())
        .await
        .unwrap();
    transport.set_tone_set_payload_after_reads(14, vec![1, 0, 0, 2, 0]);
    let error = service.preset_push(&id, 1, 2, true).await.unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Library { reason, .. } if reason == "library.preset_changed"
    ));
    assert!(
        !transport
            .writes()
            .iter()
            .any(|write| write.bytes.get(4..6) == Some(&[0x00, 0x32])),
        "no name write after the preset changed"
    );
}

#[tokio::test]
async fn concurrent_rename_and_delete_do_not_corrupt_a_push() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let id = service
        .test_insert_library_preset("Solo", complete_tone())
        .await
        .unwrap();
    let other = service
        .test_insert_library_preset("Other", complete_tone())
        .await
        .unwrap();
    transport.set_response_delay(Duration::from_millis(10));
    let push = tokio::spawn({
        let service = service.clone();
        let id = id.clone();
        async move { service.preset_push(&id, 1, 2, true).await }
    });
    tokio::time::sleep(Duration::from_millis(5)).await;
    service.library_rename(&id, "Lead").await.unwrap();
    service.library_delete(&other, true).await.unwrap();
    push.await.unwrap().unwrap();
    let loaded = service.library_get(&id).await.unwrap();
    assert_eq!(loaded.name, "Lead");
}

#[tokio::test]
async fn a_second_push_fails_fast_with_transfer_in_progress() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let id = service
        .test_insert_library_preset("Solo", complete_tone())
        .await
        .unwrap();
    transport.set_response_delay(Duration::from_millis(50));
    let first = tokio::spawn({
        let service = service.clone();
        let id = id.clone();
        async move { service.preset_push(&id, 1, 2, true).await }
    });
    tokio::time::sleep(Duration::from_millis(10)).await;
    let second = service.preset_push(&id, 1, 2, true).await.unwrap_err();
    assert!(matches!(
        second,
        ServiceError::Library { reason, .. } if reason == "library.transfer_in_progress"
    ));
    first.await.unwrap().unwrap();
}

#[tokio::test]
async fn pull_during_push_fails_fast_with_transfer_in_progress() {
    let (service, transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let id = service
        .test_insert_library_preset("Solo", complete_tone())
        .await
        .unwrap();
    transport.set_response_delay(Duration::from_millis(50));
    let first = tokio::spawn({
        let service = service.clone();
        let id = id.clone();
        async move { service.preset_push(&id, 1, 2, true).await }
    });
    tokio::time::sleep(Duration::from_millis(10)).await;
    let second = service.preset_pull(1, 0).await.unwrap_err();
    assert!(matches!(
        second,
        ServiceError::Library { reason, .. } if reason == "library.transfer_in_progress"
    ));
    first.await.unwrap().unwrap();
}

#[tokio::test]
async fn pull_and_push_do_not_deadlock() {
    let (service, _transport) = service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let pulled = tokio::time::timeout(Duration::from_secs(5), async {
        let pulled = service.preset_pull(1, 0).await.unwrap();
        service.preset_push(&pulled.id, 1, 2, true).await.unwrap();
    })
    .await;
    assert!(pulled.is_ok());
}

fn complete_tone_with_eq_kind(kind: u8) -> ToneState {
    let mut tone = complete_tone();
    tone.guitar_eq.as_mut().unwrap().kind = kind;
    tone
}

fn eq_payload(switch: u8, kind: u8, bands: [u16; 10], level: u16) -> Vec<u8> {
    let mut payload = Vec::with_capacity(24);
    payload.push(switch);
    payload.push(kind);
    for band in bands {
        payload.extend_from_slice(&band.to_be_bytes());
    }
    payload.extend_from_slice(&level.to_be_bytes());
    payload
}

#[tokio::test]
async fn library_capabilities_defaults_to_nexg2_without_a_guitar() {
    let (service, _transport) = service_with_memory_library().await;
    let info = service.library_capabilities(None).await.unwrap();
    assert_eq!(info.profile_id.0, "nexg2/0");
    assert_eq!(info.profile_source, ProfileSource::Default);
    assert!(
        info.capabilities
            .iter()
            .any(|view| view.capability.id.0 == "tone.eq.guitar")
    );
    assert_eq!(info.neutral_tone.dry.unwrap().level, 100);
    assert_eq!(info.neutral_tone.guitar_eq.unwrap().bands, [12; 10]);
    assert!(info.capabilities.iter().all(|view| {
        let id = view.capability.id.0.as_str();
        id.starts_with("tone.")
    }));
    assert!(
        info.capabilities
            .iter()
            .all(|view| !view.capability.id.0.starts_with("tone.eq.clone"))
    );
    assert!(
        info.capabilities
            .iter()
            .any(|view| view.capability.id.0 == "tone.eq.voice_reverb")
    );
    assert!(
        info.capabilities
            .iter()
            .any(|view| view.capability.id.0 == "tone.eq.voice_reverb.level")
    );
    assert!(
        info.capabilities
            .iter()
            .any(|view| view.capability.id.0 == "tone.effects.reverb")
    );
    assert!(
        info.capabilities
            .iter()
            .any(|view| view.capability.id.0 == "tone.eq.guitar.band0")
    );
}

#[tokio::test]
async fn library_capabilities_uses_the_record_profile() {
    let (service, _transport) = service_with_memory_library().await;
    let id = service
        .test_insert_library_preset_with_source(
            "Solo",
            complete_tone(),
            Some(LibrarySource {
                device_id: "dev".into(),
                device_name: Some("NEXG2 System".into()),
                bank: 1,
                preset: 0,
            }),
        )
        .await
        .unwrap();
    let info = service.library_capabilities(Some(&id)).await.unwrap();
    assert_eq!(info.profile_source, ProfileSource::Record);
    assert_eq!(info.profile_id.0, "nexg2/0");
}

#[tokio::test]
async fn library_capabilities_falls_back_for_an_unknown_source_name() {
    let (service, _transport) = service_with_memory_library().await;
    let id = service
        .test_insert_library_preset_with_source(
            "Solo",
            complete_tone(),
            Some(LibrarySource {
                device_id: "dev".into(),
                device_name: Some("ENYA_NEXG_SE".into()),
                bank: 1,
                preset: 0,
            }),
        )
        .await
        .unwrap();
    let info = service.library_capabilities(Some(&id)).await.unwrap();
    assert_eq!(info.profile_source, ProfileSource::Fallback);
}

#[tokio::test]
async fn library_capabilities_rejects_a_missing_record() {
    let (service, _transport) = service_with_memory_library().await;
    let error = service
        .library_capabilities(Some("missing"))
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Library { reason, .. } if reason == "library.not_found"
    ));
}

#[tokio::test]
async fn neutral_tone_is_audible_and_complete() {
    let (service, _transport) = service_with_memory_library().await;
    let info = service.library_capabilities(None).await.unwrap();
    let tone = info.neutral_tone;
    assert_eq!(tone.dry.as_ref().unwrap().level, 100);
    assert_eq!(tone.guitar_eq.as_ref().unwrap().level, 60);
    assert_eq!(tone.guitar_eq.as_ref().unwrap().bands, [12; 10]);
    assert_eq!(tone.guitar_eq.as_ref().unwrap().kind, 0);
    assert_eq!(tone.voice_eq.as_ref().unwrap().kind, 0);
    assert_eq!(tone.voice_eq.as_ref().unwrap().bands, [12; 10]);
    assert_eq!(tone.voice_eq.as_ref().unwrap().level, 60);
    assert_eq!(tone.bt_eq.as_ref().unwrap().kind, 0);
    assert_eq!(tone.bt_eq.as_ref().unwrap().bands, [12; 10]);
    assert_eq!(tone.bt_eq.as_ref().unwrap().level, 60);
    assert_eq!(tone.voice_reverb.as_ref().unwrap().kind, 0);
    assert_eq!(tone.voice_reverb.as_ref().unwrap().level, 50);
    assert_eq!(tone.comp.as_ref().unwrap().attack, 10);
    assert_eq!(tone.comp.as_ref().unwrap().release, 10);
    assert_eq!(tone.comp.as_ref().unwrap().level, 50);
    assert_eq!(tone.comp.as_ref().unwrap().ratio, 5);
    assert_eq!(tone.comp.as_ref().unwrap().threshold, 50);
    assert_eq!(tone.dist.as_ref().unwrap().level, 75);
    assert_eq!(tone.dist.as_ref().unwrap().gain, 55);
    assert_eq!(tone.dist.as_ref().unwrap().tone, 60);
    assert_eq!(tone.dist.as_ref().unwrap().mix, 100);
    assert_eq!(tone.octave.as_ref().unwrap().dry, 100);
    assert_eq!(tone.octave.as_ref().unwrap().wet, 50);
    assert_eq!(tone.fx.as_ref().unwrap().kind, 0);
    assert_eq!(tone.fx.as_ref().unwrap().pre_delay, 50);
    assert_eq!(tone.fx.as_ref().unwrap().level, 60);
    assert_eq!(tone.fx.as_ref().unwrap().rate, 75);
    assert_eq!(tone.fx.as_ref().unwrap().depth, 13);
    assert_eq!(tone.fx.as_ref().unwrap().range, 0);
    assert_eq!(tone.fx.as_ref().unwrap().mix, 0);
    assert_eq!(tone.delay.as_ref().unwrap().kind, 0);
    assert_eq!(tone.delay.as_ref().unwrap().time, 450);
    assert_eq!(tone.delay.as_ref().unwrap().feedback, 13);
    assert_eq!(tone.delay.as_ref().unwrap().level, 50);
    assert_eq!(tone.reverb.as_ref().unwrap().kind, 0);
    assert_eq!(tone.reverb.as_ref().unwrap().decay, 25);
    assert_eq!(tone.reverb.as_ref().unwrap().pre_delay, 20);
    assert_eq!(tone.reverb.as_ref().unwrap().lp, 75);
    assert_eq!(tone.reverb.as_ref().unwrap().hp, 45);
    assert_eq!(tone.reverb.as_ref().unwrap().level, 50);
    for switch in [
        tone.guitar_eq.as_ref().unwrap().switch,
        tone.voice_eq.as_ref().unwrap().switch,
        tone.bt_eq.as_ref().unwrap().switch,
        tone.voice_reverb.as_ref().unwrap().switch,
        tone.comp.as_ref().unwrap().switch,
        tone.dist.as_ref().unwrap().switch,
        tone.octave.as_ref().unwrap().switch,
        tone.fx.as_ref().unwrap().switch,
        tone.dry.as_ref().unwrap().switch,
        tone.delay.as_ref().unwrap().switch,
        tone.reverb.as_ref().unwrap().switch,
    ] {
        assert_eq!(switch, 0);
    }
}

#[tokio::test]
async fn library_update_changes_only_the_tone() {
    let (service, _transport) = service_with_memory_library().await;
    let id = service
        .test_insert_library_preset_with_source(
            "Solo",
            complete_tone(),
            Some(LibrarySource {
                device_id: "dev".into(),
                device_name: Some("NEXG2 System".into()),
                bank: 1,
                preset: 0,
            }),
        )
        .await
        .unwrap();
    let before = service.library_get(&id).await.unwrap();
    let mut edited = complete_tone();
    edited.dist.as_mut().unwrap().gain = 77;
    let after = service
        .library_update(&id, edited, Some(before.updated_at.clone()))
        .await
        .unwrap();
    assert_eq!(after.name, before.name);
    assert_eq!(after.source, before.source);
    assert_eq!(after.captured_at, before.captured_at);
    assert_eq!(after.created_at, before.created_at);
    assert_eq!(after.tone.dist.unwrap().gain, 77);
}

#[tokio::test]
async fn library_update_uses_the_fallback_profile_for_an_unsupported_source() {
    let (service, _transport) = service_with_memory_library().await;
    let id = service
        .test_insert_library_preset_with_source(
            "Solo",
            complete_tone(),
            Some(LibrarySource {
                device_id: "dev".into(),
                device_name: Some("ENYA_NEXG_SE".into()),
                bank: 1,
                preset: 0,
            }),
        )
        .await
        .unwrap();
    let caps = service.library_capabilities(Some(&id)).await.unwrap();
    assert_eq!(caps.profile_source, ProfileSource::Fallback);
    let updated = service
        .library_update(&id, complete_tone(), None)
        .await
        .unwrap();
    assert_eq!(updated.name, "Solo");
}

#[tokio::test]
async fn library_update_rejects_a_stale_timestamp() {
    let (service, _transport) = service_with_memory_library().await;
    let id = service
        .test_insert_library_preset("Solo", complete_tone())
        .await
        .unwrap();
    let before = service.library_get(&id).await.unwrap();
    // now_timestamp has second precision, so cross a second boundary.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    service
        .library_update(&id, complete_tone(), Some(before.updated_at.clone()))
        .await
        .unwrap();
    let error = service
        .library_update(&id, complete_tone(), Some(before.updated_at))
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        ServiceError::Library { reason, .. } if reason == "library.conflict"
    ));
}

#[tokio::test]
async fn library_update_rejects_a_missing_record_and_an_incomplete_tone() {
    let (service, _transport) = service_with_memory_library().await;
    assert!(matches!(
        service
            .library_update("missing", complete_tone(), None)
            .await
            .unwrap_err(),
        ServiceError::Library { reason, .. } if reason == "library.not_found"
    ));
    let id = service
        .test_insert_library_preset("Solo", complete_tone())
        .await
        .unwrap();
    let mut incomplete = complete_tone();
    incomplete.comp = None;
    assert!(matches!(
        service
            .library_update(&id, incomplete, None)
            .await
            .unwrap_err(),
        ServiceError::Library { reason, .. } if reason == "library.incomplete_tone"
    ));
}

#[tokio::test]
async fn library_get_rejects_an_incomplete_record() {
    let (service, _transport) = service_with_memory_library().await;
    let mut incomplete = complete_tone();
    incomplete.comp = None;
    let id = service
        .test_insert_incomplete_library_preset("Broken", incomplete)
        .await
        .unwrap();
    assert!(matches!(
        service.library_get(&id).await.unwrap_err(),
        ServiceError::Library { reason, .. } if reason == "library.incomplete_tone"
    ));
}

#[tokio::test]
async fn library_update_rejects_an_incomplete_stored_record() {
    let (service, _transport) = service_with_memory_library().await;
    let mut incomplete = complete_tone();
    incomplete.comp = None;
    let id = service
        .test_insert_incomplete_library_preset("Broken", incomplete)
        .await
        .unwrap();
    assert!(matches!(
        service
            .library_update(&id, complete_tone(), None)
            .await
            .unwrap_err(),
        ServiceError::Library { reason, .. } if reason == "library.incomplete_tone"
    ));
}

#[tokio::test]
async fn library_update_rejects_an_out_of_range_value() {
    let (service, _transport) = service_with_memory_library().await;
    let id = service
        .test_insert_library_preset("Solo", complete_tone())
        .await
        .unwrap();
    let mut tone = complete_tone();
    tone.dist.as_mut().unwrap().gain = 999;
    assert!(matches!(
        service.library_update(&id, tone, None).await.unwrap_err(),
        ServiceError::Library { reason, .. } if reason == "library.invalid_value"
    ));
}

#[tokio::test]
async fn library_create_uses_the_neutral_tone_without_a_guitar() {
    let (service, _transport) = service_with_memory_library().await;
    let created = service.library_create("New", None).await.unwrap();
    assert_eq!(created.name, "New");
    assert_eq!(created.source, None);
    assert_eq!(created.captured_at, None);
    assert_eq!(created.tone.dry.unwrap().level, 100);
    assert_eq!(created.tone.guitar_eq.unwrap().level, 60);
}

#[tokio::test]
async fn library_create_accepts_a_custom_tone_and_suffixes_a_taken_name() {
    let (service, _transport) = service_with_memory_library().await;
    let mut tone = complete_tone();
    tone.dist.as_mut().unwrap().gain = 42;
    let first = service.library_create("New", Some(tone)).await.unwrap();
    let second = service.library_create("New", Some(tone)).await.unwrap();
    assert_eq!(first.name, "New");
    assert_eq!(second.name, "New 2");
    assert_eq!(first.tone.dist.unwrap().gain, 42);
}

#[tokio::test]
async fn library_create_rejects_a_bad_name_and_an_incomplete_tone() {
    let (service, _transport) = service_with_memory_library().await;
    assert!(matches!(
        service.library_create("", None).await.unwrap_err(),
        ServiceError::Library { reason, .. } if reason == "library.invalid_name"
    ));
    let mut incomplete = complete_tone();
    incomplete.comp = None;
    assert!(matches!(
        service
            .library_create("New", Some(incomplete))
            .await
            .unwrap_err(),
        ServiceError::Library { reason, .. } if reason == "library.incomplete_tone"
    ));
}

#[test]
fn tone_enum_options_are_numeric_strings() {
    let profiles = ProfileStore::from_toml(ServiceConfig::embedded().profiles_toml).unwrap();
    let profile = profiles.get(&ProfileId("nexg2/0".into())).unwrap();
    for capability in &profile.capabilities {
        if !capability.id.0.starts_with("tone.") {
            continue;
        }
        if let CapabilityKind::Enum { options } = &capability.kind {
            for option in options {
                assert!(
                    option.value.parse::<i32>().is_ok(),
                    "{} has non-numeric option {}",
                    capability.id.0,
                    option.value
                );
            }
        }
    }
}

#[test]
fn factory_presets_lists_twenty_summaries() {
    let service = Service::new(Arc::new(CannedTransport::nexg2()), ServiceConfig::mock()).unwrap();
    let info = service.factory_presets().unwrap();
    assert_eq!(info.presets.len(), 20);
    let first = &info.presets[0];
    assert_eq!(
        (first.bank, first.preset, first.name.as_str()),
        (0, 0, "Dread")
    );
    let last = &info.presets[19];
    assert_eq!((last.bank, last.preset, last.name.as_str()), (3, 4, "Pad"));
    assert!(info.writes_verified);
}

#[test]
fn factory_presets_reports_writes_unverified() {
    let command_map = Nexg2CommandMap::from_toml_with_overrides(
        TEST_COMMANDS,
        "[[commands]]\nid = \"save_tone_name\"\neffect_verified = false\n",
    )
    .unwrap();
    let catalog = FactoryCatalog::embedded().map_err(|error| error.to_string());
    let service = Service::with_factory_catalog_for_test(
        Arc::new(CannedTransport::nexg2()),
        ServiceConfig::mock(),
        command_map,
        catalog,
    )
    .unwrap();
    let info = service.factory_presets().unwrap();
    assert_eq!(info.presets.len(), 20);
    assert!(!info.writes_verified);
}

#[tokio::test]
async fn bad_catalog_is_isolated() {
    let service = Service::with_factory_catalog_for_test(
        Arc::new(CannedTransport::nexg2()),
        ServiceConfig::mock(),
        Nexg2CommandMap::from_toml(TEST_COMMANDS).unwrap(),
        Err("bad".into()),
    )
    .unwrap();
    let error = service.factory_presets().unwrap_err();
    assert!(
        matches!(error, ServiceError::Unavailable(ref reason) if reason == "factory_catalog_invalid"),
        "unexpected error: {error:?}"
    );
    service.scan(Duration::from_millis(100)).await.unwrap();
    service.connect(DeviceSelector::Auto).await.unwrap();
    assert_eq!(service.presets().await.unwrap().len(), 20);
}

async fn connected_factory_service(transport: CannedTransport) -> Service {
    let service = factory_nexg_se_service(transport);
    service.connect(DeviceSelector::Auto).await.unwrap();
    service
}

fn wrote_opcode(transport: &CannedTransport, opcode: u16) -> bool {
    let low = opcode as u8;
    transport
        .writes()
        .iter()
        .any(|write| write.bytes.get(4..6) == Some(&[0x00, low]))
}

#[tokio::test]
async fn factory_restore_writes_photo_and_reads_back() {
    let service = connected_factory_service(CannedTransport::nexg_se_factory()).await;
    let result = service.factory_restore(3, 2, true).await.unwrap();
    assert_eq!(result.bank, 3);
    assert_eq!(result.preset, 2);
    assert_eq!(result.name, "Photo");
    assert_eq!(result.tone.dry.unwrap().level, 100);
    assert_eq!(result.tone_set.bank, 3);
    assert_eq!(result.tone_set.presets[3], 2);
}

#[tokio::test]
async fn factory_restore_rejects_wrong_device_name() {
    let transport = CannedTransport::nexg_se_factory().with_version_name("ENYA_NEXG2");
    let service = connected_factory_service(transport.clone()).await;
    let error = service.factory_restore(3, 2, true).await.unwrap_err();
    assert!(
        matches!(error, ServiceError::Unavailable(ref reason) if reason == "factory_device_mismatch"),
        "unexpected error: {error:?}"
    );
    assert!(!wrote_opcode(&transport, 0x0031), "no select write");
    assert!(!wrote_opcode(&transport, 0x0011), "no block write");
    assert!(!wrote_opcode(&transport, 0x0032), "no name write");
}

#[tokio::test]
async fn factory_restore_rejects_wrong_firmware() {
    let transport = CannedTransport::nexg_se_factory().with_device_version("V0.0.6");
    let service = connected_factory_service(transport.clone()).await;
    let error = service.factory_restore(3, 2, true).await.unwrap_err();
    assert!(
        matches!(error, ServiceError::Unavailable(ref reason) if reason == "factory_device_mismatch"),
        "unexpected error: {error:?}"
    );
    assert!(!wrote_opcode(&transport, 0x0031), "no select write");
}

#[tokio::test]
async fn factory_restore_rejects_unverified_profile() {
    let (service, _transport) = nexg_se_service_with_memory_library().await;
    service.connect(DeviceSelector::Auto).await.unwrap();
    let error = service.factory_restore(3, 2, true).await.unwrap_err();
    assert!(
        matches!(error, ServiceError::Unavailable(ref reason) if reason == "hardware_verified"),
        "unexpected error: {error:?}"
    );
}

#[tokio::test]
async fn factory_restore_passes_under_nexg2_profile_when_identity_matches() {
    let transport = CannedTransport::with_identity("ENYA_NEXG_SE").with_device_version("V0.0.5");
    let service = connected_factory_service(transport).await;
    assert_eq!(
        service.capabilities().await.unwrap().profile_id.0,
        "nexg2/0"
    );
    let result = service.factory_restore(3, 2, true).await.unwrap();
    assert_eq!(result.name, "Photo");
}

#[tokio::test]
async fn factory_restore_rejects_unverified_set_tone_set() {
    let command_map = Nexg2CommandMap::from_toml_with_overrides(
        TEST_COMMANDS,
        "[[commands]]\nid = \"set_tone_set\"\neffect_verified = false\n",
    )
    .unwrap();
    let transport = CannedTransport::nexg_se_factory();
    let service = factory_nexg_se_service_with_map(transport.clone(), command_map);
    service.connect(DeviceSelector::Auto).await.unwrap();
    let error = service.factory_restore(3, 2, true).await.unwrap_err();
    assert!(
        matches!(error, ServiceError::Unavailable(ref reason) if reason == "effect_verified"),
        "unexpected error: {error:?}"
    );
    assert!(!wrote_opcode(&transport, 0x0031), "no select write");
}

#[tokio::test]
async fn factory_restore_rejects_unverified_save_tone_name() {
    let command_map = Nexg2CommandMap::from_toml_with_overrides(
        TEST_COMMANDS,
        "[[commands]]\nid = \"save_tone_name\"\neffect_verified = false\n",
    )
    .unwrap();
    let transport = CannedTransport::nexg_se_factory();
    let service = factory_nexg_se_service_with_map(transport.clone(), command_map);
    service.connect(DeviceSelector::Auto).await.unwrap();
    let error = service.factory_restore(3, 2, true).await.unwrap_err();
    assert!(
        matches!(error, ServiceError::Unavailable(ref reason) if reason == "effect_verified"),
        "unexpected error: {error:?}"
    );
    assert!(!wrote_opcode(&transport, 0x0031), "no select write");
}

#[tokio::test]
async fn factory_restore_rejects_inactive_guitar() {
    let transport = CannedTransport::nexg_se_factory();
    transport.set_active_state(0);
    let service = connected_factory_service(transport.clone()).await;
    let error = service.factory_restore(3, 2, true).await.unwrap_err();
    assert!(
        matches!(error, ServiceError::Unavailable(ref reason) if reason == "active_state"),
        "unexpected error: {error:?}"
    );
    assert!(!wrote_opcode(&transport, 0x0031), "no select write");
}

#[tokio::test]
async fn factory_restore_rejects_read_only_type_mismatch() {
    let transport = CannedTransport::nexg_se_factory();
    transport.set_tone_payload(0x1011, eq_payload(1, 1, [12; 10], 60));
    let service = connected_factory_service(transport.clone()).await;
    let error = service.factory_restore(3, 2, true).await.unwrap_err();
    assert!(
        matches!(error, ServiceError::Unavailable(ref reason) if reason == "read_only_type_mismatch"),
        "unexpected error: {error:?}"
    );
    assert!(
        wrote_opcode(&transport, 0x0031),
        "the select write happened"
    );
    assert!(!wrote_opcode(&transport, 0x0011), "no block write");
    assert!(!wrote_opcode(&transport, 0x0032), "no name write");
}

#[tokio::test]
async fn factory_restore_reads_read_only_type_after_select() {
    let transport = CannedTransport::nexg_se_factory();
    transport.set_tone_payload(0x1011, eq_payload(1, 1, [12; 10], 60));
    transport.set_tone_payload_after_write(0x0031, 0x1011, eq_payload(1, 0, [12; 10], 60));
    let service = connected_factory_service(transport).await;
    let result = service.factory_restore(3, 2, true).await.unwrap();
    assert_eq!(result.name, "Photo");
    assert_eq!(result.tone.guitar_eq.unwrap().kind, 0);
}

#[tokio::test]
async fn factory_restore_normalizes_dry_level_to_device_max() {
    let transport = CannedTransport::nexg_se_factory();
    let service = connected_factory_service(transport.clone()).await;
    let result = service.factory_restore(3, 2, true).await.unwrap();
    assert_eq!(result.tone.dry.unwrap().level, 100);
    let frame = written_frames(&transport)
        .into_iter()
        .find(|frame| frame.opcode == 0x0016)
        .expect("dry write");
    assert_eq!(&frame.payload[2..4], &[0, 100]);
}

#[tokio::test]
async fn factory_restore_normalizes_name_to_device_safe_chars() {
    let transport = CannedTransport::nexg_se_factory();
    let service = connected_factory_service(transport.clone()).await;
    let result = service.factory_restore(2, 0, true).await.unwrap();
    assert_eq!(result.name, "R B");
    let frame = written_frames(&transport)
        .into_iter()
        .find(|frame| frame.opcode == 0x0032)
        .expect("name write");
    assert_eq!(&frame.payload[3..6], b"R B");
}

#[tokio::test]
async fn factory_restore_rejects_normalized_name_read_back_mismatch() {
    let transport = CannedTransport::nexg_se_factory();
    transport.ignore_tone_name_writes();
    let service = connected_factory_service(transport).await;
    let error = service.factory_restore(2, 0, true).await.unwrap_err();
    assert!(
        matches!(
            error,
            ServiceError::EffectNotApplied {
                details: ApiErrorDetails::ToneName { ref expected, .. }
            } if expected.name == "R B"
        ),
        "unexpected error: {error:?}"
    );
}

#[tokio::test]
async fn factory_restore_exact_checks_disabled_fields() {
    let transport = CannedTransport::nexg_se_factory();
    // comp switch is 0 in Photo; the attack sentinel still must be compared.
    transport.set_tone_payload(0x1012, vec![0, 0, 0, 99, 0, 10, 0, 50, 0, 5, 0, 50]);
    transport.ignore_write_once(0x0012);
    let service = connected_factory_service(transport).await;
    let error = service.factory_restore(3, 2, true).await.unwrap_err();
    assert!(
        matches!(
            error,
            ServiceError::EffectNotApplied {
                details: ApiErrorDetails::ToneBlock { ref block, ref reason }
            } if block == "comp" && reason == "mismatch"
        ),
        "unexpected error: {error:?}"
    );
    let snapshot = service.test_snapshot().await;
    let tone = snapshot.state.tone.expect("written blocks are cached");
    assert_eq!(tone.comp.unwrap().attack, 99);
}

#[tokio::test]
async fn factory_restore_rejects_tone_set_change_after_block() {
    let transport = CannedTransport::nexg_se_factory();
    transport.set_tone_set_payload_after_write(0x0016, vec![1, 0, 0, 2, 0]);
    let service = connected_factory_service(transport.clone()).await;
    let error = service.factory_restore(3, 2, true).await.unwrap_err();
    assert!(
        matches!(error, ServiceError::Library { ref reason, .. } if reason == "library.preset_changed"),
        "unexpected error: {error:?}"
    );
    assert!(!wrote_opcode(&transport, 0x0032), "no name write");
}

#[tokio::test]
async fn factory_restore_rejects_tone_set_change_after_rename() {
    let transport = CannedTransport::nexg_se_factory();
    transport.set_tone_set_payload_after_write(0x0032, vec![1, 0, 0, 2, 0]);
    let service = connected_factory_service(transport).await;
    let error = service.factory_restore(3, 2, true).await.unwrap_err();
    assert!(
        matches!(error, ServiceError::Library { ref reason, .. } if reason == "library.preset_changed"),
        "unexpected error: {error:?}"
    );
}

#[tokio::test]
async fn factory_restore_updates_state_tone() {
    let service = connected_factory_service(CannedTransport::nexg_se_factory()).await;
    let result = service.factory_restore(3, 2, true).await.unwrap();
    let snapshot = service.test_snapshot().await;
    assert_eq!(snapshot.state.tone, Some(result.tone));
    assert_eq!(snapshot.state.tone_set, Some(result.tone_set));
}

#[tokio::test]
async fn factory_restore_does_not_touch_library() {
    let service = connected_factory_service(CannedTransport::nexg_se_factory()).await;
    let id = service
        .test_insert_library_preset("Solo", complete_tone())
        .await
        .unwrap();
    service.factory_restore(3, 2, true).await.unwrap();
    let loaded = service.library_get(&id).await.unwrap();
    assert_eq!(loaded.name, "Solo");
    assert_eq!(loaded.tone, complete_tone());
}

#[tokio::test]
async fn factory_restore_does_not_write_global_or_mixer() {
    let transport = CannedTransport::nexg_se_factory();
    let service = connected_factory_service(transport.clone()).await;
    service.factory_restore(3, 2, true).await.unwrap();
    for opcode in [0x0002, 0x0020, 0x0021, 0x0022, 0x0024] {
        assert!(
            !wrote_opcode(&transport, opcode),
            "unexpected write for {opcode:#06x}"
        );
    }
}

#[tokio::test]
async fn factory_restore_holds_transfer_while_running() {
    let transport = CannedTransport::nexg_se_factory();
    transport.set_response_delay(Duration::from_millis(50));
    let service = Arc::new(connected_factory_service(transport).await);
    let first = tokio::spawn({
        let service = service.clone();
        async move { service.factory_restore(3, 2, true).await }
    });
    tokio::time::sleep(Duration::from_millis(10)).await;
    let second = service.factory_restore(3, 2, true).await.unwrap_err();
    assert!(
        matches!(second, ServiceError::Library { ref reason, .. } if reason == "library.transfer_in_progress"),
        "unexpected error: {second:?}"
    );
    first.await.unwrap().unwrap();
}

#[tokio::test]
async fn factory_restore_releases_transfer_between_slots() {
    let service = connected_factory_service(CannedTransport::nexg_se_factory()).await;
    service.factory_restore(3, 2, true).await.unwrap();
    service.factory_restore(0, 0, true).await.unwrap();
}

#[tokio::test]
async fn factory_restore_requires_allow_destructive() {
    let service = connected_factory_service(CannedTransport::nexg_se_factory()).await;
    let error = service.factory_restore(3, 2, false).await.unwrap_err();
    assert!(matches!(error, ServiceError::ConfirmationRequired));
}

#[tokio::test]
async fn factory_restore_rejects_unknown_slot() {
    let service = factory_nexg_se_service(CannedTransport::nexg_se_factory());
    let error = service.factory_restore(0, 5, true).await.unwrap_err();
    assert!(
        matches!(error, ServiceError::Unavailable(ref reason) if reason == "factory_slot_missing"),
        "unexpected error: {error:?}"
    );
}
