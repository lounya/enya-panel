use crate::WriteRecord;
use enya_ble_api::{
    BleError, BleEvent, BleTransport, CharacteristicId, CharacteristicInfo,
    CharacteristicProperties, DeviceId, ScanEvent, ScanFilter, WriteMode, WriteOutcome,
};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::broadcast;

pub const NEXG_SE_DEVICE_ID: &str = "mock-nexg-se";
pub const NEXG_SE_BLE_NAME: &str = "NEXG SE System";
pub const NEXG2_DEVICE_ID: &str = "mock-nexg2";
pub const NEXG2_BLE_NAME: &str = "NEXG2 System";
pub const WRITE_UUID: &str = "0000ab0c-0000-1000-8000-00805f9b34fb";
pub const NOTIFY_UUID: &str = "0000ab0d-0000-1000-8000-00805f9b34fb";
const MIN_RESPONSE_DELAY: Duration = Duration::from_millis(10);
const MAX_FRAME_LEN: usize = 512;
const HEADER: [u8; 2] = [0xAA, 0x55];
const DEFAULT_DEVICE_NAME: &str = "NEXG SE";
const DEFAULT_MIXER: [u8; 18] = [1, 2, 0, 3, 0, 50, 0, 60, 0, 70, 0, 80, 0, 90, 0, 40, 0, 30];
const DEFAULT_TONE_SET: [u8; 5] = [2, 1, 2, 3, 4];
const DEFAULT_GLOBAL: [u8; 6] = [0x50, 0x03, 0x1E, 0x01, 0x00, 0x4B];
const DEFAULT_GUITAR_EQ: [u8; 24] = [
    1, 0, 0, 10, 0, 10, 0, 10, 0, 13, 0, 8, 0, 13, 0, 10, 0, 10, 0, 9, 0, 5, 0, 60,
];
const DEFAULT_VOICE_EQ: [u8; 24] = [
    1, 0, 0, 7, 0, 12, 0, 13, 0, 12, 0, 10, 0, 9, 0, 10, 0, 8, 0, 9, 0, 10, 0, 60,
];
const DEFAULT_BT_EQ: [u8; 24] = [
    1, 0, 0, 12, 0, 12, 0, 12, 0, 12, 0, 12, 0, 12, 0, 12, 0, 12, 0, 12, 0, 12, 0, 60,
];
const DEFAULT_VOICE_REVERB: [u8; 4] = [1, 0, 0, 50];
const DEFAULT_COMP: [u8; 12] = [0, 0, 0, 10, 0, 10, 0, 50, 0, 5, 0, 50];
const DEFAULT_DIST: [u8; 10] = [0, 0, 0, 10, 0, 30, 0, 50, 0, 100];
const DEFAULT_OCTAVE: [u8; 6] = [0, 0, 0, 100, 0, 50];
const DEFAULT_FX: [u8; 10] = [0, 0, 0, 50, 0, 60, 0, 13, 0, 75];
const DEFAULT_DRY: [u8; 4] = [1, 0, 0, 100];
const DEFAULT_DELAY: [u8; 8] = [0, 0, 1, 244, 0, 40, 0, 30];
const DEFAULT_REVERB: [u8; 12] = [1, 1, 0, 60, 0, 20, 0, 90, 0, 30, 0, 60];
const DEFAULT_CLONE_EQ: [u8; 82] = [
    0, 0, 0, 31, 0, 44, 0, 63, 0, 88, 0, 125, 0, 180, 0, 250, 1, 99, 1, 244, 2, 198, 3, 232, 5,
    120, 7, 208, 10, 240, 15, 160, 21, 224, 31, 64, 44, 36, 62, 128, 85, 240, 0, 12, 0, 12, 0, 12,
    0, 11, 0, 11, 0, 11, 0, 10, 0, 13, 0, 13, 0, 14, 0, 13, 0, 12, 0, 12, 0, 10, 0, 13, 0, 11, 0,
    10, 0, 9, 0, 11, 0, 11,
];
const DEFAULT_LAMP: [u8; 4] = [0, 255, 76, 108];
const DEFAULT_TOOLS: [u8; 8] = [1, 1, 0, 80, 12, 14, 0, 0];

#[derive(Clone, Copy, PartialEq, Eq)]
enum ResponseDisconnect {
    None,
    After,
    Instead,
}

