use crate::WriteRecord;
use enya_ble_api::{
    BleError, BleEvent, BleTransport, CharacteristicId, CharacteristicInfo,
    CharacteristicProperties, DeviceId, ScanEvent, ScanFilter, WriteMode, WriteOutcome,
};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::broadcast;

pub const NEXG_SE_DEVICE_ID: &str = "mock-nexg-se";
pub const NEXG_SE_BLE_NAME: &str = "NEXG SE System";
pub const WRITE_UUID: &str = "0000ab0c-0000-1000-8000-00805f9b34fb";
pub const NOTIFY_UUID: &str = "0000ab0d-0000-1000-8000-00805f9b34fb";
const MIN_RESPONSE_DELAY: Duration = Duration::from_millis(10);
const MAX_FRAME_LEN: usize = 512;
const HEADER: [u8; 2] = [0xAA, 0x55];

struct Inner {
    buffer: Vec<u8>,
    writes: Vec<WriteRecord>,
    response_delay: Duration,
    in_flight: usize,
    max_in_flight: usize,
    fail_connect: bool,
    fail_disconnect: bool,
}

pub struct CannedTransport {
    inner: Arc<Mutex<Inner>>,
    events: broadcast::Sender<BleEvent>,
    devices: Vec<(String, Option<String>)>,
    write: CharacteristicId,
    notify: CharacteristicId,
}

impl CannedTransport {
    pub fn nexg_se() -> Self {
        Self::with_devices(vec![(
            NEXG_SE_DEVICE_ID.to_string(),
            Some(NEXG_SE_BLE_NAME.to_string()),
        )])
    }

    pub fn with_devices(devices: Vec<(String, Option<String>)>) -> Self {
        let (events, _) = broadcast::channel(8);
        Self {
            inner: Arc::new(Mutex::new(Inner {
                buffer: Vec::new(),
                writes: Vec::new(),
                response_delay: Duration::ZERO,
                in_flight: 0,
                max_in_flight: 0,
                fail_connect: false,
                fail_disconnect: false,
            })),
            events,
            devices,
            write: CharacteristicId(uuid::Uuid::parse_str(WRITE_UUID).expect("valid write uuid")),
            notify: CharacteristicId(
                uuid::Uuid::parse_str(NOTIFY_UUID).expect("valid notify uuid"),
            ),
        }
    }

    pub fn push_scan(&self, event: ScanEvent) {
        let _ = self.events.send(BleEvent::Scan(event));
    }

    pub fn writes(&self) -> Vec<WriteRecord> {
        self.inner.lock().unwrap().writes.clone()
    }

    pub fn set_response_delay(&self, delay: Duration) {
        self.inner.lock().unwrap().response_delay = delay;
    }

    pub fn max_in_flight(&self) -> usize {
        self.inner.lock().unwrap().max_in_flight
    }

    pub fn fail_disconnect(&self) {
        self.inner.lock().unwrap().fail_disconnect = true;
    }

    pub fn fail_connect(&self) {
        self.inner.lock().unwrap().fail_connect = true;
    }

    pub fn event_subscriber_count(&self) -> usize {
        self.events.receiver_count()
    }
}

#[async_trait::async_trait]
impl BleTransport for CannedTransport {
    async fn scan(&self, _filter: ScanFilter) -> Result<(), BleError> {
        for (id, name) in &self.devices {
            let _ = self.events.send(BleEvent::Scan(ScanEvent::Discovered {
                id: DeviceId(id.clone()),
                name: name.clone(),
                rssi: Some(-50),
            }));
        }
        Ok(())
    }

    async fn stop_scan(&self) -> Result<(), BleError> {
        Ok(())
    }

    async fn connect(&self, _id: &DeviceId) -> Result<(), BleError> {
        if self.inner.lock().unwrap().fail_connect {
            return Err(BleError::Transport("connect failed".into()));
        }
        Ok(())
    }

    async fn disconnect(&self, _id: &DeviceId) -> Result<(), BleError> {
        if self.inner.lock().unwrap().fail_disconnect {
            return Err(BleError::Transport("disconnect failed".into()));
        }
        Ok(())
    }

