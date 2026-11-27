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
}

pub struct MockTransport {
    inner: Arc<Mutex<Inner>>,
    events: broadcast::Sender<BleEvent>,
    notify_characteristic: CharacteristicId,
}

impl Default for MockTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl MockTransport {
    pub fn new() -> Self {
        let (events, _) = broadcast::channel(64);
        Self {
            inner: Arc::new(Mutex::new(Inner {
                writes: Vec::new(),
                write_outcome: WriteOutcome::Complete,
                write_timeout: false,
                scripted_response: None,
                faults: VecDeque::new(),
                reorder_pending: None,
            })),
            events,
            notify_characteristic: CharacteristicId(
                uuid::Uuid::parse_str("0000ab0d-0000-1000-8000-00805f9b34fb").unwrap(),
            ),
        }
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

    pub fn push_scan(&self, event: ScanEvent) {
        let _ = self.events.send(BleEvent::Scan(event));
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
        let _ = self.events.send(BleEvent::Disconnected {
            device: DeviceId("mock".into()),
        });
    }

    fn emit(&self, bytes: Vec<u8>) {
        let _ = self.events.send(BleEvent::Notification {
            device: DeviceId("mock".into()),
            characteristic: self.notify_characteristic,
            bytes,
        });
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
        Ok(())
    }

    async fn disconnect(&self, _id: &DeviceId) -> Result<(), BleError> {
        Ok(())
    }

    async fn discover(&self, _id: &DeviceId) -> Result<Vec<CharacteristicInfo>, BleError> {
        Ok(vec![CharacteristicInfo {
            id: self.notify_characteristic,
            properties: CharacteristicProperties {
                write: false,
                write_without_response: false,
                notify: true,
            },
        }])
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
            self.emit(response);
        }
        Ok(outcome)
    }

    fn events(&self) -> broadcast::Receiver<BleEvent> {
        self.events.subscribe()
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