struct Inner {
    buffer: Vec<u8>,
    writes: Vec<WriteRecord>,
    response_delay: Duration,
    in_flight: usize,
    max_in_flight: usize,
    fail_connect: bool,
    fail_disconnect: bool,
    device_name: String,
    boot_version: String,
    app_version: String,
    device_version: String,
    mixer_payload: Vec<u8>,
    console_mode_payload: Vec<u8>,
    tone_set_payload: Vec<u8>,
    tone_names: BTreeMap<(u8, u8), String>,
    tone_payloads: BTreeMap<u16, Vec<u8>>,
    clone_eq_payload: Vec<u8>,
    lamp_payload: Vec<u8>,
    tools_payload: Vec<u8>,
    global_payload: Vec<u8>,
    queued_payloads: Vec<(u16, Vec<u8>)>,
    ignored_writes: Vec<u16>,
    echo_wireless_writes: bool,
    active_state_payload: Vec<u8>,
    active_reads: usize,
    active_after_reads: Option<(usize, u8)>,
    reset_active_reads_on_next: bool,
    drop_responses: Vec<(u16, usize)>,
    response_counts: HashMap<u16, usize>,
    disconnect_after_responses: Vec<(u16, usize)>,
    disconnect_on_responses: Vec<(u16, usize)>,
    disconnect_on_next: bool,
    disconnect_after_writes: Vec<u16>,
    write_counts: HashMap<u16, usize>,
    disconnect_emits_disconnected: bool,
    hang_disconnect: bool,
    fail_disconnect_on_call: Option<usize>,
    disconnect_calls: usize,
    delay_connect: Option<Duration>,
    delay_discover: Option<Duration>,
    delay_subscribe: Option<Duration>,
    omitted_characteristics: Vec<uuid::Uuid>,
    characteristic_properties: HashMap<uuid::Uuid, CharacteristicProperties>,
    empty_discover_times: usize,
    fail_connect_once: bool,
    fail_discover_once: bool,
    fail_subscribe_once: bool,
    fail_write_on_call: Option<(BleError, usize)>,
    write_calls: usize,
    queued_console_modes: Vec<Vec<u8>>,
    tone_set_after_reads: Option<(usize, Vec<u8>)>,
    tone_set_after_write: Vec<(u16, Vec<u8>)>,
    tone_payload_after_write: Vec<(u16, u16, Vec<u8>)>,
    tone_set_reads: usize,
    response_disconnect: ResponseDisconnect,
    ignore_tone_set_writes: bool,
    ignore_tone_name_writes: bool,
    ignore_mixer_writes: bool,
    ignore_console_mode_writes: bool,
    short_mixer_after_write: bool,
    short_mixer_read_pending: bool,
    malformed_mixer_echo: bool,
    silent_mixer_writes: bool,
    delay_mixer_echo: Option<Duration>,
    delay_mixer_read: Option<Duration>,
    delay_write_chunk_once: Option<Duration>,
    fail_next_write: Option<BleError>,
}

impl Inner {
    fn new(device_name: &str) -> Self {
        Self {
            buffer: Vec::new(),
            writes: Vec::new(),
            response_delay: Duration::ZERO,
            in_flight: 0,
            max_in_flight: 0,
            fail_connect: false,
            fail_disconnect: false,
            device_name: device_name.to_string(),
            boot_version: "1.0.0".to_string(),
            app_version: "4.3.1".to_string(),
            device_version: "1.0.0".to_string(),
            mixer_payload: DEFAULT_MIXER.to_vec(),
            console_mode_payload: vec![0, 0, 0, 90],
            tone_set_payload: DEFAULT_TONE_SET.to_vec(),
            tone_names: default_tone_names(),
            tone_payloads: default_tone_payloads(),
            clone_eq_payload: DEFAULT_CLONE_EQ.to_vec(),
            lamp_payload: DEFAULT_LAMP.to_vec(),
            tools_payload: DEFAULT_TOOLS.to_vec(),
            global_payload: DEFAULT_GLOBAL.to_vec(),
            queued_payloads: Vec::new(),
            ignored_writes: Vec::new(),
            echo_wireless_writes: false,
            active_state_payload: vec![0x01],
            active_reads: 0,
            active_after_reads: None,
            reset_active_reads_on_next: false,
            drop_responses: Vec::new(),
            response_counts: HashMap::new(),
            disconnect_after_responses: Vec::new(),
            disconnect_on_responses: Vec::new(),
            disconnect_on_next: false,
            disconnect_after_writes: Vec::new(),
            write_counts: HashMap::new(),
            disconnect_emits_disconnected: false,
            hang_disconnect: false,
            fail_disconnect_on_call: None,
            disconnect_calls: 0,
            delay_connect: None,
            delay_discover: None,
            delay_subscribe: None,
            omitted_characteristics: Vec::new(),
            characteristic_properties: HashMap::new(),
            empty_discover_times: 0,
            fail_connect_once: false,
            fail_discover_once: false,
            fail_subscribe_once: false,
            fail_write_on_call: None,
            write_calls: 0,
            queued_console_modes: Vec::new(),
            tone_set_after_reads: None,
            tone_set_after_write: Vec::new(),
            tone_payload_after_write: Vec::new(),
            tone_set_reads: 0,
            response_disconnect: ResponseDisconnect::None,
            ignore_tone_set_writes: false,
            ignore_tone_name_writes: false,
            ignore_mixer_writes: false,
            ignore_console_mode_writes: false,
            short_mixer_after_write: false,
            short_mixer_read_pending: false,
            malformed_mixer_echo: false,
            silent_mixer_writes: false,
            delay_mixer_echo: None,
            delay_mixer_read: None,
            delay_write_chunk_once: None,
            fail_next_write: None,
        }
    }
}

#[derive(Clone)]
pub struct CannedTransport {
    inner: Arc<Mutex<Inner>>,
    events: broadcast::Sender<BleEvent>,
    devices: Vec<(String, Option<String>)>,
    write: CharacteristicId,
    notify: CharacteristicId,
}

impl CannedTransport {
    pub fn nexg_se() -> Self {
        Self::with_device_name(
            vec![(
                NEXG_SE_DEVICE_ID.to_string(),
                Some(NEXG_SE_BLE_NAME.to_string()),
            )],
            "NEXG SE",
        )
    }

