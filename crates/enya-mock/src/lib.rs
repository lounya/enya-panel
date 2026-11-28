pub mod canned;

pub use canned::{
    CannedTransport, NEXG_SE_BLE_NAME, NEXG_SE_DEVICE_ID, NEXG2_BLE_NAME, NEXG2_DEVICE_ID,
    NOTIFY_UUID, WRITE_UUID,
};

use enya_ble_api::{
    BleError, BleEvent, BleTransport, CharacteristicId, CharacteristicInfo,
    CharacteristicProperties, DeviceId, ScanEvent, ScanFilter, WriteMode, WriteOutcome,
};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::broadcast;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteRecord {
    pub device: DeviceId,
    pub characteristic: CharacteristicId,
    pub bytes: Vec<u8>,
    pub mode: WriteMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NotificationFault {
    Drop,
    Duplicate,
    Reorder,
}

struct Inner {
    writes: Vec<WriteRecord>,
    write_outcome: WriteOutcome,
    write_timeout: bool,
    scripted_response: Option<Vec<u8>>,
    faults: VecDeque<NotificationFault>,
    reorder_pending: Option<Vec<u8>>,
    connected: bool,
    connect_count: usize,
    disconnect_emits_disconnected: bool,
    omitted_characteristics: Vec<uuid::Uuid>,
    empty_discover_times: usize,
    delay_connect: Option<Duration>,
}

pub struct MockTransport {
    inner: Arc<Mutex<Inner>>,
    events: Mutex<Option<broadcast::Sender<BleEvent>>>,
    event_capacity: usize,
    notify_characteristic: CharacteristicId,
}

impl Default for MockTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl MockTransport {
    pub fn new() -> Self {
        Self::with_event_capacity(64)
    }

    pub fn with_event_capacity(capacity: usize) -> Self {
        let (events, _) = broadcast::channel(capacity);
        Self {
            inner: Arc::new(Mutex::new(Inner {
                writes: Vec::new(),
                write_outcome: WriteOutcome::Complete,
                write_timeout: false,
                scripted_response: None,
                faults: VecDeque::new(),
                reorder_pending: None,
                connected: false,
                connect_count: 0,
                disconnect_emits_disconnected: false,
                omitted_characteristics: Vec::new(),
                empty_discover_times: 0,
                delay_connect: None,
            })),
            events: Mutex::new(Some(events)),
            event_capacity: capacity,
            notify_characteristic: CharacteristicId(
                uuid::Uuid::parse_str("0000ab0d-0000-1000-8000-00805f9b34fb").unwrap(),
            ),
        }
    }

    pub fn is_connected(&self) -> bool {
        self.inner.lock().unwrap().connected
    }

    pub fn connect_count(&self) -> usize {
        self.inner.lock().unwrap().connect_count
    }

    pub fn notify_characteristic(&self) -> CharacteristicId {
        self.notify_characteristic
    }

    pub fn event_receiver_count(&self) -> usize {
        self.events
            .lock()
            .unwrap()
            .as_ref()
            .map_or(0, broadcast::Sender::receiver_count)
    }

    pub fn close_events(&self) {
        let sender = self.events.lock().unwrap().take();
        drop(sender);
    }

    pub fn delay_connect(&self, delay: Duration) {
        self.inner.lock().unwrap().delay_connect = Some(delay);
    }

    pub fn omit_characteristic(&self, uuid: &str) {
        self.inner
            .lock()
            .unwrap()
            .omitted_characteristics
            .push(uuid::Uuid::parse_str(uuid).expect("valid uuid"));
    }

    pub fn empty_discover_times(&self, times: usize) {
        self.inner.lock().unwrap().empty_discover_times = times;
    }

    pub fn disconnect_emits_disconnected(&self) {
        self.inner.lock().unwrap().disconnect_emits_disconnected = true;
    }

    pub fn writes(&self) -> Vec<WriteRecord> {
        self.inner.lock().unwrap().writes.clone()
    }

    pub fn set_write_outcome(&self, outcome: WriteOutcome) {
        self.inner.lock().unwrap().write_outcome = outcome;
    }

    pub fn set_write_timeout(&self, enabled: bool) {
        self.inner.lock().unwrap().write_timeout = enabled;
    }

    pub fn respond_to_next_write(&self, bytes: Vec<u8>) {
        self.inner.lock().unwrap().scripted_response = Some(bytes);
    }

    fn sender(&self) -> Option<broadcast::Sender<BleEvent>> {
        self.events.lock().unwrap().clone()
    }

    pub fn push_scan(&self, event: ScanEvent) {
        if let Some(sender) = self.sender() {
            let _ = sender.send(BleEvent::Scan(event));
        }
    }

    pub fn drop_next_notification(&self) {
        self.inner
            .lock()
            .unwrap()
            .faults
            .push_back(NotificationFault::Drop);
    }

    pub fn duplicate_next_notification(&self) {
        self.inner
            .lock()
            .unwrap()
            .faults
            .push_back(NotificationFault::Duplicate);
    }

    pub fn reorder_next_two_notifications(&self) {
        self.inner
            .lock()
            .unwrap()
            .faults
            .push_back(NotificationFault::Reorder);
    }

    pub fn push_notification(&self, bytes: Vec<u8>) {
        let (fault, previous) = {
            let mut inner = self.inner.lock().unwrap();
            let fault = inner.faults.pop_front();
            let previous = inner.reorder_pending.take();
            if fault == Some(NotificationFault::Reorder) {
                inner.reorder_pending = Some(bytes.clone());
            }
            (fault, previous)
        };
        if let Some(previous) = previous {
            self.emit(bytes);
            self.emit(previous);
            return;
        }
        match fault {
            Some(NotificationFault::Drop) => {}
            Some(NotificationFault::Duplicate) => {
                self.emit(bytes.clone());
                self.emit(bytes);
            }
            Some(NotificationFault::Reorder) => {}
            None => self.emit(bytes),
        }
    }

    pub fn emit_disconnected(&self) {
        if let Some(sender) = self.sender() {
            let _ = sender.send(BleEvent::Disconnected {
                device: DeviceId("mock".into()),
            });
        }
    }

    fn emit(&self, bytes: Vec<u8>) {
        if let Some(sender) = self.sender() {
            let _ = sender.send(BleEvent::Notification {
                device: DeviceId("mock".into()),
                characteristic: self.notify_characteristic,
                bytes,
            });
        }
    }
}

#[async_trait::async_trait]
impl BleTransport for MockTransport {
    async fn scan(&self, _filter: ScanFilter) -> Result<(), BleError> {
        Ok(())
    }

    async fn stop_scan(&self) -> Result<(), BleError> {
        Ok(())
    }

    async fn connect(&self, _id: &DeviceId) -> Result<(), BleError> {
        let delay = {
            let inner = self.inner.lock().unwrap();
            if inner.connected {
                return Err(BleError::Transport("already connected".into()));
            }
            inner.delay_connect
        };
        if let Some(delay) = delay {
            tokio::time::sleep(delay).await;
        }
        let mut inner = self.inner.lock().unwrap();
        inner.connected = true;
        inner.connect_count += 1;
        Ok(())
    }

    async fn disconnect(&self, id: &DeviceId) -> Result<(), BleError> {
        let emit = {
            let mut inner = self.inner.lock().unwrap();
            if !inner.connected {
                return Err(BleError::NotConnected(id.clone()));
            }
            let emit = inner.disconnect_emits_disconnected;
            inner.connected = false;
            emit
        };
        if emit {
            self.emit_disconnected();
        }
        Ok(())
    }

    async fn discover(&self, _id: &DeviceId) -> Result<Vec<CharacteristicInfo>, BleError> {
        let omitted = {
            let mut inner = self.inner.lock().unwrap();
            if inner.empty_discover_times > 0 {
                inner.empty_discover_times -= 1;
                return Ok(Vec::new());
            }
            inner.omitted_characteristics.clone()
        };
        let mut characteristics = vec![
            CharacteristicInfo {
                id: CharacteristicId(uuid::Uuid::parse_str(WRITE_UUID).unwrap()),
                properties: CharacteristicProperties {
                    write: true,
                    write_without_response: false,
                    notify: false,
                },
            },
            CharacteristicInfo {
                id: self.notify_characteristic,
                properties: CharacteristicProperties {
                    write: false,
                    write_without_response: false,
                    notify: true,
                },
            },
        ];
        characteristics.retain(|info| !omitted.contains(&info.id.0));
        Ok(characteristics)
    }

    async fn subscribe(
        &self,
        _id: &DeviceId,
        _characteristic: CharacteristicId,
    ) -> Result<(), BleError> {
        Ok(())
    }

    async fn write_chunk(
        &self,
        id: &DeviceId,
        characteristic: CharacteristicId,
        bytes: &[u8],
        mode: WriteMode,
    ) -> Result<WriteOutcome, BleError> {
        let (outcome, timed_out, response) = {
            let mut inner = self.inner.lock().unwrap();
            inner.writes.push(WriteRecord {
                device: id.clone(),
                characteristic,
                bytes: bytes.to_vec(),
                mode,
            });
            if inner.write_timeout {
                (inner.write_outcome, true, None)
            } else {
                (inner.write_outcome, false, inner.scripted_response.take())
            }
        };
        if timed_out {
            return Err(BleError::WriteTimeout);
        }
        if let Some(response) = response {
            self.push_notification(response);
        }
        Ok(outcome)
    }

    fn events(&self) -> broadcast::Receiver<BleEvent> {
        let mut events = self.events.lock().unwrap();
        if events.is_none() {
            let (sender, _) = broadcast::channel(self.event_capacity);
            *events = Some(sender);
        }
        events.as_ref().expect("channel just created").subscribe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use enya_ble_api::{
        BleEvent, BleTransport, CharacteristicId, DeviceId, WriteMode, WriteOutcome,
    };
    use tokio::time::{Duration, timeout};

    fn mock_id() -> DeviceId {
        DeviceId("mock".into())
    }

    fn nil_characteristic() -> CharacteristicId {
        CharacteristicId(uuid::Uuid::nil())
    }

    fn write_characteristic() -> CharacteristicId {
        CharacteristicId(uuid::Uuid::parse_str("0000ab0c-0000-1000-8000-00805f9b34fb").unwrap())
    }

    #[tokio::test]
    async fn second_connect_without_disconnect_fails() {
        let transport = MockTransport::new();
        transport.connect(&mock_id()).await.unwrap();
        let error = transport.connect(&mock_id()).await.unwrap_err();
        assert!(matches!(error, BleError::Transport(_)));
        assert!(transport.is_connected());
        transport.disconnect(&mock_id()).await.unwrap();
        assert!(!transport.is_connected());
        transport.connect(&mock_id()).await.unwrap();
        assert_eq!(transport.connect_count(), 2);
    }

    #[tokio::test]
    async fn discover_returns_write_and_notify() {
        let transport = MockTransport::new();
        let discovered = transport.discover(&mock_id()).await.unwrap();
        assert_eq!(discovered.len(), 2);
        assert!(
            discovered
                .iter()
                .any(|info| info.id == write_characteristic()
                    && info.properties.write
                    && !info.properties.notify)
        );
        assert!(
            discovered
                .iter()
                .any(|info| info.id == transport.notify_characteristic() && info.properties.notify)
        );
    }

    #[tokio::test]
    async fn scripted_response_goes_through_notification_faults() {
        let transport = MockTransport::new();
        let mut events = transport.events();
        transport.drop_next_notification();
        transport.respond_to_next_write(vec![0xAA, 0x55]);
        transport
            .write_chunk(
                &mock_id(),
                nil_characteristic(),
                &[0x01],
                WriteMode::WithResponse,
            )
            .await
            .unwrap();
        assert!(
            timeout(Duration::from_millis(20), events.recv())
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn notification_is_delivered_after_subscribe() {
        let transport = MockTransport::new();
        let mut events = transport.events();
        transport.push_notification(vec![0xAA, 0x55]);
        let event = timeout(Duration::from_millis(50), events.recv())
            .await
            .unwrap()
            .unwrap();
        match event {
            BleEvent::Notification { bytes, .. } => assert_eq!(bytes, vec![0xAA, 0x55]),
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[tokio::test]
    async fn notification_before_subscribe_is_not_replayed() {
        let transport = MockTransport::new();
        transport.push_notification(vec![0xAA]);
        let mut events = transport.events();
        assert!(
            timeout(Duration::from_millis(20), events.recv())
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn scripted_response_is_emitted_after_write() {
        let transport = MockTransport::new();
        let mut events = transport.events();
        transport.respond_to_next_write(vec![0xAA, 0x55]);
        let outcome = transport
            .write_chunk(
                &mock_id(),
                nil_characteristic(),
                &[0x01],
                WriteMode::WithResponse,
            )
            .await
            .unwrap();
        assert_eq!(outcome, WriteOutcome::Complete);
        let event = timeout(Duration::from_millis(50), events.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(event, BleEvent::Notification { .. }));
        assert_eq!(transport.writes().len(), 1);
    }

    #[tokio::test]
    async fn partial_write_outcome_is_returned() {
        let transport = MockTransport::new();
        transport.set_write_outcome(WriteOutcome::Partial { written: 1 });
        let outcome = transport
            .write_chunk(
                &mock_id(),
                nil_characteristic(),
                &[1, 2],
                WriteMode::WithResponse,
            )
            .await
            .unwrap();
        assert_eq!(outcome, WriteOutcome::Partial { written: 1 });
    }

    #[tokio::test]
    async fn drop_fault_removes_one_notification() {
        let transport = MockTransport::new();
        let mut events = transport.events();
        transport.drop_next_notification();
        transport.push_notification(vec![1]);
        transport.push_notification(vec![2]);
        let event = timeout(Duration::from_millis(50), events.recv())
            .await
            .unwrap()
            .unwrap();
        match event {
            BleEvent::Notification { bytes, .. } => assert_eq!(bytes, vec![2]),
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[tokio::test]
    async fn duplicate_fault_emits_twice() {
        let transport = MockTransport::new();
        let mut events = transport.events();
        transport.duplicate_next_notification();
        transport.push_notification(vec![1]);
        for _ in 0..2 {
            let event = timeout(Duration::from_millis(50), events.recv())
                .await
                .unwrap()
                .unwrap();
            match event {
                BleEvent::Notification { bytes, .. } => assert_eq!(bytes, vec![1]),
                other => panic!("unexpected event: {other:?}"),
            }
        }
    }

    #[tokio::test]
    async fn reorder_fault_swaps_two_notifications() {
        let transport = MockTransport::new();
        let mut events = transport.events();
        transport.reorder_next_two_notifications();
        transport.push_notification(vec![1]);
        transport.push_notification(vec![2]);
        for expected in [vec![2], vec![1]] {
            let event = timeout(Duration::from_millis(50), events.recv())
                .await
                .unwrap()
                .unwrap();
            match event {
                BleEvent::Notification { bytes, .. } => assert_eq!(bytes, expected),
                other => panic!("unexpected event: {other:?}"),
            }
        }
    }
}