    async fn discover(&self, _id: &DeviceId) -> Result<Vec<CharacteristicInfo>, BleError> {
        Ok(vec![
            CharacteristicInfo {
                id: self.write,
                properties: CharacteristicProperties {
                    write: true,
                    write_without_response: false,
                    notify: true,
                },
            },
            CharacteristicInfo {
                id: self.notify,
                properties: CharacteristicProperties {
                    write: false,
                    write_without_response: false,
                    notify: true,
                },
            },
        ])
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
        let responses = {
            let mut inner = self.inner.lock().unwrap();
            inner.writes.push(WriteRecord {
                device: id.clone(),
                characteristic,
                bytes: bytes.to_vec(),
                mode,
            });
            inner.buffer.extend_from_slice(bytes);
            let delay = inner.response_delay.max(MIN_RESPONSE_DELAY);
            let mut responses = Vec::new();
            for (opcode, payload) in take_frames(&mut inner.buffer) {
                let Some(response) = response_for(opcode, &payload) else {
                    continue;
                };
                inner.in_flight += 1;
                inner.max_in_flight = inner.max_in_flight.max(inner.in_flight);
                responses.push((response, delay));
            }
            responses
        };
        for (response, delay) in responses {
            let inner = Arc::clone(&self.inner);
            let events = self.events.clone();
            let device = id.clone();
            let notify = self.notify;
            tokio::spawn(async move {
                tokio::time::sleep(delay).await;
                let _ = events.send(BleEvent::Notification {
                    device,
                    characteristic: notify,
                    bytes: response,
                });
                let mut inner = inner.lock().unwrap();
                inner.in_flight = inner.in_flight.saturating_sub(1);
            });
        }
        Ok(WriteOutcome::Complete)
    }

    fn events(&self) -> broadcast::Receiver<BleEvent> {
        self.events.subscribe()
    }
}

fn checksum(bytes: &[u8]) -> u8 {
    let sum = bytes.iter().fold(0u32, |acc, byte| acc + u32::from(*byte));
    0xFF - (sum % 256) as u8
}

fn build_frame(opcode: u16, payload: &[u8]) -> Vec<u8> {
    let len = 2 + payload.len();
    let mut out = vec![0xAA, 0x55];
    out.extend_from_slice(&(len as u16).to_be_bytes());
    out.extend_from_slice(&opcode.to_be_bytes());
    out.extend_from_slice(payload);
    out.push(checksum(&out[2..]));
    out
}

fn take_frames(buffer: &mut Vec<u8>) -> Vec<(u16, Vec<u8>)> {
    let mut frames = Vec::new();
    loop {
        let Some(start) = buffer.windows(2).position(|window| window == HEADER) else {
            // a trailing 0xAA may be the first half of a split header
            let keep = usize::from(buffer.last() == Some(&0xAA));
            let drain = buffer.len() - keep;
            buffer.drain(..drain);
            break;
        };
        if start > 0 {
            buffer.drain(..start);
        }
        if buffer.len() < 4 {
            break;
        }
        let len = u16::from_be_bytes([buffer[2], buffer[3]]) as usize;
        if !(2..=MAX_FRAME_LEN).contains(&len) {
            buffer.drain(..2);
            continue;
        }
        let total = 4 + len + 1;
        if buffer.len() < total {
            break;
        }
        if buffer[total - 1] != checksum(&buffer[2..total - 1]) {
            buffer.drain(..total);
            continue;
        }
        let opcode = u16::from_be_bytes([buffer[4], buffer[5]]);
        let payload = buffer[6..total - 1].to_vec();
        buffer.drain(..total);
        frames.push((opcode, payload));
    }
    frames
}

fn response_for(opcode: u16, payload: &[u8]) -> Option<Vec<u8>> {
    let (opcode, response) = match opcode {
        0x0000 => (0x2000, version_payload()),
        0x1004 => (0x2004, vec![0x01]),
        0x1005 => (
            0x2005,
            vec![0x02, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08],
        ),
        0x1020 => (0x2020, vec![0x01, 0x02, 0x00, 0x03]),
        0x1021 => (0x2021, vec![0x50, 0x03, 0x1E, 0x01, 0x00, 0x4B]),
        0x1031 => (0x2031, vec![0x02, 0x01, 0x02, 0x03, 0x04]),
        0x1032 => (0x2032, tone_name_payload(payload)),
        _ => return None,
    };
    Some(build_frame(opcode, &response))
}

fn version_payload() -> Vec<u8> {
    let mut out = Vec::with_capacity(55);
    out.extend_from_slice(&fixed_text("NEXG SE", 32));
    out.extend_from_slice(&fixed_text("1.0.0", 7));
    out.extend_from_slice(&fixed_text("4.3.1", 7));
    out.extend_from_slice(&fixed_text("1.0.0", 7));
    out.extend_from_slice(&fixed_text("AP", 2));
    out
}

fn tone_name_payload(payload: &[u8]) -> Vec<u8> {
    let bank = payload.get(1).copied().unwrap_or(0);
    let preset = payload.get(2).copied().unwrap_or(0);
    let name = format!("Tone {bank}-{preset}");
    let mut out = vec![0x01, bank, preset];
    out.extend_from_slice(&fixed_text(&name, 16));
    out
}

fn fixed_text(text: &str, len: usize) -> Vec<u8> {
    let mut out = vec![0u8; len];
    let bytes = text.as_bytes();
    let count = bytes.len().min(len);
    out[..count].copy_from_slice(&bytes[..count]);
    out
}