    pub fn nexg2() -> Self {
        Self::with_device_name(
            vec![(
                NEXG2_DEVICE_ID.to_string(),
                Some(NEXG2_BLE_NAME.to_string()),
            )],
            "NEXG2",
        )
    }

    pub fn nexg_se_identity() -> Self {
        let transport = Self::with_identity("ENYA_NEXG_SE");
        transport.inner.lock().unwrap().global_payload = vec![0x08, 0x3c, 0x1e, 0x00, 0x01, 0x02];
        transport
    }

    pub fn nexg_se_factory() -> Self {
        let transport = Self::with_device_name(
            vec![(
                NEXG_SE_DEVICE_ID.to_string(),
                Some(NEXG_SE_BLE_NAME.to_string()),
            )],
            "ENYA_NEXG_SE",
        );
        {
            let mut inner = transport.inner.lock().unwrap();
            inner.boot_version = "V1.0.0".to_string();
            inner.app_version = "V1.0.4".to_string();
            inner.device_version = "V0.0.5".to_string();
        }
        transport
    }

    pub fn with_device_version(self, version: &str) -> Self {
        self.inner.lock().unwrap().device_version = version.to_string();
        self
    }

    // Keeps the advertised devices so the profile still resolves, while the
    // version reply carries a different name for the device gate.
    pub fn with_version_name(self, name: &str) -> Self {
        self.inner.lock().unwrap().device_name = name.to_string();
        self
    }

    pub fn with_identity(device_name: &str) -> Self {
        // The physical NEXG SE advertises the NEXG2 BLE name, so the service
        // resolves the verified nexg2/0 profile.
        Self::with_device_name(
            vec![(
                NEXG2_DEVICE_ID.to_string(),
                Some(NEXG2_BLE_NAME.to_string()),
            )],
            device_name,
        )
    }

    pub fn with_devices(devices: Vec<(String, Option<String>)>) -> Self {
        Self::with_device_name(devices, DEFAULT_DEVICE_NAME)
    }

