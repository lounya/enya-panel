use enya_ble_api::{
    BleError, BleEvent, BleTransport, CharacteristicId, DeviceId, ScanEvent, ScanFilter, WriteMode,
};
use enya_mock::{CannedTransport, NEXG_SE_BLE_NAME, NEXG_SE_DEVICE_ID, NOTIFY_UUID, WRITE_UUID};
use std::time::Duration;
use tokio::sync::broadcast;
use tokio::time::timeout;

fn checksum(bytes: &[u8]) -> u8 {
    let sum = bytes.iter().fold(0u32, |acc, byte| acc + u32::from(*byte));
    0xFF - (sum % 256) as u8
}

fn frame(opcode: u16, payload: &[u8]) -> Vec<u8> {
    let len = 2 + payload.len();
    let mut out = vec![0xAA, 0x55];
    out.extend_from_slice(&(len as u16).to_be_bytes());
    out.extend_from_slice(&opcode.to_be_bytes());
    out.extend_from_slice(payload);
    out.push(checksum(&out[2..]));
    out
}

fn parse_frame(bytes: &[u8]) -> (u16, Vec<u8>) {
    assert_eq!(&bytes[..2], &[0xAA, 0x55]);
    let len = u16::from_be_bytes([bytes[2], bytes[3]]) as usize;
    assert_eq!(bytes.len(), 4 + len + 1);
    assert_eq!(bytes[bytes.len() - 1], checksum(&bytes[2..bytes.len() - 1]));
    let opcode = u16::from_be_bytes([bytes[4], bytes[5]]);
    let payload = bytes[6..bytes.len() - 1].to_vec();
    (opcode, payload)
}

fn device_id() -> DeviceId {
    DeviceId(NEXG_SE_DEVICE_ID.into())
}

fn write_characteristic() -> CharacteristicId {
    CharacteristicId(uuid::Uuid::parse_str(WRITE_UUID).unwrap())
}

fn notify_characteristic() -> CharacteristicId {
    CharacteristicId(uuid::Uuid::parse_str(NOTIFY_UUID).unwrap())
}

async fn write_frame(transport: &CannedTransport, bytes: &[u8]) {
    transport
        .write_chunk(
            &device_id(),
            write_characteristic(),
            bytes,
            WriteMode::WithResponse,
        )
        .await
        .unwrap();
}

async fn recv_notification(
    events: &mut broadcast::Receiver<BleEvent>,
) -> (CharacteristicId, Vec<u8>) {
    let event = timeout(Duration::from_millis(500), events.recv())
        .await
        .unwrap()
        .unwrap();
    match event {
        BleEvent::Notification {
            characteristic,
            bytes,
            ..
        } => (characteristic, bytes),
        other => panic!("unexpected event: {other:?}"),
    }
}

#[tokio::test]
async fn scan_emits_configured_device() {
    let transport = CannedTransport::nexg_se();
    let mut events = transport.events();
    transport.scan(ScanFilter::default()).await.unwrap();
    let event = timeout(Duration::from_millis(500), events.recv())
        .await
        .unwrap()
        .unwrap();
    match event {
        BleEvent::Scan(ScanEvent::Discovered { id, name, rssi }) => {
            assert_eq!(id, device_id());
            assert_eq!(name, Some(NEXG_SE_BLE_NAME.to_string()));
            assert_eq!(rssi, Some(-50));
        }
        other => panic!("unexpected event: {other:?}"),
    }
}

#[tokio::test]
async fn discover_returns_write_and_notify() {
    let transport = CannedTransport::nexg_se();
    let characteristics = transport.discover(&device_id()).await.unwrap();
    assert!(
        characteristics
            .iter()
            .any(|info| info.id == write_characteristic())
    );
    assert!(
        characteristics
            .iter()
            .any(|info| info.id == notify_characteristic())
    );
}

#[tokio::test]
async fn answers_all_read_opcodes() {
    let transport = CannedTransport::nexg_se();
    let mut events = transport.events();
    let cases: [(u16, u16, &[u8]); 7] = [
        (0x0000, 0x2000, &[]),
        (0x1004, 0x2004, &[]),
        (0x1005, 0x2005, &[]),
        (0x1020, 0x2020, &[]),
        (0x1021, 0x2021, &[]),
        (0x1031, 0x2031, &[]),
        (0x1032, 0x2032, &[0x01, 2, 3]),
    ];
    for (request_opcode, expected_opcode, payload) in cases {
        write_frame(&transport, &frame(request_opcode, payload)).await;
        let (characteristic, bytes) = recv_notification(&mut events).await;
        assert_eq!(characteristic, notify_characteristic());
        let (opcode, response) = parse_frame(&bytes);
        assert_eq!(opcode, expected_opcode);
        if request_opcode == 0x1032 {
            assert_eq!(response[1], 2);
            assert_eq!(response[2], 3);
        }
    }
}

#[tokio::test]
async fn reassembles_split_request() {
    let transport = CannedTransport::nexg_se();
    let mut events = transport.events();
    let bytes = frame(0x1004, &[]);
    let (first, second) = bytes.split_at(3);
    write_frame(&transport, first).await;
    write_frame(&transport, second).await;
    let (_, response) = recv_notification(&mut events).await;
    assert_eq!(parse_frame(&response).0, 0x2004);
    assert!(
        timeout(Duration::from_millis(50), events.recv())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn tone_name_echoes_bank_and_preset() {
    let transport = CannedTransport::nexg_se();
    let mut events = transport.events();
    write_frame(&transport, &frame(0x1032, &[0x01, 2, 3])).await;
    let (_, bytes) = recv_notification(&mut events).await;
    let (opcode, payload) = parse_frame(&bytes);
    assert_eq!(opcode, 0x2032);
    assert_eq!(payload[1], 2);
    assert_eq!(payload[2], 3);
    let name = String::from_utf8_lossy(&payload[3..19])
        .trim_end_matches('\0')
        .to_string();
    assert_eq!(name, "Tone 2-3");
}

#[tokio::test]
async fn unknown_opcode_produces_no_response() {
    let transport = CannedTransport::nexg_se();
    let mut events = transport.events();
    write_frame(&transport, &frame(0x9999, &[0x01])).await;
    assert!(
        timeout(Duration::from_millis(50), events.recv())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn response_delay_marks_frames_in_flight() {
    let transport = CannedTransport::nexg_se();
    transport.set_response_delay(Duration::from_millis(100));
    write_frame(&transport, &frame(0x1004, &[])).await;
    write_frame(&transport, &frame(0x1031, &[])).await;
    assert_eq!(transport.max_in_flight(), 2);
}

#[tokio::test]
async fn fail_disconnect_returns_transport_error() {
    let transport = CannedTransport::nexg_se();
    transport.fail_disconnect();
    let error = transport.disconnect(&device_id()).await.unwrap_err();
    assert!(matches!(error, BleError::Transport(_)));
}

#[tokio::test]
async fn fail_connect_returns_transport_error() {
    let transport = CannedTransport::nexg_se();
    transport.fail_connect();
    let error = transport.connect(&device_id()).await.unwrap_err();
    assert!(matches!(error, BleError::Transport(_)));
}