    fn with_device_name(devices: Vec<(String, Option<String>)>, device_name: &str) -> Self {
        let (events, _) = broadcast::channel(8);
        Self {
            inner: Arc::new(Mutex::new(Inner::new(device_name))),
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

    pub fn disconnect_count(&self) -> usize {
        self.inner.lock().unwrap().disconnect_calls
    }

    pub fn fail_connect(&self) {
        self.inner.lock().unwrap().fail_connect = true;
    }

    pub fn event_subscriber_count(&self) -> usize {
        self.events.receiver_count()
    }

    pub fn drop_nth_response(&self, request_opcode: u16, n: usize) {
        self.inner
            .lock()
            .unwrap()
            .drop_responses
            .push((request_opcode, n));
    }

    pub fn drop_response_once(&self, request_opcode: u16) {
        let mut inner = self.inner.lock().unwrap();
        // The next response, not ordinal 1: callers register this after
        // connect's resync already read the opcode.
        let next = inner
            .response_counts
            .get(&request_opcode)
            .copied()
            .unwrap_or(0)
            + 1;
        inner.drop_responses.push((request_opcode, next));
    }

    pub fn response_count(&self, request_opcode: u16) -> usize {
        self.inner
            .lock()
            .unwrap()
            .response_counts
            .get(&request_opcode)
            .copied()
            .unwrap_or(0)
    }

    pub fn disconnect_after_nth_response(&self, request_opcode: u16, n: usize) {
        self.inner
            .lock()
            .unwrap()
            .disconnect_after_responses
            .push((request_opcode, n));
    }

    pub fn disconnect_on_nth_response(&self, request_opcode: u16, n: usize) {
        self.inner
            .lock()
            .unwrap()
            .disconnect_on_responses
            .push((request_opcode, n));
    }

    pub fn disconnect_on_next_response(&self) {
        self.inner.lock().unwrap().disconnect_on_next = true;
    }

    pub fn disconnect_after_write(&self, request_opcode: u16) {
        self.inner
            .lock()
            .unwrap()
            .disconnect_after_writes
            .push(request_opcode);
    }

    pub fn disconnect_emits_disconnected(&self) {
        self.inner.lock().unwrap().disconnect_emits_disconnected = true;
    }

    pub fn hang_disconnect(&self) {
        self.inner.lock().unwrap().hang_disconnect = true;
    }

    pub fn fail_disconnect_on_call(&self, n: usize) {
        self.inner.lock().unwrap().fail_disconnect_on_call = Some(n);
    }

    pub fn delay_connect(&self, delay: Duration) {
        self.inner.lock().unwrap().delay_connect = Some(delay);
    }

    pub fn delay_discover(&self, delay: Duration) {
        self.inner.lock().unwrap().delay_discover = Some(delay);
    }

    pub fn delay_subscribe(&self, delay: Duration) {
        self.inner.lock().unwrap().delay_subscribe = Some(delay);
    }

    pub fn omit_characteristic(&self, uuid: &str) {
        self.inner
            .lock()
            .unwrap()
            .omitted_characteristics
            .push(uuid::Uuid::parse_str(uuid).expect("valid uuid"));
    }

    pub fn set_characteristic_properties(&self, uuid: &str, properties: CharacteristicProperties) {
        self.inner
            .lock()
            .unwrap()
            .characteristic_properties
            .insert(uuid::Uuid::parse_str(uuid).expect("valid uuid"), properties);
    }

    pub fn empty_discover_times(&self, times: usize) {
        self.inner.lock().unwrap().empty_discover_times = times;
    }

    pub fn fail_connect_once(&self) {
        self.inner.lock().unwrap().fail_connect_once = true;
    }

    pub fn fail_discover_once(&self) {
        self.inner.lock().unwrap().fail_discover_once = true;
    }

    pub fn fail_subscribe_once(&self) {
        self.inner.lock().unwrap().fail_subscribe_once = true;
    }

    pub fn push_notification(&self, bytes: Vec<u8>) {
        let _ = self.events.send(BleEvent::Notification {
            device: DeviceId("mock".into()),
            characteristic: self.notify,
            bytes,
        });
    }

    pub fn emit_disconnected(&self) {
        let _ = self.events.send(BleEvent::Disconnected {
            device: DeviceId("mock".into()),
        });
    }

    pub fn set_mixer_payload(&self, payload: Vec<u8>) {
        self.inner.lock().unwrap().mixer_payload = payload;
    }

    pub fn set_console_mode_payload(&self, payload: Vec<u8>) {
        self.inner.lock().unwrap().console_mode_payload = payload;
    }

    pub fn queue_console_mode_payload(&self, payload: Vec<u8>) {
        self.inner
            .lock()
            .unwrap()
            .queued_console_modes
            .push(payload);
    }

    pub fn set_tone_set_payload_after_reads(&self, reads: usize, payload: Vec<u8>) {
        let mut inner = self.inner.lock().unwrap();
        inner.tone_set_reads = 0;
        inner.tone_set_after_reads = Some((reads, payload));
    }

    pub fn set_tone_set_payload_after_write(&self, opcode: u16, payload: Vec<u8>) {
        self.inner
            .lock()
            .unwrap()
            .tone_set_after_write
            .push((opcode, payload));
    }

    pub fn set_tone_payload_after_write(
        &self,
        write_opcode: u16,
        read_opcode: u16,
        payload: Vec<u8>,
    ) {
        self.inner.lock().unwrap().tone_payload_after_write.push((
            write_opcode,
            read_opcode,
            payload,
        ));
    }

    pub fn set_tone_name(&self, bank: u8, preset: u8, name: &str) {
        self.inner
            .lock()
            .unwrap()
            .tone_names
            .insert((bank, preset), name.to_string());
    }

    pub fn set_tone_payload(&self, opcode: u16, payload: Vec<u8>) {
        self.inner
            .lock()
            .unwrap()
            .tone_payloads
            .insert(opcode, payload);
    }

    pub fn set_clone_eq_payload(&self, payload: Vec<u8>) {
        self.inner.lock().unwrap().clone_eq_payload = payload;
    }

    pub fn set_lamp_payload(&self, payload: Vec<u8>) {
        self.inner.lock().unwrap().lamp_payload = payload;
    }

    pub fn set_tools_payload(&self, payload: Vec<u8>) {
        self.inner.lock().unwrap().tools_payload = payload;
    }

    pub fn set_global_payload(&self, payload: Vec<u8>) {
        self.inner.lock().unwrap().global_payload = payload;
    }

    pub fn queue_tone_payload(&self, opcode: u16, payload: Vec<u8>) {
        self.inner
            .lock()
            .unwrap()
            .queued_payloads
            .push((opcode, payload));
    }

    pub fn ignore_write_once(&self, request_opcode: u16) {
        self.inner
            .lock()
            .unwrap()
            .ignored_writes
            .push(request_opcode);
    }

    pub fn echo_wireless_writes(&self) {
        self.inner.lock().unwrap().echo_wireless_writes = true;
    }

    pub fn set_active_state(&self, state: u8) {
        self.inner.lock().unwrap().active_state_payload = vec![state];
    }

    pub fn set_active_state_after_reads(&self, reads: usize, state: u8) {
        let mut inner = self.inner.lock().unwrap();
        inner.active_reads = 0;
        inner.active_after_reads = Some((reads, state));
    }

    pub fn ignore_mixer_writes(&self) {
        self.inner.lock().unwrap().ignore_mixer_writes = true;
    }

    pub fn ignore_console_mode_writes(&self) {
        self.inner.lock().unwrap().ignore_console_mode_writes = true;
    }

    pub fn ignore_tone_set_writes(&self) {
        self.inner.lock().unwrap().ignore_tone_set_writes = true;
    }

    pub fn ignore_tone_name_writes(&self) {
        self.inner.lock().unwrap().ignore_tone_name_writes = true;
    }

    pub fn short_mixer_after_write(&self) {
        self.inner.lock().unwrap().short_mixer_after_write = true;
    }

    pub fn malformed_mixer_echo(&self) {
        self.inner.lock().unwrap().malformed_mixer_echo = true;
    }

    pub fn silent_mixer_writes(&self) {
        self.inner.lock().unwrap().silent_mixer_writes = true;
    }

    pub fn delay_mixer_echo(&self, delay: Duration) {
        self.inner.lock().unwrap().delay_mixer_echo = Some(delay);
    }

    pub fn delay_mixer_read(&self, delay: Duration) {
        self.inner.lock().unwrap().delay_mixer_read = Some(delay);
    }

    pub fn delay_write_chunk_once(&self, delay: Duration) {
        self.inner.lock().unwrap().delay_write_chunk_once = Some(delay);
    }

    pub fn fail_next_write(&self) {
        self.fail_next_write_with(BleError::Transport("write failed".into()));
    }

    pub fn fail_next_write_with(&self, error: BleError) {
        self.inner.lock().unwrap().fail_next_write = Some(error);
    }

    pub fn fail_write_with_on_call(&self, error: BleError, n: usize) {
        let mut inner = self.inner.lock().unwrap();
        inner.write_calls = 0;
        inner.fail_write_on_call = Some((error, n));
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

    async fn connect(&self, id: &DeviceId) -> Result<(), BleError> {
        let delay = self.inner.lock().unwrap().delay_connect;
        if let Some(delay) = delay {
            tokio::time::sleep(delay).await;
        }
        let mut inner = self.inner.lock().unwrap();
        if inner.fail_connect_once {
            inner.fail_connect_once = false;
            return Err(BleError::DeviceNotFound(id.clone()));
        }
        if inner.fail_connect {
            return Err(BleError::Transport("connect failed".into()));
        }
        // the resync read is consumed by the session handshake, not by a preset action
        inner.active_reads = 0;
        inner.reset_active_reads_on_next = true;
        Ok(())
    }

    async fn disconnect(&self, _id: &DeviceId) -> Result<(), BleError> {
        if self.inner.lock().unwrap().hang_disconnect {
            std::future::pending::<()>().await;
        }
        let (fail_on_call, emit) = {
            let mut inner = self.inner.lock().unwrap();
            inner.disconnect_calls += 1;
            let fail_on_call = inner.fail_disconnect_on_call == Some(inner.disconnect_calls);
            if fail_on_call {
                inner.fail_disconnect_on_call = None;
            }
            (fail_on_call, inner.disconnect_emits_disconnected)
        };
        if fail_on_call || self.inner.lock().unwrap().fail_disconnect {
            return Err(BleError::Transport("disconnect failed".into()));
        }
        if emit {
            self.emit_disconnected();
        }
        Ok(())
    }

    async fn discover(&self, id: &DeviceId) -> Result<Vec<CharacteristicInfo>, BleError> {
        let delay = self.inner.lock().unwrap().delay_discover;
        if let Some(delay) = delay {
            tokio::time::sleep(delay).await;
        }
        let mut inner = self.inner.lock().unwrap();
        if inner.fail_discover_once {
            inner.fail_discover_once = false;
            return Err(BleError::DeviceNotFound(id.clone()));
        }
        if inner.empty_discover_times > 0 {
            inner.empty_discover_times -= 1;
            return Ok(Vec::new());
        }
        let mut characteristics = vec![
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
        ];
        characteristics.retain(|info| !inner.omitted_characteristics.contains(&info.id.0));
        for info in &mut characteristics {
            if let Some(properties) = inner.characteristic_properties.get(&info.id.0) {
                info.properties = *properties;
            }
        }
        Ok(characteristics)
    }

    async fn subscribe(
        &self,
        id: &DeviceId,
        _characteristic: CharacteristicId,
    ) -> Result<(), BleError> {
        let delay = self.inner.lock().unwrap().delay_subscribe;
        if let Some(delay) = delay {
            tokio::time::sleep(delay).await;
        }
        let mut inner = self.inner.lock().unwrap();
        if inner.fail_subscribe_once {
            inner.fail_subscribe_once = false;
            return Err(BleError::DeviceNotFound(id.clone()));
        }
        Ok(())
    }

    async fn write_chunk(
        &self,
        id: &DeviceId,
        characteristic: CharacteristicId,
        bytes: &[u8],
        mode: WriteMode,
    ) -> Result<WriteOutcome, BleError> {
        let (responses, disconnects, disconnect_after_write) = {
            let mut inner = self.inner.lock().unwrap();
            inner.write_calls += 1;
            if let Some(error) = inner.fail_next_write.take() {
                return Err(error);
            }
            let fail_on_call = inner
                .fail_write_on_call
                .as_ref()
                .is_some_and(|(_, n)| *n == inner.write_calls);
            if fail_on_call {
                let (error, _) = inner.fail_write_on_call.take().expect("checked above");
                return Err(error);
            }
            inner.writes.push(WriteRecord {
                device: id.clone(),
                characteristic,
                bytes: bytes.to_vec(),
                mode,
            });
            inner.buffer.extend_from_slice(bytes);
            let mut responses = Vec::new();
            let mut disconnects = 0usize;
            let mut disconnect_after_write = false;
            for (opcode, payload) in take_frames(&mut inner.buffer) {
                *inner.write_counts.entry(opcode).or_insert(0) += 1;
                if let Some(index) = inner
                    .disconnect_after_writes
                    .iter()
                    .position(|target| *target == opcode)
                {
                    inner.disconnect_after_writes.remove(index);
                    disconnect_after_write = true;
                }
                let response = response_for(&mut inner, opcode, &payload);
                let disconnect = inner.response_disconnect;
                inner.response_disconnect = ResponseDisconnect::None;
                match response {
                    Some((response, delay)) => {
                        inner.in_flight += 1;
                        inner.max_in_flight = inner.max_in_flight.max(inner.in_flight);
                        responses.push((response, delay, disconnect == ResponseDisconnect::After));
                    }
                    None if disconnect == ResponseDisconnect::Instead => {
                        disconnects += 1;
                    }
                    None => {}
                }
            }
            (responses, disconnects, disconnect_after_write)
        };
        // One-shot: the write is already recorded, so the caller can observe the
        // chunk in flight while the worker sleeps.
        let delay = self.inner.lock().unwrap().delay_write_chunk_once.take();
        if let Some(delay) = delay {
            tokio::time::sleep(delay).await;
        }
        for (response, delay, disconnect_after) in responses {
            let inner = Arc::clone(&self.inner);
            let events = self.events.clone();
            let device = id.clone();
            let notify = self.notify;
            tokio::spawn(async move {
                tokio::time::sleep(delay.max(MIN_RESPONSE_DELAY)).await;
                let _ = events.send(BleEvent::Notification {
                    device: device.clone(),
                    characteristic: notify,
                    bytes: response,
                });
                let mut inner = inner.lock().unwrap();
                inner.in_flight = inner.in_flight.saturating_sub(1);
                drop(inner);
                if disconnect_after {
                    let _ = events.send(BleEvent::Disconnected { device });
                }
            });
        }
        for _ in 0..disconnects {
            let events = self.events.clone();
            let device = id.clone();
            tokio::spawn(async move {
                tokio::time::sleep(MIN_RESPONSE_DELAY).await;
                let _ = events.send(BleEvent::Disconnected { device });
            });
        }
        if disconnect_after_write {
            let events = self.events.clone();
            let device = id.clone();
            tokio::spawn(async move {
                tokio::time::sleep(MIN_RESPONSE_DELAY).await;
                let _ = events.send(BleEvent::Disconnected { device });
            });
        }
        Ok(WriteOutcome::Complete)
    }

    fn events(&self) -> broadcast::Receiver<BleEvent> {
        self.events.subscribe()
    }
}

fn default_tone_names() -> BTreeMap<(u8, u8), String> {
    let mut names = BTreeMap::new();
    for bank in 0..4 {
        for preset in 0..5 {
            names.insert((bank, preset), format!("Tone {bank}-{preset}"));
        }
    }
    names
}

fn default_tone_payloads() -> BTreeMap<u16, Vec<u8>> {
    let mut payloads = BTreeMap::new();
    payloads.insert(0x1011, DEFAULT_GUITAR_EQ.to_vec());
    payloads.insert(0x1012, DEFAULT_COMP.to_vec());
    payloads.insert(0x1013, DEFAULT_DIST.to_vec());
    payloads.insert(0x1014, DEFAULT_OCTAVE.to_vec());
    payloads.insert(0x1015, DEFAULT_FX.to_vec());
    payloads.insert(0x1016, DEFAULT_DRY.to_vec());
    payloads.insert(0x1017, DEFAULT_DELAY.to_vec());
    payloads.insert(0x1018, DEFAULT_REVERB.to_vec());
    payloads.insert(0x1025, DEFAULT_VOICE_REVERB.to_vec());
    payloads.insert(0x1026, DEFAULT_VOICE_EQ.to_vec());
    payloads.insert(0x1027, DEFAULT_BT_EQ.to_vec());
    payloads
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

fn response_for(inner: &mut Inner, opcode: u16, payload: &[u8]) -> Option<(Vec<u8>, Duration)> {
    let count = inner.response_counts.entry(opcode).or_insert(0);
    *count += 1;
    let count = *count;
    inner.response_disconnect = ResponseDisconnect::None;
    let response = build_response(inner, opcode, payload);
    apply_write_hooks(inner, opcode);
    if let Some(index) = inner
        .drop_responses
        .iter()
        .position(|(dropped, nth)| *dropped == opcode && *nth == count)
    {
        inner.drop_responses.remove(index);
        return None;
    }
    response.as_ref()?;
    if inner.disconnect_on_next {
        inner.disconnect_on_next = false;
        inner.response_disconnect = ResponseDisconnect::Instead;
        return None;
    }
    if let Some(index) = inner
        .disconnect_on_responses
        .iter()
        .position(|(target, nth)| *target == opcode && *nth == count)
    {
        inner.disconnect_on_responses.remove(index);
        inner.response_disconnect = ResponseDisconnect::Instead;
        return None;
    }
    if let Some(index) = inner
        .disconnect_after_responses
        .iter()
        .position(|(target, nth)| *target == opcode && *nth == count)
    {
        inner.disconnect_after_responses.remove(index);
        inner.response_disconnect = ResponseDisconnect::After;
    }
    response
}

fn apply_write_hooks(inner: &mut Inner, opcode: u16) {
    if let Some(index) = inner
        .tone_set_after_write
        .iter()
        .position(|(write, _)| *write == opcode)
    {
        let (_, payload) = inner.tone_set_after_write.remove(index);
        inner.tone_set_payload = payload;
    }
    if let Some(index) = inner
        .tone_payload_after_write
        .iter()
        .position(|(write, _, _)| *write == opcode)
    {
        let (_, read, payload) = inner.tone_payload_after_write.remove(index);
        inner.tone_payloads.insert(read, payload);
    }
}

fn build_response(inner: &mut Inner, opcode: u16, payload: &[u8]) -> Option<(Vec<u8>, Duration)> {
    let delay = inner.response_delay;
    if let Some(index) = inner
        .ignored_writes
        .iter()
        .position(|ignored| *ignored == opcode)
    {
        inner.ignored_writes.remove(index);
        return echo_response(opcode, payload, delay);
    }
    match opcode {
        0x0000 => Some((build_frame(0x2000, &version_payload(inner)), delay)),
        0x1004 => {
            if inner.reset_active_reads_on_next {
                inner.reset_active_reads_on_next = false;
                inner.active_reads = 0;
            } else {
                inner.active_reads += 1;
            }
            let state = match inner.active_after_reads {
                Some((reads, state)) if inner.active_reads > reads => vec![state],
                _ => inner.active_state_payload.clone(),
            };
            Some((build_frame(0x2004, &state), delay))
        }
        0x1005 => Some((
            build_frame(
                0x2005,
                &[0x02, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08],
            ),
            delay,
        )),
        0x1020 => {
            let payload = if inner.short_mixer_read_pending {
                inner.short_mixer_read_pending = false;
                inner.mixer_payload[..4].to_vec()
            } else {
                inner.mixer_payload.clone()
            };
            let delay = inner.delay_mixer_read.unwrap_or(delay);
            Some((build_frame(0x2020, &payload), delay))
        }
        0x1019 => {
            let payload = if let Some(queued) = inner.queued_console_modes.pop() {
                queued
            } else {
                inner.console_mode_payload.clone()
            };
            Some((build_frame(0x2019, &payload), delay))
        }
        0x0019 => {
            if !inner.ignore_console_mode_writes && payload.len() >= 4 {
                inner.console_mode_payload = payload[..4].to_vec();
            }
            Some((
                build_frame(0x2019, &inner.console_mode_payload.clone()),
                delay,
            ))
        }
        0x1011..=0x1018 => {
            let payload = inner
                .tone_payloads
                .get(&opcode)
                .cloned()
                .unwrap_or_default();
            queued_read(inner, opcode, opcode + 0x1000, payload)
        }
        0x101A => {
            let payload = inner.clone_eq_payload.clone();
            queued_read(inner, 0x101A, 0x201A, payload)
        }
        0x1021 => {
            let payload = inner.global_payload.clone();
            queued_read(inner, 0x1021, 0x2021, payload)
        }
        0x1022 => {
            let payload = inner.lamp_payload.clone();
            queued_read(inner, 0x1022, 0x2022, payload)
        }
        0x1025..=0x1027 => {
            let payload = inner
                .tone_payloads
                .get(&opcode)
                .cloned()
                .unwrap_or_default();
            queued_read(inner, opcode, opcode + 0x1000, payload)
        }
        0x1028 => {
            let payload = inner.tools_payload.clone();
            queued_read(inner, 0x1028, 0x2028, payload)
        }
        0x1024 => Some((build_frame(0x2024, &[0x02, 0x00]), delay)),
        0x1029 => Some((build_frame(0x2029, &[0x01]), delay)),
        0x1031 => {
            inner.tone_set_reads += 1;
            let reads = inner.tone_set_reads;
            let payload = inner.tone_set_payload.clone();
            let replace = match &inner.tone_set_after_reads {
                Some((after, next)) if *after == reads => Some(next.clone()),
                _ => None,
            };
            if let Some(next) = replace {
                inner.tone_set_payload = next;
                inner.tone_set_after_reads = None;
            }
            Some((build_frame(0x2031, &payload), delay))
        }
        0x1032 => Some((
            build_frame(0x2032, &tone_name_payload(inner, payload)),
            delay,
        )),
        0x0011..=0x0018 => {
            let stored = if opcode == 0x0015 {
                let mut padded = payload.to_vec();
                padded.resize(10, 0);
                padded
            } else {
                payload.to_vec()
            };
            inner.tone_payloads.insert(opcode + 0x1000, stored);
            echo_response(opcode, payload, delay)
        }
        0x001A => {
            inner.clone_eq_payload = payload.to_vec();
            echo_response(opcode, payload, delay)
        }
        0x0021 => {
            let mut next = inner.global_payload.clone();
            let count = payload.len().min(5).min(next.len());
            next[..count].copy_from_slice(&payload[..count]);
            inner.global_payload = next;
            echo_response(opcode, payload, delay)
        }
        0x0022 => {
            inner.lamp_payload = payload.to_vec();
            echo_response(opcode, payload, delay)
        }
        0x0024 => {
            if inner.echo_wireless_writes {
                echo_response(opcode, payload, delay)
            } else {
                None
            }
        }
        0x0025..=0x0027 => {
            inner
                .tone_payloads
                .insert(opcode + 0x1000, payload.to_vec());
            echo_response(opcode, payload, delay)
        }
        0x0028 => {
            let mut next = vec![0u8; 8];
            let count = payload.len().min(6);
            next[..count].copy_from_slice(&payload[..count]);
            inner.tools_payload = next;
            echo_response(opcode, payload, delay)
        }
        0x0020 => mixer_write_response(inner, payload),
        0x0031 => {
            if !inner.ignore_tone_set_writes {
                inner.tone_set_payload = payload.to_vec();
            }
            Some((build_frame(0x2031, payload), delay))
        }
        0x0032 => {
            if !inner.ignore_tone_name_writes {
                save_tone_name(inner, payload);
            }
            Some((build_frame(0x2032, payload), delay))
        }
        0x0023 => None,
        _ => None,
    }
}

fn echo_response(opcode: u16, payload: &[u8], delay: Duration) -> Option<(Vec<u8>, Duration)> {
    Some((build_frame(opcode + 0x2000, payload), delay))
}

fn queued_read(
    inner: &mut Inner,
    opcode: u16,
    response_opcode: u16,
    fallback: Vec<u8>,
) -> Option<(Vec<u8>, Duration)> {
    let index = inner
        .queued_payloads
        .iter()
        .position(|(queued, _)| *queued == opcode);
    let payload = match index {
        Some(index) => inner.queued_payloads.remove(index).1,
        None => fallback,
    };
    Some((build_frame(response_opcode, &payload), inner.response_delay))
}

fn mixer_write_response(inner: &mut Inner, payload: &[u8]) -> Option<(Vec<u8>, Duration)> {
    if inner.short_mixer_after_write {
        inner.short_mixer_after_write = false;
        inner.short_mixer_read_pending = true;
    } else if !inner.ignore_mixer_writes {
        let mut next = payload.to_vec();
        if next.len() == 18
            && let Some(header) = inner.mixer_payload.first()
        {
            // The 18-byte header is not the sound console switch; the device
            // keeps its current value (verified on a NEXG SE V0.0.5).
            next[0] = *header;
        }
        inner.mixer_payload = next;
    }
    let malformed = inner.malformed_mixer_echo;
    if malformed {
        inner.malformed_mixer_echo = false;
    }
    let response = if malformed {
        payload[..payload.len().min(5)].to_vec()
    } else {
        payload.to_vec()
    };
    // A silent write suppresses the immediate ack, but ignore_mixer_writes still
    // answers with the request echo so the ack and the read-back disagree.
    if inner.silent_mixer_writes && !inner.ignore_mixer_writes && inner.delay_mixer_echo.is_none() {
        return None;
    }
    let delay = inner.delay_mixer_echo.unwrap_or(inner.response_delay);
    Some((build_frame(0x2020, &response), delay))
}

fn save_tone_name(inner: &mut Inner, payload: &[u8]) {
    let bank = payload.get(1).copied().unwrap_or(0);
    let preset = payload.get(2).copied().unwrap_or(0);
    let name = payload
        .get(3..19)
        .map(|bytes| {
            String::from_utf8_lossy(bytes)
                .trim_end_matches('\0')
                .to_string()
        })
        .unwrap_or_default();
    inner.tone_names.insert((bank, preset), name);
}

fn tone_name_payload(inner: &Inner, payload: &[u8]) -> Vec<u8> {
    let bank = payload.get(1).copied().unwrap_or(0);
    let preset = payload.get(2).copied().unwrap_or(0);
    let name = inner
        .tone_names
        .get(&(bank, preset))
        .cloned()
        .unwrap_or_default();
    let mut out = vec![0x01, bank, preset];
    out.extend_from_slice(&fixed_text(&name, 16));
    out
}

fn version_payload(inner: &Inner) -> Vec<u8> {
    let mut out = Vec::with_capacity(55);
    out.extend_from_slice(&fixed_text(&inner.device_name, 32));
    out.extend_from_slice(&fixed_text(&inner.boot_version, 7));
    out.extend_from_slice(&fixed_text(&inner.app_version, 7));
    out.extend_from_slice(&fixed_text(&inner.device_version, 7));
    out.extend_from_slice(&fixed_text("AP", 2));
    out
}

fn fixed_text(text: &str, len: usize) -> Vec<u8> {
    let mut out = vec![0u8; len];
    let bytes = text.as_bytes();
    let count = bytes.len().min(len);
    out[..count].copy_from_slice(&bytes[..count]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tone_set_after_reads_updates_the_stored_payload_once() {
        let mut inner = Inner::new("NEXG SE");
        let second = vec![0, 1, 3, 4, 5];
        inner.tone_set_after_reads = Some((1, second.clone()));
        inner.tone_set_reads = 0;

        let (first, _) = response_for(&mut inner, 0x1031, &[]).unwrap();
        let mut first = first;
        assert_eq!(
            take_frames(&mut first),
            vec![(0x2031, DEFAULT_TONE_SET.to_vec())]
        );

        let (re_read, _) = response_for(&mut inner, 0x1031, &[]).unwrap();
        let mut re_read = re_read;
        assert_eq!(take_frames(&mut re_read), vec![(0x2031, second)]);
        assert!(inner.tone_set_after_reads.is_none());

        let written = vec![3, 2, 1, 0, 4];
        let _ = response_for(&mut inner, 0x0031, &written).unwrap();
        let (read_back, _) = response_for(&mut inner, 0x1031, &[]).unwrap();
        let mut read_back = read_back;
        assert_eq!(take_frames(&mut read_back), vec![(0x2031, written)]);
    }

    #[test]
    fn nth_response_hooks_stay_absolute_and_drop_once_takes_the_next() {
        let transport = CannedTransport::nexg_se();
        for _ in 0..5 {
            let mut inner = transport.inner.lock().unwrap();
            assert!(response_for(&mut inner, 0x1031, &[]).is_some());
        }

        transport.drop_nth_response(0x1031, 2);
        let mut inner = transport.inner.lock().unwrap();
        assert!(
            response_for(&mut inner, 0x1031, &[]).is_some(),
            "an already-passed ordinal must not retarget the next response"
        );
        drop(inner);

        transport.drop_response_once(0x1031);
        let mut inner = transport.inner.lock().unwrap();
        assert!(
            response_for(&mut inner, 0x1031, &[]).is_none(),
            "drop_response_once must drop the next response"
        );
    }
}
