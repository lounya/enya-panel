use crate::capability::{build_capability_views, is_stage3_id, is_tools_id};
use crate::config::ServiceConfig;
use crate::error::ServiceError;
use crate::factory::{
    FactoryCatalog, FactoryPresetDevice, FactoryPresetsInfo, FactoryRestoreResult,
    validate_factory_tone,
};
use crate::get::command_for;
use crate::library::{Library, LibraryError, NewLibraryPreset};
use enya_ble_api::transport::TimeoutTransport;
use enya_ble_api::{
    BleError, BleEvent, BleTransport, CharacteristicId, DeviceId, ScanEvent, ScanFilter,
};
use enya_client::{
    ApiErrorDetails, ApiValue, CapabilitiesInfo, CapabilityValue, CapabilityView, CloneEqSnapshot,
    DeviceInfo, DeviceSelector, DeviceSummary, LibraryCapabilitiesInfo, LibraryImportResult,
    LibraryPreset, LibraryPresetSummary, LibrarySource, PresetPushResult, ProfileSource,
    StateIssue, StateIssueReason, StateSnapshot, ToneScreenSnapshot, ToneSnapshot, ToolsSnapshot,
};
use enya_core::{
    CapabilityBinding, CapabilityId, CapabilityKind, CloneEqState, Command, CommandId,
    CommandParams, CompState, DelayState, DeviceProfile, DeviceState, DistState, DryState,
    EnyaGuitarDeviceEnum, EqState, Event, FxState, GlobalSettings, LampState, OctaveState,
    ProfileId, ProfileStore, ReverbState, SafetyLevel, SoundConsoleModeState, SoundConsoleState,
    StatePath, ToneNameState, ToneSetState, ToneState, ToolsState, VoiceReverbState,
    state_paths_for,
};
use enya_protocol::codec::nexg2::Nexg2Codec;
use enya_protocol::command_map::nexg2::Nexg2CommandMap;
use enya_protocol::command_map::{CommandSpec, SwitchPolicy, ToneMode};
use enya_protocol::executor::{Executor, ExecutorConfig, PlanExecutor};
use enya_protocol::link::{LinkConfig, LinkError, LinkEvent, LinkHandle, LinkTask};
use enya_protocol::plan::{CommandPlan, PlanError, PlanOutcome, PlanStep};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Mutex as AsyncMutex;
use tokio::sync::broadcast;
use tokio::time::Instant;

const MAX_SCAN_TIMEOUT: Duration = Duration::from_secs(30);
const BUSY_RETRY_DELAY: Duration = Duration::from_millis(10);
const MIXER_WRITE_SETTLE: Duration = Duration::from_secs(4);
const GATT_REDISCOVER_DELAY: Duration = Duration::from_millis(200);
const STAGE3_DEVICE_NAME: &str = "ENYA_NEXG_SE";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceStatus {
    pub connected: bool,
    pub device: Option<DeviceSummary>,
}

pub struct Service {
    transport: Arc<dyn BleTransport>,
    config: ServiceConfig,
    command_map: Arc<Nexg2CommandMap>,
    factory_catalog: Result<FactoryCatalog, String>,
    profiles: ProfileStore,
    session: AsyncMutex<SessionSlot>,
    scan_guard: AsyncMutex<()>,
    connecting: AtomicBool,
    last_scan: Mutex<Vec<DeviceSummary>>,
    status: Mutex<ServiceStatus>,
    library: Mutex<LibrarySlot>,
    transfer_in_progress: AtomicBool,
}

#[derive(Default)]
struct SessionSlot {
    session: Option<DeviceSession>,
    state: DeviceState,
    preset_cache: PresetCache,
    link_events: Option<broadcast::Receiver<LinkEvent>>,
    needs_resync: bool,
}

enum LibrarySlot {
    Ready(Library),
    Unavailable { reason: String, message: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drain {
    Clean,
    Trigger,
}

#[derive(Debug, Default)]
pub struct PresetCache {
    names: BTreeMap<(u8, u8), String>,
}

impl PresetCache {
    pub fn replace(&mut self, names: BTreeMap<(u8, u8), String>) {
        self.names = names;
    }

    pub fn get(&self, bank: u8, preset: u8) -> Option<&str> {
        self.names.get(&(bank, preset)).map(String::as_str)
    }

    pub fn insert(&mut self, bank: u8, preset: u8, name: String) {
        self.names.insert((bank, preset), name);
    }

    pub fn remove(&mut self, bank: u8, preset: u8) {
        self.names.remove(&(bank, preset));
    }

    pub fn to_vec(&self) -> Vec<ToneNameState> {
        self.names
            .iter()
            .map(|((bank, preset), name)| ToneNameState {
                bank: *bank,
                preset: *preset,
                name: name.clone(),
            })
            .collect()
    }
}

struct DeviceSession {
    summary: DeviceSummary,
    device_id: DeviceId,
    link: LinkHandle,
    executor: Executor,
    profile: DeviceProfile,
}

struct ConnectingGuard<'a>(&'a AtomicBool);

impl Drop for ConnectingGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

struct TransferGuard<'a>(&'a AtomicBool);

impl Drop for TransferGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl Service {
    fn begin_transfer(&self) -> Result<TransferGuard<'_>, ServiceError> {
        self.transfer_in_progress
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| TransferGuard(&self.transfer_in_progress))
            .map_err(|_| ServiceError::Library {
                reason: "library.transfer_in_progress".into(),
                message: "another transfer is already running".into(),
            })
    }
}

impl Service {
    pub fn new(
        transport: Arc<dyn BleTransport>,
        config: ServiceConfig,
    ) -> Result<Self, ServiceError> {
        let command_map = Nexg2CommandMap::from_toml(config.command_map_toml)?;
        Self::with_command_map(transport, config, command_map)
    }

    #[cfg(any(test, debug_assertions))]
    pub fn new_with_command_map(
        transport: Arc<dyn BleTransport>,
        config: ServiceConfig,
        command_map: Nexg2CommandMap,
    ) -> Result<Self, ServiceError> {
        Self::with_command_map(transport, config, command_map)
    }

    fn with_command_map(
        transport: Arc<dyn BleTransport>,
        config: ServiceConfig,
        command_map: Nexg2CommandMap,
    ) -> Result<Self, ServiceError> {
        let catalog = FactoryCatalog::embedded().map_err(|error| error.to_string());
        Self::with_parts(transport, config, command_map, catalog)
    }

    #[cfg(any(test, debug_assertions))]
    pub fn with_factory_catalog_for_test(
        transport: Arc<dyn BleTransport>,
        config: ServiceConfig,
        command_map: Nexg2CommandMap,
        catalog: Result<FactoryCatalog, String>,
    ) -> Result<Self, ServiceError> {
        Self::with_parts(transport, config, command_map, catalog)
    }

    fn with_parts(
        transport: Arc<dyn BleTransport>,
        config: ServiceConfig,
        command_map: Nexg2CommandMap,
        factory_catalog: Result<FactoryCatalog, String>,
    ) -> Result<Self, ServiceError> {
        let profiles = ProfileStore::from_toml(config.profiles_toml)?;
        let library = match Library::open(config.db_path.clone()) {
            Ok(library) => LibrarySlot::Ready(library),
            Err(error) => {
                tracing::error!(reason = error.reason(), %error, "preset library unavailable");
                LibrarySlot::Unavailable {
                    reason: error.reason().into(),
                    message: error.to_string(),
                }
            }
        };
        let transport: Arc<dyn BleTransport> =
            Arc::new(TimeoutTransport::new(transport, config.transport_timeouts));
        Ok(Self {
            transport,
            config,
            command_map: Arc::new(command_map),
            factory_catalog,
            profiles,
            session: AsyncMutex::new(SessionSlot::default()),
            scan_guard: AsyncMutex::new(()),
            connecting: AtomicBool::new(false),
            last_scan: Mutex::new(Vec::new()),
            status: Mutex::new(ServiceStatus {
                connected: false,
                device: None,
            }),
            library: Mutex::new(library),
            transfer_in_progress: AtomicBool::new(false),
        })
    }

    pub fn status(&self) -> ServiceStatus {
        self.status.lock().unwrap().clone()
    }

    pub async fn scan(&self, timeout: Duration) -> Result<Vec<DeviceSummary>, ServiceError> {
        let _guard = self.scan_guard.lock().await;
        if self.connecting.load(Ordering::SeqCst) {
            return Err(ServiceError::Unavailable("connecting".into()));
        }
        if self.status.lock().unwrap().connected {
            return Err(ServiceError::Unavailable("connected".into()));
        }
        self.scan_locked(timeout).await
    }

    // Must not be called while scan_guard is held: this acquires it itself.
    // The connect retry calls this after the guard is released, before transport.connect.
    async fn scan_inner(&self, timeout: Duration) -> Result<Vec<DeviceSummary>, ServiceError> {
        let _guard = self.scan_guard.lock().await;
        self.scan_locked(timeout).await
    }

    async fn scan_locked(&self, timeout: Duration) -> Result<Vec<DeviceSummary>, ServiceError> {
        if timeout.is_zero() || timeout > MAX_SCAN_TIMEOUT {
            return Err(ServiceError::InvalidArgument(format!(
                "scan timeout out of range: {timeout:?}"
            )));
        }
        let mut events = self.transport.events();
        self.transport.scan(ScanFilter::default()).await?;
        let deadline = tokio::time::Instant::now() + timeout;
        let mut seen: BTreeMap<String, DeviceSummary> = BTreeMap::new();
        loop {
            tokio::select! {
                event = events.recv() => match event {
                    Ok(BleEvent::Scan(ScanEvent::Discovered { id, name, rssi })) => {
                        seen.insert(
                            id.0.clone(),
                            DeviceSummary { id: id.0, name, rssi, supported: false },
                        );
                    }
                    Ok(BleEvent::Scan(ScanEvent::Updated { id, name, rssi })) => {
                        match seen.get_mut(&id.0) {
                            Some(summary) => {
                                if name.is_some() {
                                    summary.name = name;
                                }
                                if rssi.is_some() {
                                    summary.rssi = rssi;
                                }
                            }
                            None => {
                                seen.insert(
                                    id.0.clone(),
                                    DeviceSummary { id: id.0, name, rssi, supported: false },
                                );
                            }
                        }
                    }
                    Ok(BleEvent::Scan(ScanEvent::Lost { id })) => {
                        seen.remove(&id.0);
                    }
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => break,
                },
                _ = tokio::time::sleep_until(deadline) => break,
            }
        }
        let mut devices: Vec<DeviceSummary> = seen.into_values().collect();
        for device in &mut devices {
            device.supported = self.is_supported_name(device.name.as_deref());
        }
        // keep the partial list even when stopping the scan fails
        *self.last_scan.lock().unwrap() = devices.clone();
        self.transport.stop_scan().await?;
        Ok(devices)
    }

    pub async fn connect(&self, selector: DeviceSelector) -> Result<DeviceSummary, ServiceError> {
        let mut slot = self.session.lock().await;
        let early = match slot.session.as_ref() {
            Some(session) if selector_matches(&selector, session) => Some(session.summary.clone()),
            Some(_) => {
                return Err(ServiceError::InvalidArgument(
                    "already connected to a different device".into(),
                ));
            }
            None => None,
        };
        if let Some(summary) = early {
            match self.drain_link_events(&mut slot).await {
                Ok(_) => return Ok(summary),
                Err(ServiceError::NotConnected) => {}
                Err(error) => return Err(error),
            }
        }
        self.connecting.store(true, Ordering::SeqCst);
        let _connecting = ConnectingGuard(&self.connecting);
        let summary = {
            let _scan_guard = self.scan_guard.lock().await;
            self.resolve_selector(&selector).await?
        };
        let profile = self.profile_for(&summary)?.clone();
        let device_id = DeviceId(summary.id.clone());
        let characteristics = self.connect_characteristics(&device_id, &profile).await;
        let (write_characteristic, notify_characteristic) = match characteristics {
            Ok(characteristics) => characteristics,
            Err(error) => {
                self.best_effort_disconnect(&device_id).await;
                slot.state = DeviceState::default();
                slot.preset_cache = PresetCache::default();
                return Err(error);
            }
        };
        let (link, link_events) = LinkTask::spawn(
            self.transport.clone(),
            device_id.clone(),
            write_characteristic,
            notify_characteristic,
            Box::new(Nexg2Codec::default()),
            self.command_map.clone(),
            LinkConfig {
                chunk_size: profile.chunk_size,
                ..Default::default()
            },
        );
        let executor = Executor::new(
            link.clone(),
            self.command_map.clone(),
            ExecutorConfig {
                default_timeout: self.config.executor_timeout,
                ..Default::default()
            },
        );
        slot.link_events = Some(link_events);
        slot.needs_resync = false;
        slot.state = DeviceState::default();
        slot.preset_cache = PresetCache::default();
        if let Err(error) = self.resync(&executor, &mut slot.state).await {
            let _ = tokio::time::timeout(Duration::from_secs(2), link.shutdown()).await;
            self.best_effort_disconnect(&device_id).await;
            slot.session = None;
            slot.link_events = None;
            slot.state = DeviceState::default();
            slot.preset_cache = PresetCache::default();
            slot.needs_resync = false;
            return Err(error);
        }
        slot.session = Some(DeviceSession {
            summary: summary.clone(),
            device_id,
            link,
            executor,
            profile,
        });
        *self.status.lock().unwrap() = ServiceStatus {
            connected: true,
            device: Some(summary.clone()),
        };
        Ok(summary)
    }

    async fn connect_characteristics(
        &self,
        device: &DeviceId,
        profile: &DeviceProfile,
    ) -> Result<(CharacteristicId, CharacteristicId), ServiceError> {
        let mut retried = false;
        loop {
            match self.connect_transport(device, profile).await {
                Ok(characteristics) => return Ok(characteristics),
                Err(ServiceError::Ble(BleError::DeviceNotFound(_))) if !retried => {
                    retried = true;
                    self.scan_inner(self.config.default_scan_timeout).await?;
                    self.best_effort_disconnect(device).await;
                }
                Err(error) => return Err(error),
            }
        }
    }

    async fn connect_transport(
        &self,
        device: &DeviceId,
        profile: &DeviceProfile,
    ) -> Result<(CharacteristicId, CharacteristicId), ServiceError> {
        self.best_effort_disconnect(device).await;
        self.transport.connect(device).await?;
        let mut discovered = self.transport.discover(device).await?;
        if discovered.is_empty() {
            tokio::time::sleep(GATT_REDISCOVER_DELAY).await;
            discovered = self.transport.discover(device).await?;
            if discovered.is_empty() {
                return Err(ServiceError::GattCacheStale {
                    device: device.0.clone(),
                    characteristic: None,
                    property: None,
                });
            }
        }
        let write_uuid = profile.write_uuid;
        let write = discovered
            .iter()
            .find(|info| info.id == CharacteristicId(write_uuid))
            .ok_or_else(|| ServiceError::GattCacheStale {
                device: device.0.clone(),
                characteristic: Some(write_uuid.to_string()),
                property: None,
            })?;
        if write.properties.write_without_response && !write.properties.write {
            return Err(ServiceError::Unsupported(format!(
                "write-without-response is not supported for {write_uuid}"
            )));
        }
        if !write.properties.write {
            return Err(ServiceError::GattCacheStale {
                device: device.0.clone(),
                characteristic: Some(write_uuid.to_string()),
                property: Some("write".into()),
            });
        }
        let write = write.id;
        let notify_uuid = profile.notify_uuid;
        let notify = discovered
            .iter()
            .find(|info| info.id == CharacteristicId(notify_uuid))
            .ok_or_else(|| ServiceError::GattCacheStale {
                device: device.0.clone(),
                characteristic: Some(notify_uuid.to_string()),
                property: None,
            })?;
        if !notify.properties.notify {
            return Err(ServiceError::GattCacheStale {
                device: device.0.clone(),
                characteristic: Some(notify_uuid.to_string()),
                property: Some("notify".into()),
            });
        }
        self.transport.subscribe(device, notify.id).await?;
        Ok((write, notify.id))
    }

    pub async fn disconnect(&self) -> Result<(), ServiceError> {
        let mut slot = self.session.lock().await;
        self.cleanup_session(&mut slot).await;
        Ok(())
    }

    pub async fn info(&self) -> Result<DeviceInfo, ServiceError> {
        let mut slot = self.session.lock().await;
        if let Err(error) = self.prepare_session(&mut slot).await {
            return Err(self.normalize_session_error(&mut slot, error).await);
        }
        let state = &slot.state;
        let missing = |field: &str| ServiceError::Internal(format!("{field} missing after resync"));
        Ok(DeviceInfo {
            version: state.version.clone().ok_or_else(|| missing("version"))?,
            active_state: state.active_state,
            identity: state.identity.clone().ok_or_else(|| missing("identity"))?,
            global: state
                .global
                .clone()
                .ok_or_else(|| missing("global settings"))?,
        })
    }

    pub async fn capabilities(&self) -> Result<CapabilitiesInfo, ServiceError> {
        let mut slot = self.session.lock().await;
        if let Err(error) = self.prepare_session(&mut slot).await {
            return Err(self.normalize_session_error(&mut slot, error).await);
        }
        let session = slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
        let mut capabilities = build_capability_views(&session.profile, &self.command_map);
        let stage3_device = slot
            .state
            .version
            .as_ref()
            .is_some_and(|version| version.device_name == STAGE3_DEVICE_NAME);
        if !stage3_device {
            capabilities.retain(|view| !is_stage3_id(&view.capability.id.0));
        } else {
            capabilities.retain(|view| !is_tools_id(&view.capability.id.0));
        }
        Ok(CapabilitiesInfo {
            profile_id: session.profile.profile_id.clone(),
            hardware_verified: session.profile.hardware_verified,
            capabilities,
        })
    }

    pub async fn get(
        &self,
        path: &str,
        bank: Option<u8>,
        preset: Option<u8>,
    ) -> Result<ApiValue, ServiceError> {
        let mut slot = self.session.lock().await;
        let result: Result<ApiValue, ServiceError> = async {
            let SessionSlot { session, state, .. } = &mut *slot;
            let session = session.as_ref().ok_or(ServiceError::NotConnected)?;
            let (id, params) = command_for(path, bank, preset)?;
            let plan = CommandPlan {
                steps: vec![PlanStep {
                    command: Command { id, params },
                    timeout: None,
                    requires_fresh_state: false,
                }],
                allow_destructive: false,
            };
            let outcome = Self::execute_read(&session.executor, &plan).await?;
            let PlanOutcome::Completed { events } = outcome;
            for event in &events {
                state.apply(event);
            }
            events
                .first()
                .and_then(ApiValue::from_event)
                .ok_or_else(|| ServiceError::Internal(format!("no value returned for {path}")))
        }
        .await;
        match result {
            Ok(value) => Ok(value),
            Err(error) => Err(self.normalize_session_error(&mut slot, error).await),
        }
    }

    pub async fn state(&self) -> Result<StateSnapshot, ServiceError> {
        let deadline = tokio::time::Instant::now() + self.config.snapshot_timeout;
        let mut slot = match tokio::time::timeout_at(deadline, self.session.lock()).await {
            Ok(slot) => slot,
            Err(_) => return Err(ServiceError::Unavailable("snapshot_timeout".into())),
        };
        let result = tokio::time::timeout_at(deadline, async {
            if let Err(error) = self.prepare_session(&mut slot).await {
                return Err(self.normalize_session_error(&mut slot, error).await);
            }
            let previous = slot.state.clone();
            let mut attempt = 0;
            loop {
                attempt += 1;
                // The first attempt keeps the previous base and the stage 3 blocks;
                // a trigger retry starts from scratch so two connections never mix.
                let mut state = if attempt == 1 {
                    DeviceState {
                        mixer: None,
                        tone_set: None,
                        reset_status: None,
                        wireless: None,
                        lamp: None,
                        ..previous.clone()
                    }
                } else {
                    DeviceState::default()
                };
                let mut missing = Vec::new();
                let mut base_missing = false;
                for id in [
                    CommandId::GetVersion,
                    CommandId::GetActiveState,
                    CommandId::GetDeviceId,
                    CommandId::GetGlobalSettings,
                    CommandId::GetSoundConsole,
                    CommandId::GetSoundConsoleMode,
                    CommandId::GetToneSet,
                    CommandId::GetResetStatus,
                    CommandId::GetWirelessPair,
                    CommandId::GetLamp,
                ] {
                    let outcome = {
                        let session = slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
                        let plan = Self::read_plan(Command {
                            id,
                            params: CommandParams::None,
                        });
                        Self::execute_read(&session.executor, &plan).await
                    };
                    match outcome {
                        Ok(PlanOutcome::Completed { events }) => {
                            for event in &events {
                                state.apply(event);
                            }
                        }
                        Err(error) => match issue_reason(&error) {
                            Some(reason) => {
                                base_missing |=
                                    is_base_command(id) && self.command_map.spec(id).is_some();
                                missing.push(state_issue(id, reason));
                            }
                            None => {
                                return Err(self.normalize_session_error(&mut slot, error).await);
                            }
                        },
                    }
                }
                let triggered = match self.finish_read(&mut slot).await {
                    Ok(triggered) => triggered,
                    Err(error) => return Err(self.normalize_session_error(&mut slot, error).await),
                };
                if !triggered {
                    if base_missing {
                        slot.needs_resync = true;
                    }
                    slot.state = state.clone();
                    return Ok(StateSnapshot { state, missing });
                }
                if attempt == 2 {
                    return Err(ServiceError::Unavailable("resync".into()));
                }
            }
        })
        .await;
        match result {
            Ok(result) => result,
            Err(_) => {
                slot.needs_resync = true;
                Self::invalidate_non_base(&mut slot);
                Err(ServiceError::Unavailable("snapshot_timeout".into()))
            }
        }
    }

    pub async fn tone(&self) -> Result<ToneSnapshot, ServiceError> {
        let deadline = tokio::time::Instant::now() + self.config.snapshot_timeout;
        let mut slot = match tokio::time::timeout_at(deadline, self.session.lock()).await {
            Ok(slot) => slot,
            Err(_) => return Err(ServiceError::Unavailable("snapshot_timeout".into())),
        };
        let result = tokio::time::timeout_at(deadline, self.tone_locked(&mut slot)).await;
        match result {
            Ok(result) => result,
            Err(_) => {
                slot.needs_resync = true;
                Self::invalidate_non_base(&mut slot);
                Err(ServiceError::Unavailable("snapshot_timeout".into()))
            }
        }
    }

    async fn tone_locked(&self, slot: &mut SessionSlot) -> Result<ToneSnapshot, ServiceError> {
        let previous = slot.state.tone;
        let mut attempt = 0;
        loop {
            attempt += 1;
            // A trigger retry drops the partial block; the committed base stays.
            let mut state = if attempt == 1 {
                DeviceState {
                    tone: previous,
                    ..DeviceState::default()
                }
            } else {
                DeviceState::default()
            };
            let mut missing = Vec::new();
            for id in [
                CommandId::GetGuitarEq,
                CommandId::GetVoiceEq,
                CommandId::GetBtEq,
                CommandId::GetVoiceReverb,
                CommandId::GetComp,
                CommandId::GetDist,
                CommandId::GetOctave,
                CommandId::GetFx,
                CommandId::GetDry,
                CommandId::GetDelay,
                CommandId::GetReverb,
            ] {
                let outcome = {
                    let session = slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
                    let plan = Self::read_plan(Command {
                        id,
                        params: CommandParams::None,
                    });
                    Self::execute_read(&session.executor, &plan).await
                };
                match outcome {
                    Ok(PlanOutcome::Completed { events }) => {
                        for event in &events {
                            state.apply(event);
                        }
                    }
                    Err(error) => match issue_reason(&error) {
                        Some(reason) => missing.push(state_issue(id, reason)),
                        None => return Err(self.normalize_session_error(slot, error).await),
                    },
                }
            }
            let triggered = match self.finish_read(slot).await {
                Ok(triggered) => triggered,
                Err(error) => return Err(self.normalize_session_error(slot, error).await),
            };
            if !triggered {
                let tone = state.tone.unwrap_or_default();
                slot.state.tone = Some(tone);
                return Ok(ToneSnapshot { tone, missing });
            }
            if attempt == 2 {
                return Err(ServiceError::Unavailable("resync".into()));
            }
        }
    }

    pub async fn tone_screen(&self) -> Result<ToneScreenSnapshot, ServiceError> {
        let deadline = tokio::time::Instant::now() + self.config.snapshot_timeout;
        let mut slot = match tokio::time::timeout_at(deadline, self.session.lock()).await {
            Ok(slot) => slot,
            Err(_) => return Err(ServiceError::Unavailable("snapshot_timeout".into())),
        };
        let result = tokio::time::timeout_at(deadline, async {
            if let Err(error) = self.prepare_session(&mut slot).await {
                return Err(self.normalize_session_error(&mut slot, error).await);
            }
            let previous = slot.state.clone();
            let mut attempt = 0;
            loop {
                attempt += 1;
                // The first attempt keeps the base and the other stage 3 blocks;
                // the tone screen fields are re-read, so a trigger cannot mix them.
                let mut state = if attempt == 1 {
                    DeviceState {
                        tone: None,
                        active_state: None,
                        tone_set: None,
                        ..previous.clone()
                    }
                } else {
                    DeviceState::default()
                };
                let mut missing = Vec::new();
                for id in [
                    CommandId::GetGuitarEq,
                    CommandId::GetVoiceEq,
                    CommandId::GetBtEq,
                    CommandId::GetVoiceReverb,
                    CommandId::GetComp,
                    CommandId::GetDist,
                    CommandId::GetOctave,
                    CommandId::GetFx,
                    CommandId::GetDry,
                    CommandId::GetDelay,
                    CommandId::GetReverb,
                ] {
                    let outcome = {
                        let session = slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
                        let plan = Self::read_plan(Command {
                            id,
                            params: CommandParams::None,
                        });
                        Self::execute_read(&session.executor, &plan).await
                    };
                    match outcome {
                        Ok(PlanOutcome::Completed { events }) => {
                            for event in &events {
                                state.apply(event);
                            }
                        }
                        Err(error) => match issue_reason(&error) {
                            Some(reason) => missing.push(state_issue(id, reason)),
                            None => {
                                return Err(self.normalize_session_error(&mut slot, error).await);
                            }
                        },
                    }
                }
                let outcome = {
                    let session = slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
                    let plan = Self::read_plan(Command {
                        id: CommandId::GetActiveState,
                        params: CommandParams::None,
                    });
                    Self::execute_read(&session.executor, &plan).await
                };
                match outcome {
                    Ok(PlanOutcome::Completed { events }) => {
                        for event in &events {
                            state.apply(event);
                        }
                    }
                    Err(error) => match issue_reason(&error) {
                        Some(reason) => {
                            missing.push(state_issue(CommandId::GetActiveState, reason));
                        }
                        None => {
                            return Err(self.normalize_session_error(&mut slot, error).await);
                        }
                    },
                }
                let executor = match slot.session.as_ref() {
                    Some(session) => session.executor.clone(),
                    None => return Err(ServiceError::NotConnected),
                };
                let mut tone_set = None;
                let mut preset_name = None;
                match Self::read_tone_set(&executor).await {
                    Ok(set) => tone_set = Some(set),
                    Err(error) => {
                        if let Some(reason) = issue_reason(&error) {
                            missing.push(state_issue(CommandId::GetToneSet, reason));
                        } else if is_session_dead(&error) {
                            return Err(self.normalize_session_error(&mut slot, error).await);
                        }
                    }
                }
                let current = tone_set.as_ref().and_then(|set| {
                    set.presets
                        .get(usize::from(set.bank))
                        .map(|preset| (set.bank, *preset))
                });
                if let Some((bank, preset)) = current {
                    match Self::read_tone_name(&executor, bank, preset).await {
                        Ok(name) => preset_name = Some(name),
                        Err(error) => {
                            if is_session_dead(&error) {
                                return Err(self.normalize_session_error(&mut slot, error).await);
                            }
                        }
                    }
                }
                let triggered = match self.finish_read(&mut slot).await {
                    Ok(triggered) => triggered,
                    Err(error) => return Err(self.normalize_session_error(&mut slot, error).await),
                };
                if !triggered {
                    let tone = state.tone.unwrap_or_default();
                    slot.state.tone = Some(tone);
                    slot.state.active_state = state.active_state;
                    slot.state.tone_set = tone_set.clone();
                    if let Some(name) = &preset_name {
                        slot.preset_cache
                            .insert(name.bank, name.preset, name.name.clone());
                    }
                    return Ok(ToneScreenSnapshot {
                        tone,
                        active_state: state.active_state,
                        tone_set,
                        preset_name,
                        missing,
                    });
                }
                if attempt == 2 {
                    return Err(ServiceError::Unavailable("resync".into()));
                }
            }
        })
        .await;
        match result {
            Ok(result) => result,
            Err(_) => {
                slot.needs_resync = true;
                Self::invalidate_non_base(&mut slot);
                Err(ServiceError::Unavailable("snapshot_timeout".into()))
            }
        }
    }

    pub async fn tools(&self) -> Result<ToolsSnapshot, ServiceError> {
        let mut slot = self.session.lock().await;
        let previous = slot.state.tools;
        let outcome = {
            let session = slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
            let plan = Self::read_plan(Command {
                id: CommandId::GetTools,
                params: CommandParams::None,
            });
            Self::execute_read(&session.executor, &plan).await
        };
        match outcome {
            Ok(PlanOutcome::Completed { events }) => {
                let mut state = DeviceState {
                    tools: previous,
                    ..DeviceState::default()
                };
                for event in &events {
                    state.apply(event);
                }
                let tools = state.tools.unwrap_or_default();
                slot.state.tools = Some(tools);
                Ok(ToolsSnapshot {
                    tools,
                    missing: Vec::new(),
                })
            }
            Err(error) => match issue_reason(&error) {
                Some(reason) => Ok(ToolsSnapshot {
                    tools: previous.unwrap_or_default(),
                    missing: vec![state_issue(CommandId::GetTools, reason)],
                }),
                None => Err(self.normalize_session_error(&mut slot, error).await),
            },
        }
    }

    pub async fn clone_eq(&self) -> Result<CloneEqSnapshot, ServiceError> {
        let mut slot = self.session.lock().await;
        let previous = slot.state.clone_eq;
        let outcome = {
            let session = slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
            let plan = Self::read_plan(Command {
                id: CommandId::GetCloneEq,
                params: CommandParams::None,
            });
            Self::execute_read(&session.executor, &plan).await
        };
        match outcome {
            Ok(PlanOutcome::Completed { events }) => {
                let mut state = DeviceState {
                    clone_eq: previous,
                    ..DeviceState::default()
                };
                for event in &events {
                    state.apply(event);
                }
                let clone_eq = state.clone_eq.unwrap_or_default();
                slot.state.clone_eq = Some(clone_eq);
                Ok(CloneEqSnapshot {
                    clone_eq,
                    missing: Vec::new(),
                })
            }
            Err(error) => match issue_reason(&error) {
                Some(reason) => Ok(CloneEqSnapshot {
                    clone_eq: previous.unwrap_or_default(),
                    missing: vec![state_issue(CommandId::GetCloneEq, reason)],
                }),
                None => Err(self.normalize_session_error(&mut slot, error).await),
            },
        }
    }

    pub async fn presets(&self) -> Result<Vec<ToneNameState>, ServiceError> {
        let deadline = tokio::time::Instant::now() + self.config.snapshot_timeout;
        let mut slot = match tokio::time::timeout_at(deadline, self.session.lock()).await {
            Ok(slot) => slot,
            Err(_) => return Err(ServiceError::Unavailable("snapshot_timeout".into())),
        };
        let result = tokio::time::timeout_at(deadline, async {
            let mut attempt = 0;
            loop {
                attempt += 1;
                // A trigger retry drops the partial map; the cache stays untouched.
                let mut names = BTreeMap::new();
                for bank in 0..4 {
                    for preset in 0..5 {
                        let plan = Self::read_plan(Command {
                            id: CommandId::GetToneName,
                            params: CommandParams::ToneName { bank, preset },
                        });
                        let outcome = {
                            let session =
                                slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
                            Self::execute_read(&session.executor, &plan).await
                        };
                        match outcome {
                            Ok(PlanOutcome::Completed { events }) => {
                                for event in &events {
                                    if let Event::ToneName(name) = event {
                                        names.insert((name.bank, name.preset), name.name.clone());
                                    }
                                }
                            }
                            Err(error) => {
                                return Err(self.normalize_session_error(&mut slot, error).await);
                            }
                        }
                    }
                }
                let triggered = match self.finish_read(&mut slot).await {
                    Ok(triggered) => triggered,
                    Err(error) => return Err(self.normalize_session_error(&mut slot, error).await),
                };
                if !triggered {
                    slot.preset_cache.replace(names);
                    return Ok(slot.preset_cache.to_vec());
                }
                if attempt == 2 {
                    return Err(ServiceError::Unavailable("resync".into()));
                }
            }
        })
        .await;
        match result {
            Ok(result) => result,
            Err(_) => {
                slot.needs_resync = true;
                Self::invalidate_non_base(&mut slot);
                Err(ServiceError::Unavailable("snapshot_timeout".into()))
            }
        }
    }

    pub fn factory_presets(&self) -> Result<FactoryPresetsInfo, ServiceError> {
        let catalog = self
            .factory_catalog
            .as_ref()
            .map_err(|_| ServiceError::Unavailable("factory_catalog_invalid".into()))?;
        Ok(FactoryPresetsInfo {
            device: catalog.device().clone(),
            presets: catalog.summaries(),
            writes_verified: self.factory_writes_verified(),
        })
    }

    fn factory_writes_verified(&self) -> bool {
        let verified = |id| {
            self.command_map
                .spec(id)
                .is_some_and(|spec| spec.effect_verified)
        };
        ToneBlock::ALL
            .iter()
            .all(|block| verified(block.write_command()))
            && verified(CommandId::SetToneSet)
            && verified(CommandId::SaveToneName)
    }

    pub async fn preset_select(&self, bank: u8, preset: u8) -> Result<ToneSetState, ServiceError> {
        validate_preset_index(bank, preset)?;
        let mut slot = self.session.lock().await;
        let mut attempt = 0;
        loop {
            attempt += 1;
            match self.preset_select_once(&mut slot, bank, preset).await {
                Ok(actual) => return Ok(actual),
                Err(error) => match fresh_state_retry(&error) {
                    Some(delay) if attempt == 1 => tokio::time::sleep(delay).await,
                    _ => return Err(self.normalize_session_error(&mut slot, error).await),
                },
            }
        }
    }

    async fn preset_select_once(
        &self,
        slot: &mut SessionSlot,
        bank: u8,
        preset: u8,
    ) -> Result<ToneSetState, ServiceError> {
        self.prepare_session(slot).await?;
        let (executor, hardware_verified) = {
            let session = slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
            (session.executor.clone(), session.profile.hardware_verified)
        };
        if !hardware_verified {
            return Err(ServiceError::Unavailable("hardware_verified".into()));
        }
        let spec = self
            .command_map
            .spec(CommandId::SetToneSet)
            .ok_or_else(|| ServiceError::Unavailable("preset.grid.select".into()))?;
        preset_select_available(spec.tone_mode, spec.effect_verified)?;
        if self.command_map.spec(CommandId::GetActiveState).is_none() {
            return Err(ServiceError::Unavailable("active_state".into()));
        }
        let mode = spec.tone_mode;
        let needs_mode = matches!(mode, ToneMode::Single { .. } | ToneMode::PerBank { .. });
        if needs_mode && self.command_map.spec(CommandId::SetToneMode).is_none() {
            return Err(ServiceError::Unavailable("tone_mode".into()));
        }

        Self::require_active_guitar(&mut slot.state, &executor).await?;
        if needs_mode {
            Self::require_active_guitar(&mut slot.state, &executor).await?;
            let mode_value = match mode {
                ToneMode::Single { mode } => mode,
                ToneMode::PerBank { modes } => modes[usize::from(bank)],
                _ => unreachable!("needs_mode only covers single and per-bank"),
            };
            let plan = CommandPlan {
                steps: vec![PlanStep {
                    command: Command {
                        id: CommandId::SetToneMode,
                        params: CommandParams::ToneMode { mode: mode_value },
                    },
                    timeout: None,
                    requires_fresh_state: false,
                }],
                allow_destructive: false,
            };
            if let Err(error) = Self::execute_write(&executor, &plan).await {
                clear_preset_chain(&mut slot.state);
                return Err(error);
            }
            if spec.mode_settle_ms > 0 {
                tokio::time::sleep(Duration::from_millis(spec.mode_settle_ms)).await;
            }
        }

        // The tone set is read after the mode write: a reconnect during the
        // write invalidates any earlier read.
        let expected = match self.refresh_expected(slot, &executor, bank, preset).await {
            Ok(expected) => expected,
            Err(error) => {
                clear_preset_chain(&mut slot.state);
                return Err(error);
            }
        };

        if let Err(error) = Self::require_active_guitar(&mut slot.state, &executor).await {
            clear_preset_chain(&mut slot.state);
            return Err(error);
        }

        let plan = CommandPlan {
            steps: vec![PlanStep {
                command: Command {
                    id: CommandId::SetToneSet,
                    params: CommandParams::ToneSet {
                        bank: expected.bank,
                        presets: expected.presets,
                    },
                },
                timeout: None,
                requires_fresh_state: true,
            }],
            allow_destructive: false,
        };
        if let Err(error) = Self::execute_write(&executor, &plan).await {
            clear_preset_chain(&mut slot.state);
            return Err(error);
        }
        let actual = match Self::read_tone_set(&executor).await {
            Ok(actual) => actual,
            Err(error) => {
                clear_preset_chain(&mut slot.state);
                return Err(error);
            }
        };
        if actual != expected {
            clear_preset_chain(&mut slot.state);
            return Err(ServiceError::EffectNotApplied {
                details: ApiErrorDetails::ToneSet { expected, actual },
            });
        }
        // The tone chain follows the selected preset; tools and lamp are global.
        slot.state.tone_set = Some(actual.clone());
        slot.state.tone = None;
        slot.state.clone_eq = None;
        Ok(actual)
    }

    pub async fn preset_pull(&self, bank: u8, preset: u8) -> Result<LibraryPreset, ServiceError> {
        validate_preset_index(bank, preset)?;
        let library = self.library()?;
        let _transfer = self.begin_transfer()?;
        let mut slot = self.session.lock().await;
        let prepared: Result<(ToneState, String, Option<LibrarySource>), ServiceError> = async {
            let selected = match self.preset_select_once(&mut slot, bank, preset).await {
                Ok(selected) => selected,
                Err(error) => {
                    return Err(self.normalize_session_error(&mut slot, error).await);
                }
            };
            if selected.bank != bank || selected.presets[usize::from(bank)] != preset {
                return Err(preset_changed());
            }
            let before = {
                let session = slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
                Self::read_tone_set(&session.executor).await
            };
            let before = match before {
                Ok(before) => before,
                Err(error) => {
                    return Err(self.normalize_session_error(&mut slot, error).await);
                }
            };
            if before != selected {
                return Err(preset_changed());
            }
            let snapshot = self.tone_locked(&mut slot).await?;
            if !snapshot.missing.is_empty() {
                slot.state.tone = None;
                return Err(incomplete_tone());
            }
            let after = {
                let session = slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
                Self::read_tone_set(&session.executor).await
            };
            let after = match after {
                Ok(after) => after,
                Err(error) => {
                    return Err(self.normalize_session_error(&mut slot, error).await);
                }
            };
            if after != selected {
                slot.state.tone = None;
                return Err(preset_changed());
            }
            let raw_name = {
                let session = slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
                Self::read_tone_name(&session.executor, bank, preset).await
            };
            let raw_name = match raw_name {
                Ok(name) => name.name,
                Err(error) => {
                    return Err(self.normalize_session_error(&mut slot, error).await);
                }
            };
            let name = if validate_preset_name(&raw_name).is_ok() {
                raw_name
            } else {
                format!("{bank}:{preset}")
            };
            let session = slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
            let source = if session.summary.id.is_empty() {
                None
            } else {
                Some(LibrarySource {
                    device_id: session.summary.id.clone(),
                    device_name: session.summary.name.clone(),
                    bank,
                    preset,
                })
            };
            Ok((snapshot.tone, name, source))
        }
        .await;
        drop(slot);
        let (tone, name, source) = prepared?;
        library
            .insert(NewLibraryPreset {
                name,
                tone,
                source,
                captured_at: Some(crate::library::now_timestamp()),
            })
            .await
            .map_err(library_service_error)
    }

    async fn refresh_expected(
        &self,
        slot: &mut SessionSlot,
        executor: &Executor,
        bank: u8,
        preset: u8,
    ) -> Result<ToneSetState, ServiceError> {
        let mut expected = Self::read_tone_set(executor).await?;
        expected.bank = bank;
        expected.presets[usize::from(bank)] = preset;
        match self.drain_link_events(slot).await? {
            Drain::Clean => Ok(expected),
            Drain::Trigger => {
                Self::require_active_guitar(&mut slot.state, executor).await?;
                let mut expected = Self::read_tone_set(executor).await?;
                expected.bank = bank;
                expected.presets[usize::from(bank)] = preset;
                match self.drain_link_events(slot).await? {
                    Drain::Clean => Ok(expected),
                    Drain::Trigger => Err(ServiceError::Unavailable("resync".into())),
                }
            }
        }
    }

    pub async fn preset_rename(
        &self,
        bank: u8,
        preset: u8,
        name: &str,
        allow_destructive: bool,
    ) -> Result<ToneNameState, ServiceError> {
        validate_preset_index(bank, preset)?;
        let mut slot = self.session.lock().await;
        self.preset_rename_locked(&mut slot, bank, preset, name, allow_destructive)
            .await
    }

    async fn preset_rename_locked(
        &self,
        slot: &mut SessionSlot,
        bank: u8,
        preset: u8,
        name: &str,
        allow_destructive: bool,
    ) -> Result<ToneNameState, ServiceError> {
        let result: Result<ToneNameState, ServiceError> = async {
            let SessionSlot {
                session,
                preset_cache,
                ..
            } = &mut *slot;
            let session = session.as_ref().ok_or(ServiceError::NotConnected)?;
            if !session.profile.hardware_verified {
                return Err(ServiceError::Unavailable("hardware_verified".into()));
            }
            let spec = self
                .command_map
                .spec(CommandId::SaveToneName)
                .ok_or_else(|| ServiceError::Unavailable("preset.grid.rename".into()))?;
            if !spec.effect_verified {
                return Err(ServiceError::Unavailable("effect_verified".into()));
            }
            if !allow_destructive {
                return Err(ServiceError::ConfirmationRequired);
            }
            validate_preset_name(name)?;
            let expected = ToneNameState {
                bank,
                preset,
                name: name.to_string(),
            };
            let plan = CommandPlan {
                steps: vec![PlanStep {
                    command: Command {
                        id: CommandId::SaveToneName,
                        params: CommandParams::SaveToneName {
                            bank,
                            preset,
                            name: name.to_string(),
                        },
                    },
                    timeout: None,
                    requires_fresh_state: false,
                }],
                allow_destructive: true,
            };
            if let Err(error) = Self::execute_write(&session.executor, &plan).await {
                preset_cache.remove(bank, preset);
                return Err(error);
            }
            let actual = match Self::read_tone_name(&session.executor, bank, preset).await {
                Ok(actual) => actual,
                Err(error) => {
                    preset_cache.remove(bank, preset);
                    return Err(error);
                }
            };
            preset_cache.insert(actual.bank, actual.preset, actual.name.clone());
            if actual != expected {
                return Err(ServiceError::EffectNotApplied {
                    details: ApiErrorDetails::ToneName { expected, actual },
                });
            }
            Ok(actual)
        }
        .await;
        match result {
            Ok(actual) => Ok(actual),
            Err(error) => Err(self.normalize_session_error(slot, error).await),
        }
    }

    pub async fn preset_push(
        &self,
        id: &str,
        bank: u8,
        preset: u8,
        allow_destructive: bool,
    ) -> Result<PresetPushResult, ServiceError> {
        if !allow_destructive {
            return Err(ServiceError::ConfirmationRequired);
        }
        validate_preset_index(bank, preset)?;
        self.library()?;
        let _transfer = self.begin_transfer()?;
        let mut slot = self.session.lock().await;
        let outcome: Result<PresetPushResult, ServiceError> = async {
            let profile = {
                let session = slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
                if !session.profile.hardware_verified {
                    return Err(ServiceError::Unavailable("hardware_verified".into()));
                }
                session.profile.clone()
            };
            let record = self.library_get(id).await?;
            validate_preset_name(&record.name).map_err(|error| ServiceError::Library {
                reason: "library.invalid_name".into(),
                message: error.to_string(),
            })?;
            for block in ToneBlock::ALL {
                let spec = self
                    .command_map
                    .spec(block.write_command())
                    .ok_or_else(|| {
                        ServiceError::Unavailable(format!("{}.command_missing", block.name()))
                    })?;
                if !spec.effect_verified {
                    return Err(ServiceError::Unavailable("effect_verified".into()));
                }
            }
            let written = self
                .write_preset_locked(
                    &mut slot,
                    bank,
                    preset,
                    &record.name,
                    &record.tone,
                    PresetValidation::Library(&profile),
                    PresetVerification::Guaranteed,
                )
                .await?;
            Ok(PresetPushResult {
                bank,
                preset,
                name: written.name.name,
                tone: written.tone,
            })
        }
        .await;
        match outcome {
            Ok(result) => Ok(result),
            Err(error) => Err(self.normalize_session_error(&mut slot, error).await),
        }
    }

    pub async fn factory_restore(
        &self,
        bank: u8,
        preset: u8,
        allow_destructive: bool,
    ) -> Result<FactoryRestoreResult, ServiceError> {
        if !allow_destructive {
            return Err(ServiceError::ConfirmationRequired);
        }
        let catalog = self
            .factory_catalog
            .as_ref()
            .map_err(|_| ServiceError::Unavailable("factory_catalog_invalid".into()))?;
        let entry = catalog
            .preset(bank, preset)
            .ok_or_else(|| ServiceError::Unavailable("factory_slot_missing".into()))?;
        let tone = entry.restore_tone();
        let name = entry.restore_name();
        let _transfer = self.begin_transfer()?;
        let mut slot = self.session.lock().await;
        let outcome: Result<FactoryRestoreResult, ServiceError> = async {
            self.prepare_session(&mut slot).await?;
            let executor = {
                let session = slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
                if !session.profile.hardware_verified {
                    return Err(ServiceError::Unavailable("hardware_verified".into()));
                }
                session.executor.clone()
            };
            Self::require_factory_device(&mut slot.state, &executor, catalog.device()).await?;
            Self::require_active_guitar(&mut slot.state, &executor).await?;
            for block in ToneBlock::ALL {
                let spec = self
                    .command_map
                    .spec(block.write_command())
                    .ok_or_else(|| {
                        ServiceError::Unavailable(format!("{}.command_missing", block.name()))
                    })?;
                if !spec.effect_verified {
                    return Err(ServiceError::Unavailable("effect_verified".into()));
                }
            }
            for id in [CommandId::SetToneSet, CommandId::SaveToneName] {
                let spec = self
                    .command_map
                    .spec(id)
                    .ok_or_else(|| ServiceError::Unavailable("effect_verified".into()))?;
                if !spec.effect_verified {
                    return Err(ServiceError::Unavailable("effect_verified".into()));
                }
            }
            let written = self
                .write_preset_locked(
                    &mut slot,
                    bank,
                    preset,
                    &name,
                    &tone,
                    PresetValidation::Factory,
                    PresetVerification::Exact,
                )
                .await?;
            Ok(FactoryRestoreResult {
                bank,
                preset,
                name: written.name.name,
                tone: written.tone,
                tone_set: written.tone_set,
            })
        }
        .await;
        match outcome {
            Ok(result) => Ok(result),
            Err(error) => Err(self.normalize_session_error(&mut slot, error).await),
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn write_preset_locked(
        &self,
        slot: &mut SessionSlot,
        bank: u8,
        preset: u8,
        name: &str,
        tone: &ToneState,
        validation: PresetValidation<'_>,
        verification: PresetVerification,
    ) -> Result<PresetWriteOutcome, ServiceError> {
        ensure_complete_tone(tone)?;
        match validation {
            PresetValidation::Library(profile) => {
                validate_snapshot_against_profile(tone, profile)?;
            }
            PresetValidation::Factory => {
                validate_factory_tone(tone).map_err(|error| {
                    ServiceError::Unavailable(format!("factory_tone_invalid: {error}"))
                })?;
            }
        }
        let executor = {
            let session = slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
            session.executor.clone()
        };
        let expected_set = self.preset_select_once(slot, bank, preset).await?;
        let mut observed_set = Self::check_preset_set(slot, &executor, &expected_set).await?;
        if verification == PresetVerification::Exact {
            Self::check_read_only_types(&executor, tone).await?;
        }
        let mut collected = ToneState::default();
        for block in ToneBlock::ALL {
            observed_set = Self::check_preset_set(slot, &executor, &expected_set).await?;
            let result = self
                .commit_full_tone_block(slot, block, tone, &mut collected, verification)
                .await;
            if collected != ToneState::default() {
                slot.state.tone = Some(collected);
            }
            result?;
            if verification == PresetVerification::Exact {
                observed_set = Self::check_preset_set(slot, &executor, &expected_set).await?;
            }
        }
        if verification == PresetVerification::Guaranteed {
            observed_set = Self::check_preset_set(slot, &executor, &expected_set).await?;
        }
        let name = self
            .preset_rename_locked(slot, bank, preset, name, true)
            .await?;
        if verification == PresetVerification::Exact {
            observed_set = Self::check_preset_set(slot, &executor, &expected_set).await?;
        }
        slot.state.tone = Some(collected);
        slot.state.tone_set = Some(observed_set.clone());
        Ok(PresetWriteOutcome {
            name,
            tone: collected,
            tone_set: observed_set,
        })
    }

    async fn check_preset_set(
        slot: &mut SessionSlot,
        executor: &Executor,
        expected: &ToneSetState,
    ) -> Result<ToneSetState, ServiceError> {
        let actual = Self::read_tone_set(executor).await?;
        if actual != *expected {
            clear_preset_chain(&mut slot.state);
            return Err(preset_changed());
        }
        slot.state.tone_set = Some(actual.clone());
        Ok(actual)
    }

    async fn write_full_tone_block(
        &self,
        slot: &mut SessionSlot,
        block: ToneBlock,
        tone: &ToneState,
    ) -> Result<(), ServiceError> {
        let (executor, hardware_verified) = {
            let session = slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
            (session.executor.clone(), session.profile.hardware_verified)
        };
        if !hardware_verified {
            return Err(ServiceError::Unavailable("hardware_verified".into()));
        }
        let spec = self
            .command_map
            .spec(block.write_command())
            .ok_or_else(|| {
                ServiceError::Unavailable(format!("{}.command_missing", block.name()))
            })?;
        if !spec.effect_verified {
            return Err(ServiceError::Unavailable("effect_verified".into()));
        }
        let params = tone_block_payload(block, tone)?;
        let plan = CommandPlan {
            steps: vec![PlanStep {
                command: Command {
                    id: block.write_command(),
                    params,
                },
                timeout: None,
                requires_fresh_state: true,
            }],
            allow_destructive: true,
        };
        Self::execute_write(&executor, &plan).await.map(|_| ())
    }

    async fn commit_full_tone_block(
        &self,
        slot: &mut SessionSlot,
        block: ToneBlock,
        snapshot: &ToneState,
        tone: &mut ToneState,
        verification: PresetVerification,
    ) -> Result<ToneState, ServiceError> {
        let executor = {
            let session = slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
            session.executor.clone()
        };
        let target_kind = if block.is_read_only_kind() {
            let target = Self::read_tone_block(&executor, block).await?;
            Some(
                tone_block_kind(&target, block)
                    .ok_or_else(|| ServiceError::Unavailable("state_missing".into()))?,
            )
        } else {
            None
        };
        let expected = expected_block(block, snapshot, target_kind)?;
        if block == ToneBlock::Fx {
            // The four FX value slots change meaning with the type.
            let mut type_only = expected;
            zero_fx_fields(&mut type_only);
            self.write_full_tone_block(slot, block, &type_only).await?;
        }
        self.write_full_tone_block(slot, block, &expected).await?;
        let first = Self::read_tone_block(&executor, block)
            .await
            .map_err(|error| read_back_failed(block, read_back_error(error)))?;
        let second = Self::read_tone_block(&executor, block)
            .await
            .map_err(|error| read_back_failed(block, read_back_error(error)))?;
        if first != second {
            return Err(read_back_failed(
                block,
                ServiceError::Unavailable("ambiguous_read_back".into()),
            ));
        }
        merge_tone(tone, &first);
        match verification {
            PresetVerification::Guaranteed => block_matches(block, &expected, &first)?,
            PresetVerification::Exact => block_matches_exact(block, &expected, &first)?,
        }
        Ok(first)
    }

    async fn check_read_only_types(
        executor: &Executor,
        tone: &ToneState,
    ) -> Result<(), ServiceError> {
        for block in ToneBlock::ALL {
            if !block.is_read_only_kind() {
                continue;
            }
            let actual = Self::read_tone_block(executor, block).await?;
            let expected_kind = tone_block_kind(tone, block).ok_or_else(state_missing)?;
            let actual_kind = tone_block_kind(&actual, block).ok_or_else(state_missing)?;
            if actual_kind != expected_kind {
                return Err(ServiceError::Unavailable("read_only_type_mismatch".into()));
            }
        }
        Ok(())
    }

    pub async fn wireless_pair(
        &self,
        part_type: u8,
        mode: u8,
        allow_destructive: bool,
    ) -> Result<(), ServiceError> {
        let mut slot = self.session.lock().await;
        if let Err(error) = self.prepare_session(&mut slot).await {
            return Err(self.normalize_session_error(&mut slot, error).await);
        }
        let result: Result<(), ServiceError> = async {
            let SessionSlot { session, state, .. } = &mut *slot;
            let session = session.as_ref().ok_or(ServiceError::NotConnected)?;
            let spec = self
                .command_map
                .spec(CommandId::SetWirelessPair)
                .ok_or_else(|| ServiceError::Unavailable("command_missing".into()))?;
            Self::require_nexg_se(state, &session.executor).await?;
            if !allow_destructive {
                return Err(ServiceError::ConfirmationRequired);
            }
            if !spec.effect_verified {
                return Err(ServiceError::Unavailable("effect_verified".into()));
            }
            let plan = CommandPlan {
                steps: vec![PlanStep {
                    command: Command {
                        id: CommandId::SetWirelessPair,
                        params: CommandParams::WirelessPair { part_type, mode },
                    },
                    timeout: None,
                    requires_fresh_state: false,
                }],
                allow_destructive: true,
            };
            Self::execute_write(&session.executor, &plan).await?;
            if spec.response_opcode == 0 {
                tokio::time::sleep(MIXER_WRITE_SETTLE).await;
            }
            Ok(())
        }
        .await;
        match result {
            Ok(()) => Ok(()),
            Err(error) => Err(self.normalize_session_error(&mut slot, error).await),
        }
    }

    async fn require_active_guitar(
        state: &mut DeviceState,
        executor: &Executor,
    ) -> Result<(), ServiceError> {
        let plan = Self::read_plan(Command {
            id: CommandId::GetActiveState,
            params: CommandParams::None,
        });
        let PlanOutcome::Completed { events } = Self::execute_read(executor, &plan).await?;
        let mut active = None;
        for event in &events {
            state.apply(event);
            if let Event::ActiveState(value) = event {
                active = Some(*value);
            }
        }
        if active == Some(1) {
            Ok(())
        } else {
            Err(ServiceError::Unavailable("active_state".into()))
        }
    }

    async fn require_nexg_se(
        state: &mut DeviceState,
        executor: &Executor,
    ) -> Result<(), ServiceError> {
        if state.version.is_none() {
            let plan = Self::read_plan(Command {
                id: CommandId::GetVersion,
                params: CommandParams::None,
            });
            match Self::execute_read(executor, &plan).await {
                Ok(PlanOutcome::Completed { events }) => {
                    for event in &events {
                        state.apply(event);
                    }
                }
                Err(error) => return Err(identity_error(error)),
            }
        }
        match state
            .version
            .as_ref()
            .map(|version| version.device_name.as_str())
        {
            Some(STAGE3_DEVICE_NAME) => Ok(()),
            _ => Err(ServiceError::Unavailable("device_identity".into())),
        }
    }

    async fn require_factory_device(
        state: &mut DeviceState,
        executor: &Executor,
        device: &FactoryPresetDevice,
    ) -> Result<(), ServiceError> {
        if state.version.is_none() {
            let plan = Self::read_plan(Command {
                id: CommandId::GetVersion,
                params: CommandParams::None,
            });
            match Self::execute_read(executor, &plan).await {
                Ok(PlanOutcome::Completed { events }) => {
                    for event in &events {
                        state.apply(event);
                    }
                }
                Err(error) => return Err(identity_error(error)),
            }
        }
        let Some(version) = state.version.as_ref() else {
            return Err(ServiceError::Unavailable("device_identity".into()));
        };
        if version.device_name != device.model || version.device_version != device.firmware {
            return Err(ServiceError::Unavailable("factory_device_mismatch".into()));
        }
        if version.boot_version != device.boot || version.app_version != device.app {
            tracing::warn!(
                boot = %version.boot_version,
                app = %version.app_version,
                expected_boot = %device.boot,
                expected_app = %device.app,
                "factory device boot or app version differs"
            );
        }
        Ok(())
    }

    async fn read_tone_set(executor: &Executor) -> Result<ToneSetState, ServiceError> {
        let plan = Self::read_plan(Command {
            id: CommandId::GetToneSet,
            params: CommandParams::None,
        });
        let PlanOutcome::Completed { events } = Self::execute_read(executor, &plan).await?;
        events
            .iter()
            .find_map(|event| match event {
                Event::ToneSet(set) => Some(set.clone()),
                _ => None,
            })
            .ok_or_else(|| ServiceError::Unavailable("state_missing".into()))
    }

    async fn read_tone_name(
        executor: &Executor,
        bank: u8,
        preset: u8,
    ) -> Result<ToneNameState, ServiceError> {
        let plan = Self::read_plan(Command {
            id: CommandId::GetToneName,
            params: CommandParams::ToneName { bank, preset },
        });
        let PlanOutcome::Completed { events } = Self::execute_read(executor, &plan).await?;
        events
            .iter()
            .find_map(|event| match event {
                Event::ToneName(name) => Some(name.clone()),
                _ => None,
            })
            .ok_or_else(|| ServiceError::Unavailable("state_missing".into()))
    }

    pub async fn set_capability(
        &self,
        id: &CapabilityId,
        value: CapabilityValue,
        allow_destructive: bool,
    ) -> Result<CapabilityValue, ServiceError> {
        let mut slot = self.session.lock().await;
        let mut attempt = 0;
        loop {
            attempt += 1;
            match self
                .set_capability_once(&mut slot, id, &value, allow_destructive)
                .await
            {
                Ok(actual) => return Ok(actual),
                Err(error) => match fresh_state_retry(&error) {
                    Some(delay) if attempt == 1 => tokio::time::sleep(delay).await,
                    _ => return Err(self.normalize_session_error(&mut slot, error).await),
                },
            }
        }
    }

    async fn set_capability_once(
        &self,
        slot: &mut SessionSlot,
        id: &CapabilityId,
        value: &CapabilityValue,
        allow_destructive: bool,
    ) -> Result<CapabilityValue, ServiceError> {
        self.prepare_session(slot).await?;
        let (command, actual) = {
            let SessionSlot { session, state, .. } = &mut *slot;
            let session = session.as_ref().ok_or(ServiceError::NotConnected)?;
            if !session.profile.hardware_verified {
                return Err(ServiceError::Unavailable("hardware_verified".into()));
            }
            let capability = session
                .profile
                .capabilities
                .iter()
                .find(|capability| &capability.id == id)
                .ok_or_else(|| ServiceError::UnknownPath(id.0.clone()))?;
            if capability.read_only {
                return Err(ServiceError::Unavailable("read_only".into()));
            }
            let CapabilityBinding::Scalar { param, set, .. } = &capability.binding else {
                return Err(ServiceError::Unavailable(
                    "capability is not a scalar".into(),
                ));
            };
            let set = set
                .as_ref()
                .ok_or_else(|| ServiceError::Unavailable("set_missing".into()))?;
            let command = set
                .command
                .ok_or_else(|| ServiceError::Unavailable("command_missing".into()))?;
            let spec = self
                .command_map
                .spec(command)
                .ok_or_else(|| ServiceError::Unavailable("command_missing".into()))?;
            if !spec.effect_verified {
                return Err(ServiceError::Unavailable("effect_verified".into()));
            }
            if !allow_destructive
                && (capability.safety == SafetyLevel::Destructive
                    || spec.safety == SafetyLevel::Destructive)
            {
                return Err(ServiceError::ConfirmationRequired);
            }
            validate_value(&capability.kind, value)?;
            let value = value.clone();
            let setter = match command {
                CommandId::SetSoundConsole => {
                    Self::set_mixer(
                        state,
                        &session.executor,
                        &param.0,
                        value,
                        spec,
                        allow_destructive,
                    )
                    .await
                }
                CommandId::SetSoundConsoleMode => {
                    Self::set_mixer_switch(state, &session.executor, value, spec, allow_destructive)
                        .await
                }
                CommandId::SetGuitarEq => {
                    Self::set_guitar_eq(
                        state,
                        &session.executor,
                        &param.0,
                        value,
                        allow_destructive,
                    )
                    .await
                }
                CommandId::SetComp => {
                    Self::set_comp(state, &session.executor, &param.0, value, allow_destructive)
                        .await
                }
                CommandId::SetDist => {
                    Self::set_dist(state, &session.executor, &param.0, value, allow_destructive)
                        .await
                }
                CommandId::SetOctave => {
                    Self::set_octave(state, &session.executor, &param.0, value, allow_destructive)
                        .await
                }
                CommandId::SetFx => {
                    Self::set_fx(state, &session.executor, &param.0, value, allow_destructive).await
                }
                CommandId::SetDry => {
                    Self::set_dry(state, &session.executor, &param.0, value, allow_destructive)
                        .await
                }
                CommandId::SetDelay => {
                    Self::set_delay(state, &session.executor, &param.0, value, allow_destructive)
                        .await
                }
                CommandId::SetReverb => {
                    Self::set_reverb(state, &session.executor, &param.0, value, allow_destructive)
                        .await
                }
                CommandId::SetVoiceEq => {
                    Self::set_voice_eq(state, &session.executor, &param.0, value, allow_destructive)
                        .await
                }
                CommandId::SetBtEq => {
                    Self::set_bt_eq(state, &session.executor, &param.0, value, allow_destructive)
                        .await
                }
                CommandId::SetVoiceReverb => {
                    Self::set_voice_reverb(
                        state,
                        &session.executor,
                        &param.0,
                        value,
                        allow_destructive,
                    )
                    .await
                }
                CommandId::SetGlobalSettings => {
                    Self::set_global_settings(
                        state,
                        &session.executor,
                        &param.0,
                        value,
                        allow_destructive,
                    )
                    .await
                }
                CommandId::SetLamp => {
                    Self::set_lamp(state, &session.executor, &param.0, value, allow_destructive)
                        .await
                }
                CommandId::SetTools => {
                    Self::set_tools(state, &session.executor, &param.0, value, allow_destructive)
                        .await
                }
                CommandId::SetCloneEq => {
                    Self::set_clone_eq(state, &session.executor, &param.0, value, allow_destructive)
                        .await
                }
                _ => Err(ServiceError::Unavailable(format!(
                    "unsupported set command: {command:?}"
                ))),
            };
            let actual = setter?;
            (command, actual)
        };
        if command == CommandId::SetSoundConsole {
            match self.drain_link_events(slot).await? {
                Drain::Clean => {}
                Drain::Trigger => {
                    // A reconnect during the read-back means the stored switch is stale.
                    slot.state.mixer = None;
                    return Err(ServiceError::Unavailable("resync".into()));
                }
            }
        }
        Ok(actual)
    }

    async fn set_mixer(
        state: &mut DeviceState,
        executor: &Executor,
        param: &str,
        value: CapabilityValue,
        spec: &CommandSpec,
        allow_destructive: bool,
    ) -> Result<CapabilityValue, ServiceError> {
        if state.mixer.is_none_or(|mixer| mixer.channels.is_none()) {
            state.mixer = None;
            match Self::read_mixer(executor).await {
                Ok(mixer) => state.mixer = Some(mixer),
                Err(error) => {
                    state.mixer = None;
                    return Err(read_back_error(error));
                }
            }
        }
        let current = match state.mixer {
            Some(mixer) if mixer.channels.is_some() => mixer,
            _ => {
                state.mixer = None;
                return Err(ServiceError::Unavailable("state_missing".into()));
            }
        };
        let params = build_mixer_command(&current, param, &value, spec.switch_policy)?;
        let plan = CommandPlan {
            steps: vec![PlanStep {
                command: Command {
                    id: CommandId::SetSoundConsole,
                    params,
                },
                timeout: None,
                requires_fresh_state: true,
            }],
            allow_destructive,
        };
        if let Err(error) = Self::execute_write(executor, &plan).await {
            state.mixer = None;
            return Err(error);
        }
        if spec.response_opcode == 0 {
            tokio::time::sleep(MIXER_WRITE_SETTLE).await;
        }
        let first = match Self::read_mixer(executor).await {
            Ok(mixer) => mixer,
            Err(error) => {
                state.mixer = None;
                return Err(error);
            }
        };
        let mut second = match Self::read_mixer(executor).await {
            Ok(mixer) => mixer,
            Err(error) => {
                state.mixer = None;
                return Err(error);
            }
        };
        if first != second {
            state.mixer = None;
            return Err(ServiceError::Unavailable("ambiguous_read_back".into()));
        }
        // The channel write cannot change the switch; keep the mode value.
        second.switch = current.switch;
        let actual = mixer_field(&second, param)?;
        if actual != value {
            state.mixer = None;
            return Err(ServiceError::EffectNotApplied {
                details: ApiErrorDetails::Capability {
                    expected: value,
                    actual,
                },
            });
        }
        state.mixer = Some(second);
        Ok(actual)
    }

    async fn set_mixer_switch(
        state: &mut DeviceState,
        executor: &Executor,
        value: CapabilityValue,
        spec: &CommandSpec,
        allow_destructive: bool,
    ) -> Result<CapabilityValue, ServiceError> {
        let CapabilityValue::Boolean(on) = value.clone() else {
            return Err(ServiceError::InvalidArgument(
                "switch needs a boolean".into(),
            ));
        };
        let current = match Self::read_console_mode(executor).await {
            Ok(current) => current,
            Err(error) => {
                state.mixer = None;
                return Err(read_back_error(error));
            }
        };
        let plan = CommandPlan {
            steps: vec![PlanStep {
                command: Command {
                    id: CommandId::SetSoundConsoleMode,
                    params: CommandParams::SoundConsoleMode {
                        switch: u8::from(on),
                        kind: current.kind,
                        volume: current.volume,
                    },
                },
                timeout: None,
                requires_fresh_state: true,
            }],
            allow_destructive,
        };
        if let Err(error) = Self::execute_write(executor, &plan).await {
            state.mixer = None;
            return Err(error);
        }
        if spec.response_opcode == 0 {
            tokio::time::sleep(MIXER_WRITE_SETTLE).await;
        }
        let first = match Self::read_console_mode(executor).await {
            Ok(mode) => mode,
            Err(error) => {
                state.mixer = None;
                return Err(read_back_error(error));
            }
        };
        let second = match Self::read_console_mode(executor).await {
            Ok(mode) => mode,
            Err(error) => {
                state.mixer = None;
                return Err(read_back_error(error));
            }
        };
        if first != second {
            state.mixer = None;
            return Err(ServiceError::Unavailable("ambiguous_read_back".into()));
        }
        let actual = first.switch != 0;
        if actual != on {
            state.mixer = None;
            return Err(ServiceError::EffectNotApplied {
                details: ApiErrorDetails::Capability {
                    expected: value,
                    actual: CapabilityValue::Boolean(actual),
                },
            });
        }
        let mixer = state.mixer.get_or_insert_default();
        mixer.switch = first.switch;
        mixer.kind = first.kind;
        Ok(CapabilityValue::Boolean(actual))
    }

    async fn read_mixer(executor: &Executor) -> Result<SoundConsoleState, ServiceError> {
        let plan = Self::read_plan(Command {
            id: CommandId::GetSoundConsole,
            params: CommandParams::None,
        });
        let PlanOutcome::Completed { events } = Self::execute_read(executor, &plan).await?;
        let mut mixer = None;
        for event in &events {
            if let Event::SoundConsole(console) = event {
                mixer = Some(*console);
            }
        }
        let mixer = mixer.ok_or_else(|| ServiceError::Unavailable("state_missing".into()))?;
        if mixer.channels.is_none() {
            return Err(ServiceError::Unavailable("state_missing".into()));
        }
        Ok(mixer)
    }

    async fn read_console_mode(executor: &Executor) -> Result<SoundConsoleModeState, ServiceError> {
        let plan = Self::read_plan(Command {
            id: CommandId::GetSoundConsoleMode,
            params: CommandParams::None,
        });
        let PlanOutcome::Completed { events } = Self::execute_read(executor, &plan).await?;
        events
            .iter()
            .find_map(|event| match event {
                Event::SoundConsoleMode(mode) => Some(*mode),
                _ => None,
            })
            .ok_or_else(|| ServiceError::Unavailable("state_missing".into()))
    }

    async fn read_global_settings(executor: &Executor) -> Result<GlobalSettings, ServiceError> {
        let plan = Self::read_plan(Command {
            id: CommandId::GetGlobalSettings,
            params: CommandParams::None,
        });
        let PlanOutcome::Completed { events } = Self::execute_read(executor, &plan).await?;
        events
            .iter()
            .find_map(|event| match event {
                Event::GlobalSettings(settings) => Some(settings.clone()),
                _ => None,
            })
            .ok_or_else(state_missing)
    }

    async fn read_lamp(executor: &Executor) -> Result<LampState, ServiceError> {
        let plan = Self::read_plan(Command {
            id: CommandId::GetLamp,
            params: CommandParams::None,
        });
        let PlanOutcome::Completed { events } = Self::execute_read(executor, &plan).await?;
        events
            .iter()
            .find_map(|event| match event {
                Event::Lamp(lamp) => Some(*lamp),
                _ => None,
            })
            .ok_or_else(state_missing)
    }

    async fn read_tools(executor: &Executor) -> Result<ToolsState, ServiceError> {
        let plan = Self::read_plan(Command {
            id: CommandId::GetTools,
            params: CommandParams::None,
        });
        let PlanOutcome::Completed { events } = Self::execute_read(executor, &plan).await?;
        events
            .iter()
            .find_map(|event| match event {
                Event::Tools(tools) => Some(*tools),
                _ => None,
            })
            .ok_or_else(state_missing)
    }

    async fn read_clone_eq(executor: &Executor) -> Result<CloneEqState, ServiceError> {
        let plan = Self::read_plan(Command {
            id: CommandId::GetCloneEq,
            params: CommandParams::None,
        });
        let PlanOutcome::Completed { events } = Self::execute_read(executor, &plan).await?;
        events
            .iter()
            .find_map(|event| match event {
                Event::CloneEq(clone_eq) => Some(*clone_eq),
                _ => None,
            })
            .ok_or_else(state_missing)
    }

    async fn read_tone_block(
        executor: &Executor,
        block: ToneBlock,
    ) -> Result<ToneState, ServiceError> {
        let plan = Self::read_plan(Command {
            id: block.read_command(),
            params: CommandParams::None,
        });
        let PlanOutcome::Completed { events } = Self::execute_read(executor, &plan).await?;
        let mut state = DeviceState::default();
        for event in &events {
            state.apply(event);
        }
        let tone = state.tone.ok_or_else(state_missing)?;
        if !tone_block_present(Some(&tone), block) {
            return Err(state_missing());
        }
        Ok(tone)
    }

    async fn ensure_tone_block(
        state: &mut DeviceState,
        executor: &Executor,
        block: ToneBlock,
    ) -> Result<(), ServiceError> {
        if tone_block_present(state.tone.as_ref(), block) {
            return Ok(());
        }
        let read = match Self::read_tone_block(executor, block).await {
            Ok(read) => read,
            Err(error) => return Err(read_back_error(error)),
        };
        merge_tone(state.tone.get_or_insert_default(), &read);
        Ok(())
    }

    async fn commit_tone_block(
        state: &mut DeviceState,
        executor: &Executor,
        block: ToneBlock,
        command: Command,
        field: &str,
        expected: CapabilityValue,
        allow_destructive: bool,
    ) -> Result<CapabilityValue, ServiceError> {
        let plan = CommandPlan {
            steps: vec![PlanStep {
                command,
                timeout: None,
                requires_fresh_state: true,
            }],
            allow_destructive,
        };
        if let Err(error) = Self::execute_write(executor, &plan).await {
            invalidate_tone_block(state, block);
            return Err(error);
        }
        let first = match Self::read_tone_block(executor, block).await {
            Ok(read) => read,
            Err(error) => {
                invalidate_tone_block(state, block);
                return Err(read_back_error(error));
            }
        };
        let second = match Self::read_tone_block(executor, block).await {
            Ok(read) => read,
            Err(error) => {
                invalidate_tone_block(state, block);
                return Err(read_back_error(error));
            }
        };
        if first != second {
            invalidate_tone_block(state, block);
            return Err(ServiceError::Unavailable("ambiguous_read_back".into()));
        }
        merge_tone(state.tone.get_or_insert_default(), &first);
        let actual = tone_block_field(&first, block, field)?;
        if actual != expected {
            return Err(ServiceError::EffectNotApplied {
                details: ApiErrorDetails::Capability { expected, actual },
            });
        }
        Ok(actual)
    }

    async fn set_guitar_eq(
        state: &mut DeviceState,
        executor: &Executor,
        param: &str,
        value: CapabilityValue,
        allow_destructive: bool,
    ) -> Result<CapabilityValue, ServiceError> {
        Self::require_nexg_se(state, executor).await?;
        Self::ensure_tone_block(state, executor, ToneBlock::GuitarEq).await?;
        let current = state
            .tone
            .and_then(|tone| tone.guitar_eq)
            .ok_or_else(|| ServiceError::Unavailable("state_missing".into()))?;
        let params = eq_params(current, param, &value)?;
        Self::commit_tone_block(
            state,
            executor,
            ToneBlock::GuitarEq,
            Command {
                id: CommandId::SetGuitarEq,
                params,
            },
            param,
            value,
            allow_destructive,
        )
        .await
    }

    async fn set_comp(
        state: &mut DeviceState,
        executor: &Executor,
        param: &str,
        value: CapabilityValue,
        allow_destructive: bool,
    ) -> Result<CapabilityValue, ServiceError> {
        Self::require_nexg_se(state, executor).await?;
        Self::ensure_tone_block(state, executor, ToneBlock::Comp).await?;
        let current = state
            .tone
            .and_then(|tone| tone.comp)
            .ok_or_else(|| ServiceError::Unavailable("state_missing".into()))?;
        let params = comp_params(current, param, &value)?;
        Self::commit_tone_block(
            state,
            executor,
            ToneBlock::Comp,
            Command {
                id: CommandId::SetComp,
                params,
            },
            param,
            value,
            allow_destructive,
        )
        .await
    }

    async fn set_dist(
        state: &mut DeviceState,
        executor: &Executor,
        param: &str,
        value: CapabilityValue,
        allow_destructive: bool,
    ) -> Result<CapabilityValue, ServiceError> {
        Self::require_nexg_se(state, executor).await?;
        Self::ensure_tone_block(state, executor, ToneBlock::Dist).await?;
        let current = state
            .tone
            .and_then(|tone| tone.dist)
            .ok_or_else(|| ServiceError::Unavailable("state_missing".into()))?;
        let params = dist_params(current, param, &value)?;
        Self::commit_tone_block(
            state,
            executor,
            ToneBlock::Dist,
            Command {
                id: CommandId::SetDist,
                params,
            },
            param,
            value,
            allow_destructive,
        )
        .await
    }

    async fn set_octave(
        state: &mut DeviceState,
        executor: &Executor,
        param: &str,
        value: CapabilityValue,
        allow_destructive: bool,
    ) -> Result<CapabilityValue, ServiceError> {
        Self::require_nexg_se(state, executor).await?;
        Self::ensure_tone_block(state, executor, ToneBlock::Octave).await?;
        let current = state
            .tone
            .and_then(|tone| tone.octave)
            .ok_or_else(|| ServiceError::Unavailable("state_missing".into()))?;
        let params = octave_params(current, param, &value)?;
        Self::commit_tone_block(
            state,
            executor,
            ToneBlock::Octave,
            Command {
                id: CommandId::SetOctave,
                params,
            },
            param,
            value,
            allow_destructive,
        )
        .await
    }

    async fn set_fx(
        state: &mut DeviceState,
        executor: &Executor,
        param: &str,
        value: CapabilityValue,
        allow_destructive: bool,
    ) -> Result<CapabilityValue, ServiceError> {
        Self::require_nexg_se(state, executor).await?;
        Self::ensure_tone_block(state, executor, ToneBlock::Fx).await?;
        let current = state
            .tone
            .and_then(|tone| tone.fx)
            .ok_or_else(|| ServiceError::Unavailable("state_missing".into()))?;
        if param == "kind" {
            return Self::set_fx_type(state, executor, current, value, allow_destructive).await;
        }
        let params = fx_params(current, param, &value)?;
        Self::commit_tone_block(
            state,
            executor,
            ToneBlock::Fx,
            Command {
                id: CommandId::SetFx,
                params,
            },
            param,
            value,
            allow_destructive,
        )
        .await
    }

    async fn set_fx_type(
        state: &mut DeviceState,
        executor: &Executor,
        current: FxState,
        value: CapabilityValue,
        allow_destructive: bool,
    ) -> Result<CapabilityValue, ServiceError> {
        let kind = u8_value("kind", &value)?;
        if kind > 3 {
            return Err(ServiceError::InvalidArgument(
                "fx type is outside 0..=3".into(),
            ));
        }
        // The four value slots change meaning with the type, so the target type
        // starts at zero instead of inheriting the previous type's values.
        let params = CommandParams::Fx {
            switch: current.switch,
            kind,
            pre_delay: (kind == 0).then_some(0),
            level: (kind == 0).then_some(0),
            depth: 0,
            rate: 0,
            range: (kind == 3).then_some(0),
            mix: (kind == 3).then_some(0),
        };
        Self::commit_tone_block(
            state,
            executor,
            ToneBlock::Fx,
            Command {
                id: CommandId::SetFx,
                params,
            },
            "kind",
            value,
            allow_destructive,
        )
        .await
    }

    async fn set_dry(
        state: &mut DeviceState,
        executor: &Executor,
        param: &str,
        value: CapabilityValue,
        allow_destructive: bool,
    ) -> Result<CapabilityValue, ServiceError> {
        Self::require_nexg_se(state, executor).await?;
        Self::ensure_tone_block(state, executor, ToneBlock::Dry).await?;
        let current = state
            .tone
            .and_then(|tone| tone.dry)
            .ok_or_else(|| ServiceError::Unavailable("state_missing".into()))?;
        let params = dry_params(current, param, &value)?;
        Self::commit_tone_block(
            state,
            executor,
            ToneBlock::Dry,
            Command {
                id: CommandId::SetDry,
                params,
            },
            param,
            value,
            allow_destructive,
        )
        .await
    }

    async fn set_delay(
        state: &mut DeviceState,
        executor: &Executor,
        param: &str,
        value: CapabilityValue,
        allow_destructive: bool,
    ) -> Result<CapabilityValue, ServiceError> {
        Self::require_nexg_se(state, executor).await?;
        Self::ensure_tone_block(state, executor, ToneBlock::Delay).await?;
        let current = state
            .tone
            .and_then(|tone| tone.delay)
            .ok_or_else(|| ServiceError::Unavailable("state_missing".into()))?;
        let params = delay_params(current, param, &value)?;
        Self::commit_tone_block(
            state,
            executor,
            ToneBlock::Delay,
            Command {
                id: CommandId::SetDelay,
                params,
            },
            param,
            value,
            allow_destructive,
        )
        .await
    }

    async fn set_reverb(
        state: &mut DeviceState,
        executor: &Executor,
        param: &str,
        value: CapabilityValue,
        allow_destructive: bool,
    ) -> Result<CapabilityValue, ServiceError> {
        Self::require_nexg_se(state, executor).await?;
        Self::ensure_tone_block(state, executor, ToneBlock::Reverb).await?;
        let current = state
            .tone
            .and_then(|tone| tone.reverb)
            .ok_or_else(|| ServiceError::Unavailable("state_missing".into()))?;
        let params = reverb_params(current, param, &value)?;
        Self::commit_tone_block(
            state,
            executor,
            ToneBlock::Reverb,
            Command {
                id: CommandId::SetReverb,
                params,
            },
            param,
            value,
            allow_destructive,
        )
        .await
    }

    async fn set_voice_eq(
        state: &mut DeviceState,
        executor: &Executor,
        param: &str,
        value: CapabilityValue,
        allow_destructive: bool,
    ) -> Result<CapabilityValue, ServiceError> {
        Self::require_nexg_se(state, executor).await?;
        Self::ensure_tone_block(state, executor, ToneBlock::VoiceEq).await?;
        let current = state
            .tone
            .and_then(|tone| tone.voice_eq)
            .ok_or_else(|| ServiceError::Unavailable("state_missing".into()))?;
        let params = eq_params(current, param, &value)?;
        Self::commit_tone_block(
            state,
            executor,
            ToneBlock::VoiceEq,
            Command {
                id: CommandId::SetVoiceEq,
                params,
            },
            param,
            value,
            allow_destructive,
        )
        .await
    }

    async fn set_bt_eq(
        state: &mut DeviceState,
        executor: &Executor,
        param: &str,
        value: CapabilityValue,
        allow_destructive: bool,
    ) -> Result<CapabilityValue, ServiceError> {
        Self::require_nexg_se(state, executor).await?;
        Self::ensure_tone_block(state, executor, ToneBlock::BtEq).await?;
        let current = state
            .tone
            .and_then(|tone| tone.bt_eq)
            .ok_or_else(|| ServiceError::Unavailable("state_missing".into()))?;
        let params = eq_params(current, param, &value)?;
        Self::commit_tone_block(
            state,
            executor,
            ToneBlock::BtEq,
            Command {
                id: CommandId::SetBtEq,
                params,
            },
            param,
            value,
            allow_destructive,
        )
        .await
    }

    async fn set_voice_reverb(
        state: &mut DeviceState,
        executor: &Executor,
        param: &str,
        value: CapabilityValue,
        allow_destructive: bool,
    ) -> Result<CapabilityValue, ServiceError> {
        Self::require_nexg_se(state, executor).await?;
        Self::ensure_tone_block(state, executor, ToneBlock::VoiceReverb).await?;
        let current = state
            .tone
            .and_then(|tone| tone.voice_reverb)
            .ok_or_else(|| ServiceError::Unavailable("state_missing".into()))?;
        let params = voice_reverb_params(current, param, &value)?;
        Self::commit_tone_block(
            state,
            executor,
            ToneBlock::VoiceReverb,
            Command {
                id: CommandId::SetVoiceReverb,
                params,
            },
            param,
            value,
            allow_destructive,
        )
        .await
    }

    async fn set_global_settings(
        state: &mut DeviceState,
        executor: &Executor,
        param: &str,
        value: CapabilityValue,
        allow_destructive: bool,
    ) -> Result<CapabilityValue, ServiceError> {
        Self::require_nexg_se(state, executor).await?;
        if state.global.is_none() {
            match Self::read_global_settings(executor).await {
                Ok(global) => state.global = Some(global),
                Err(error) => {
                    state.global = None;
                    return Err(read_back_error(error));
                }
            }
        }
        let current = state.global.clone().ok_or_else(state_missing)?;
        let params = global_params(current, param, &value)?;
        let plan = CommandPlan {
            steps: vec![PlanStep {
                command: Command {
                    id: CommandId::SetGlobalSettings,
                    params,
                },
                timeout: None,
                requires_fresh_state: true,
            }],
            allow_destructive,
        };
        if let Err(error) = Self::execute_write(executor, &plan).await {
            state.global = None;
            return Err(error);
        }
        let first = match Self::read_global_settings(executor).await {
            Ok(global) => global,
            Err(error) => {
                state.global = None;
                return Err(read_back_error(error));
            }
        };
        let second = match Self::read_global_settings(executor).await {
            Ok(global) => global,
            Err(error) => {
                state.global = None;
                return Err(read_back_error(error));
            }
        };
        if first != second {
            state.global = None;
            return Err(ServiceError::Unavailable("ambiguous_read_back".into()));
        }
        let actual = global_field(&first, param);
        // The read-back carries the real battery byte, the write leaves it zero.
        state.global = Some(first);
        let actual = actual?;
        if actual != value {
            return Err(ServiceError::EffectNotApplied {
                details: ApiErrorDetails::Capability {
                    expected: value,
                    actual,
                },
            });
        }
        Ok(actual)
    }

    async fn set_lamp(
        state: &mut DeviceState,
        executor: &Executor,
        param: &str,
        value: CapabilityValue,
        allow_destructive: bool,
    ) -> Result<CapabilityValue, ServiceError> {
        Self::require_nexg_se(state, executor).await?;
        if state.lamp.is_none() {
            match Self::read_lamp(executor).await {
                Ok(lamp) => state.lamp = Some(lamp),
                Err(error) => {
                    state.lamp = None;
                    return Err(read_back_error(error));
                }
            }
        }
        let current = state.lamp.ok_or_else(state_missing)?;
        let params = lamp_params(current, param, &value)?;
        let plan = CommandPlan {
            steps: vec![PlanStep {
                command: Command {
                    id: CommandId::SetLamp,
                    params,
                },
                timeout: None,
                requires_fresh_state: true,
            }],
            allow_destructive,
        };
        if let Err(error) = Self::execute_write(executor, &plan).await {
            state.lamp = None;
            return Err(error);
        }
        let first = match Self::read_lamp(executor).await {
            Ok(lamp) => lamp,
            Err(error) => {
                state.lamp = None;
                return Err(read_back_error(error));
            }
        };
        let second = match Self::read_lamp(executor).await {
            Ok(lamp) => lamp,
            Err(error) => {
                state.lamp = None;
                return Err(read_back_error(error));
            }
        };
        if first != second {
            state.lamp = None;
            return Err(ServiceError::Unavailable("ambiguous_read_back".into()));
        }
        let actual = lamp_field(&first, param);
        state.lamp = Some(first);
        let actual = actual?;
        if actual != value {
            return Err(ServiceError::EffectNotApplied {
                details: ApiErrorDetails::Capability {
                    expected: value,
                    actual,
                },
            });
        }
        Ok(actual)
    }

    async fn set_tools(
        state: &mut DeviceState,
        executor: &Executor,
        param: &str,
        value: CapabilityValue,
        allow_destructive: bool,
    ) -> Result<CapabilityValue, ServiceError> {
        Self::require_nexg_se(state, executor).await?;
        if state.tools.is_none() {
            match Self::read_tools(executor).await {
                Ok(tools) => state.tools = Some(tools),
                Err(error) => {
                    state.tools = None;
                    return Err(read_back_error(error));
                }
            }
        }
        let current = state.tools.ok_or_else(state_missing)?;
        let params = tools_params(current, param, &value)?;
        let plan = CommandPlan {
            steps: vec![PlanStep {
                command: Command {
                    id: CommandId::SetTools,
                    params,
                },
                timeout: None,
                requires_fresh_state: true,
            }],
            allow_destructive,
        };
        if let Err(error) = Self::execute_write(executor, &plan).await {
            state.tools = None;
            return Err(error);
        }
        let first = match Self::read_tools(executor).await {
            Ok(tools) => tools,
            Err(error) => {
                state.tools = None;
                return Err(read_back_error(error));
            }
        };
        let second = match Self::read_tools(executor).await {
            Ok(tools) => tools,
            Err(error) => {
                state.tools = None;
                return Err(read_back_error(error));
            }
        };
        if first != second {
            state.tools = None;
            return Err(ServiceError::Unavailable("ambiguous_read_back".into()));
        }
        let actual = tools_field(&first, param);
        // bpm stays the wire value, the UI adds the 40 offset.
        state.tools = Some(first);
        let actual = actual?;
        if actual != value {
            return Err(ServiceError::EffectNotApplied {
                details: ApiErrorDetails::Capability {
                    expected: value,
                    actual,
                },
            });
        }
        Ok(actual)
    }

    async fn set_clone_eq(
        state: &mut DeviceState,
        executor: &Executor,
        param: &str,
        value: CapabilityValue,
        allow_destructive: bool,
    ) -> Result<CapabilityValue, ServiceError> {
        Self::require_nexg_se(state, executor).await?;
        if state.clone_eq.is_none() {
            match Self::read_clone_eq(executor).await {
                Ok(clone_eq) => state.clone_eq = Some(clone_eq),
                Err(error) => {
                    state.clone_eq = None;
                    return Err(read_back_error(error));
                }
            }
        }
        let current = state.clone_eq.ok_or_else(state_missing)?;
        let params = clone_eq_params(current, param, &value)?;
        let plan = CommandPlan {
            steps: vec![PlanStep {
                command: Command {
                    id: CommandId::SetCloneEq,
                    params,
                },
                timeout: None,
                requires_fresh_state: true,
            }],
            allow_destructive,
        };
        if let Err(error) = Self::execute_write(executor, &plan).await {
            state.clone_eq = None;
            return Err(error);
        }
        let first = match Self::read_clone_eq(executor).await {
            Ok(clone_eq) => clone_eq,
            Err(error) => {
                state.clone_eq = None;
                return Err(read_back_error(error));
            }
        };
        let second = match Self::read_clone_eq(executor).await {
            Ok(clone_eq) => clone_eq,
            Err(error) => {
                state.clone_eq = None;
                return Err(read_back_error(error));
            }
        };
        if first != second {
            state.clone_eq = None;
            return Err(ServiceError::Unavailable("ambiguous_read_back".into()));
        }
        let actual = clone_eq_field(&first, param);
        state.clone_eq = Some(first);
        let actual = actual?;
        if actual != value {
            return Err(ServiceError::EffectNotApplied {
                details: ApiErrorDetails::Capability {
                    expected: value,
                    actual,
                },
            });
        }
        Ok(actual)
    }

    fn library(&self) -> Result<Library, ServiceError> {
        let slot = self.library.lock().unwrap();
        match &*slot {
            LibrarySlot::Ready(library) => Ok(library.clone()),
            LibrarySlot::Unavailable { reason, message } => Err(ServiceError::Library {
                reason: reason.clone(),
                message: message.clone(),
            }),
        }
    }

    pub async fn library_list(
        &self,
        offset: u32,
        limit: u32,
    ) -> Result<(Vec<LibraryPresetSummary>, u32), ServiceError> {
        if !(1..=500).contains(&limit) {
            return Err(library_invalid_value("limit must be 1 to 500"));
        }
        let library = self.library()?;
        library
            .list(offset, limit)
            .await
            .map_err(library_service_error)
    }

    pub async fn library_get(&self, id: &str) -> Result<LibraryPreset, ServiceError> {
        let library = self.library()?;
        let record = library.get(id).await.map_err(library_service_error)?;
        ensure_complete_tone(&record.tone)?;
        Ok(record)
    }

    fn library_capability_views(&self, profile: &DeviceProfile) -> Vec<CapabilityView> {
        build_capability_views(profile, &self.command_map)
            .into_iter()
            .filter(|view| {
                let id = view.capability.id.0.as_str();
                id == "tone.effects"
                    || id.starts_with("tone.effects.")
                    || id == "tone.eq.guitar"
                    || id.starts_with("tone.eq.guitar.")
                    || id == "tone.eq.voice"
                    || id.starts_with("tone.eq.voice.")
                    || id == "tone.eq.bluetooth"
                    || id.starts_with("tone.eq.bluetooth.")
                    || id == "tone.eq.voice_reverb"
                    || id.starts_with("tone.eq.voice_reverb.")
            })
            .collect()
    }

    pub async fn library_capabilities(
        &self,
        preset_id: Option<&str>,
    ) -> Result<LibraryCapabilitiesInfo, ServiceError> {
        let (profile, profile_source) = match preset_id {
            Some(id) => {
                let record = self.library_get(id).await?;
                self.profile_for_library(&record)
            }
            None => (self.default_profile(), ProfileSource::Default),
        };
        Ok(LibraryCapabilitiesInfo {
            profile_id: profile.profile_id.clone(),
            hardware_verified: profile.hardware_verified,
            profile_source,
            capabilities: self.library_capability_views(profile),
            neutral_tone: neutral_tone(),
        })
    }

    pub async fn library_rename(
        &self,
        id: &str,
        name: &str,
    ) -> Result<LibraryPresetSummary, ServiceError> {
        let library = self.library()?;
        library
            .rename(id, name)
            .await
            .map_err(library_service_error)
    }

    pub async fn library_copy(&self, id: &str) -> Result<LibraryPresetSummary, ServiceError> {
        let library = self.library()?;
        library.copy(id).await.map_err(library_service_error)
    }

    pub async fn library_delete(
        &self,
        id: &str,
        allow_destructive: bool,
    ) -> Result<(), ServiceError> {
        if !allow_destructive {
            return Err(ServiceError::ConfirmationRequired);
        }
        let library = self.library()?;
        library.delete(id).await.map_err(library_service_error)
    }

    pub async fn library_import(&self, path: &str) -> Result<LibraryImportResult, ServiceError> {
        let library = self.library()?;
        library
            .import(std::path::Path::new(path))
            .await
            .map_err(library_service_error)
    }

    pub async fn library_export(
        &self,
        path: &str,
        ids: Option<Vec<String>>,
        overwrite: bool,
    ) -> Result<usize, ServiceError> {
        if matches!(&ids, Some(ids) if ids.is_empty()) {
            return Err(library_invalid_value("the id list must not be empty"));
        }
        let library = self.library()?;
        library
            .export(std::path::Path::new(path), ids, overwrite)
            .await
            .map_err(library_service_error)
    }

    pub async fn library_update(
        &self,
        id: &str,
        tone: ToneState,
        expected_updated_at: Option<String>,
    ) -> Result<LibraryPreset, ServiceError> {
        let record = self.library_get(id).await?;
        if let Some(expected) = expected_updated_at.as_deref()
            && expected != record.updated_at
        {
            return Err(library_service_error(LibraryError::Conflict));
        }
        let (profile, _) = self.profile_for_library(&record);
        ensure_complete_tone(&tone)?;
        validate_snapshot_against_profile(&tone, profile)?;
        let library = self.library()?;
        library
            .update_tone(id, tone, expected_updated_at.as_deref())
            .await
            .map_err(library_service_error)
    }

    pub async fn library_create(
        &self,
        name: &str,
        tone: Option<ToneState>,
    ) -> Result<LibraryPreset, ServiceError> {
        validate_preset_name(name).map_err(|error| ServiceError::Library {
            reason: "library.invalid_name".into(),
            message: error.to_string(),
        })?;
        let tone = tone.unwrap_or_else(neutral_tone);
        ensure_complete_tone(&tone)?;
        let profile = self.default_profile();
        validate_snapshot_against_profile(&tone, profile)?;
        let library = self.library()?;
        library
            .insert(NewLibraryPreset {
                name: name.into(),
                tone,
                source: None,
                captured_at: None,
            })
            .await
            .map_err(library_service_error)
    }

    pub async fn shutdown(&self) {
        let library = {
            let mut slot = self.library.lock().unwrap();
            match std::mem::replace(
                &mut *slot,
                LibrarySlot::Unavailable {
                    reason: "library.unavailable".into(),
                    message: "the service is shutting down".into(),
                },
            ) {
                LibrarySlot::Ready(library) => Some(library),
                LibrarySlot::Unavailable { .. } => None,
            }
        };
        if let Some(library) = library {
            library.shutdown();
        }
        let mut slot = self.session.lock().await;
        self.cleanup_session(&mut slot).await;
    }

    async fn resolve_selector(
        &self,
        selector: &DeviceSelector,
    ) -> Result<DeviceSummary, ServiceError> {
        let snapshot = self.scan_snapshot();
        if let Some(summary) = self.match_selector(selector, &snapshot)? {
            return Ok(summary);
        }
        // The caller holds scan_guard; connect holds it across this call.
        self.scan_locked(self.config.default_scan_timeout).await?;
        let snapshot = self.scan_snapshot();
        self.match_selector(selector, &snapshot)?
            .ok_or(ServiceError::DeviceNotFound)
    }

    fn scan_snapshot(&self) -> Vec<DeviceSummary> {
        self.last_scan.lock().unwrap().clone()
    }

    fn match_selector(
        &self,
        selector: &DeviceSelector,
        devices: &[DeviceSummary],
    ) -> Result<Option<DeviceSummary>, ServiceError> {
        match selector {
            DeviceSelector::Auto => {
                let matches: Vec<&DeviceSummary> = devices
                    .iter()
                    .filter(|summary| self.is_supported(summary))
                    .collect();
                match matches.len() {
                    0 => Ok(None),
                    1 => Ok(Some(matches[0].clone())),
                    _ => Err(ServiceError::InvalidArgument(
                        "multiple supported devices found".into(),
                    )),
                }
            }
            DeviceSelector::Id { id } => {
                Ok(devices.iter().find(|summary| summary.id == *id).cloned())
            }
            DeviceSelector::BleName { name } => {
                let matches: Vec<&DeviceSummary> = devices
                    .iter()
                    .filter(|summary| summary.name.as_deref() == Some(name.as_str()))
                    .collect();
                match matches.len() {
                    0 => Ok(None),
                    1 => Ok(Some(matches[0].clone())),
                    _ => Err(ServiceError::InvalidArgument(
                        "multiple devices with that BLE name".into(),
                    )),
                }
            }
        }
    }

    fn is_supported_name(&self, name: Option<&str>) -> bool {
        name.and_then(|name| self.profiles.find_by_ble_name(name))
            .is_some_and(is_supported_profile)
    }

    fn is_supported(&self, summary: &DeviceSummary) -> bool {
        self.is_supported_name(summary.name.as_deref())
    }

    fn profile_for(&self, summary: &DeviceSummary) -> Result<&DeviceProfile, ServiceError> {
        let name = summary
            .name
            .as_deref()
            .ok_or(ServiceError::DeviceNotFound)?;
        let profile = self
            .profiles
            .find_by_ble_name(name)
            .ok_or(ServiceError::DeviceNotFound)?;
        if !is_supported_profile(profile) {
            return Err(ServiceError::DeviceNotFound);
        }
        Ok(profile)
    }

    fn default_profile(&self) -> &DeviceProfile {
        self.profiles
            .get(&ProfileId("nexg2/0".into()))
            .expect("the embedded nexg2/0 profile is present")
    }

    fn profile_for_library(&self, record: &LibraryPreset) -> (&DeviceProfile, ProfileSource) {
        let Some(source) = &record.source else {
            return (self.default_profile(), ProfileSource::Default);
        };
        if let Some(name) = source.device_name.as_deref()
            && let Some(profile) = self.profiles.find_by_ble_name(name)
            && is_supported_profile(profile)
        {
            return (profile, ProfileSource::Record);
        }
        (self.default_profile(), ProfileSource::Fallback)
    }

    async fn drain_link_events(&self, slot: &mut SessionSlot) -> Result<Drain, ServiceError> {
        let mut trigger = false;
        let mut closed = false;
        let mut hit_limit = true;
        {
            let Some(events) = slot.link_events.as_mut() else {
                return Ok(Drain::Clean);
            };
            for _ in 0..256 {
                match events.try_recv() {
                    Ok(
                        LinkEvent::Reconnected | LinkEvent::Disconnected | LinkEvent::NeedsResync,
                    ) => {
                        trigger = true;
                    }
                    Ok(LinkEvent::Frame(_) | LinkEvent::ProtocolError(_)) => {}
                    Err(broadcast::error::TryRecvError::Lagged(_)) => trigger = true,
                    Err(broadcast::error::TryRecvError::Empty) => {
                        hit_limit = false;
                        break;
                    }
                    Err(broadcast::error::TryRecvError::Closed) => {
                        hit_limit = false;
                        closed = true;
                        break;
                    }
                }
            }
        }
        if trigger {
            slot.needs_resync = true;
            Self::invalidate_non_base(slot);
        }
        if closed {
            self.cleanup_session(slot).await;
            return Err(ServiceError::NotConnected);
        }
        if trigger || hit_limit {
            Ok(Drain::Trigger)
        } else {
            Ok(Drain::Clean)
        }
    }

    async fn finish_read(&self, slot: &mut SessionSlot) -> Result<bool, ServiceError> {
        match self.drain_link_events(slot).await? {
            Drain::Clean => Ok(false),
            Drain::Trigger => Ok(true),
        }
    }

    async fn prepare_session(&self, slot: &mut SessionSlot) -> Result<(), ServiceError> {
        let first = self.drain_link_events(slot).await?;
        let mut dirty = slot.needs_resync
            || !self.base_complete(&slot.state)
            || matches!(first, Drain::Trigger);
        let mut retried = false;
        while dirty {
            if let Err(error) = self.resync_slot(slot).await {
                slot.needs_resync = true;
                return Err(self.normalize_session_error(slot, error).await);
            }
            if !self.base_complete(&slot.state) {
                slot.needs_resync = true;
                return Err(ServiceError::Unavailable("resync".into()));
            }
            if matches!(self.drain_link_events(slot).await?, Drain::Trigger) {
                if retried {
                    slot.needs_resync = true;
                    return Err(ServiceError::Unavailable("resync".into()));
                }
                retried = true;
                dirty = true;
            } else {
                dirty = false;
            }
        }
        slot.needs_resync = false;
        Ok(())
    }

    async fn resync_slot(&self, slot: &mut SessionSlot) -> Result<(), ServiceError> {
        Self::invalidate_non_base(slot);
        let SessionSlot { session, state, .. } = &mut *slot;
        let session = session.as_ref().ok_or(ServiceError::NotConnected)?;
        self.resync(&session.executor, state).await
    }

    async fn normalize_session_error(
        &self,
        slot: &mut SessionSlot,
        error: ServiceError,
    ) -> ServiceError {
        if is_session_dead(&error) {
            self.cleanup_session(slot).await;
            ServiceError::NotConnected
        } else {
            error
        }
    }

    async fn cleanup_session(&self, slot: &mut SessionSlot) {
        let session = slot.session.take();
        slot.state = DeviceState::default();
        slot.preset_cache = PresetCache::default();
        slot.link_events = None;
        slot.needs_resync = false;
        if let Some(session) = session {
            let _ = tokio::time::timeout(Duration::from_secs(2), session.link.shutdown()).await;
            self.best_effort_disconnect(&session.device_id).await;
        }
        *self.status.lock().unwrap() = ServiceStatus {
            connected: false,
            device: None,
        };
    }

    async fn best_effort_disconnect(&self, device: &DeviceId) {
        let _ =
            tokio::time::timeout(Duration::from_secs(2), self.transport.disconnect(device)).await;
    }

    fn invalidate_non_base(slot: &mut SessionSlot) {
        slot.state.tone = None;
        slot.state.tone_set = None;
        slot.state.mixer = None;
        slot.state.tools = None;
        slot.state.clone_eq = None;
        slot.state.lamp = None;
        slot.state.reset_status = None;
        slot.state.wireless = None;
        slot.preset_cache = PresetCache::default();
    }

    fn base_complete(&self, state: &DeviceState) -> bool {
        (self.command_map.spec(CommandId::GetVersion).is_none() || state.version.is_some())
            && (self.command_map.spec(CommandId::GetActiveState).is_none()
                || state.active_state.is_some())
            && (self.command_map.spec(CommandId::GetDeviceId).is_none() || state.identity.is_some())
            && (self
                .command_map
                .spec(CommandId::GetGlobalSettings)
                .is_none()
                || state.global.is_some())
    }

    fn read_plan(command: Command) -> CommandPlan {
        CommandPlan {
            steps: vec![PlanStep {
                command,
                timeout: None,
                requires_fresh_state: false,
            }],
            allow_destructive: false,
        }
    }

    async fn resync(
        &self,
        executor: &Executor,
        state: &mut DeviceState,
    ) -> Result<(), ServiceError> {
        for id in [
            CommandId::GetVersion,
            CommandId::GetActiveState,
            CommandId::GetDeviceId,
            CommandId::GetGlobalSettings,
        ] {
            if self.command_map.spec(id).is_none() {
                continue;
            }
            let plan = Self::read_plan(Command {
                id,
                params: CommandParams::None,
            });
            let PlanOutcome::Completed { events } = Self::execute_read(executor, &plan).await?;
            for event in &events {
                state.apply(event);
            }
        }
        Ok(())
    }

    async fn execute_read(
        executor: &Executor,
        plan: &CommandPlan,
    ) -> Result<PlanOutcome, ServiceError> {
        // A canceled read leaves its pending in the link until the worker
        // settles, so wait it out instead of replaying into Busy.
        let deadline = Instant::now() + enya_protocol::link::DEFAULT_WRITE_TIMEOUT;
        loop {
            match executor.execute(plan).await {
                // Busy means LinkTask rejected the step before writing; read-only replays are safe
                Err(PlanError::Link(LinkError::Busy)) => {
                    if Instant::now() >= deadline {
                        return Err(ServiceError::Unavailable("link_busy".into()));
                    }
                    tokio::time::sleep(BUSY_RETRY_DELAY).await;
                }
                result => return result.map_err(Into::into),
            }
        }
    }

    async fn execute_write(
        executor: &Executor,
        plan: &CommandPlan,
    ) -> Result<PlanOutcome, ServiceError> {
        // Busy means LinkTask rejected the step before writing; a sent frame is never replayed.
        // A response can arrive before the worker's Written event clears the busy flag, so wait
        // the same budget as a read instead of failing a fresh-state push.
        let deadline = Instant::now() + enya_protocol::link::DEFAULT_WRITE_TIMEOUT;
        loop {
            match executor.execute(plan).await {
                Err(PlanError::Link(LinkError::Busy)) => {
                    if Instant::now() >= deadline {
                        return Err(ServiceError::Plan(PlanError::Link(LinkError::Busy)));
                    }
                    tokio::time::sleep(BUSY_RETRY_DELAY).await;
                }
                result => return result.map_err(Into::into),
            }
        }
    }
}

fn preset_changed() -> ServiceError {
    ServiceError::Library {
        reason: "library.preset_changed".into(),
        message: "the active preset changed during the transfer".into(),
    }
}

fn incomplete_tone() -> ServiceError {
    ServiceError::Library {
        reason: "library.incomplete_tone".into(),
        message: "the tone snapshot is incomplete".into(),
    }
}

fn library_service_error(error: LibraryError) -> ServiceError {
    ServiceError::Library {
        reason: error.reason().into(),
        message: error.to_string(),
    }
}

fn library_invalid_value(message: impl Into<String>) -> ServiceError {
    ServiceError::Library {
        reason: "library.invalid_value".into(),
        message: message.into(),
    }
}

fn fresh_state_retry(error: &ServiceError) -> Option<Duration> {
    let link_error = match error {
        ServiceError::Link(error) => error,
        ServiceError::Plan(PlanError::Link(error)) => error,
        _ => return None,
    };
    match link_error {
        LinkError::Busy => Some(BUSY_RETRY_DELAY),
        LinkError::Quarantined { until } => Some(until.saturating_duration_since(Instant::now())),
        LinkError::NeedsReconnect
        | LinkError::Disconnected
        | LinkError::Gap
        | LinkError::PartialWrite => Some(Duration::ZERO),
        _ => None,
    }
}

fn clear_preset_chain(state: &mut DeviceState) {
    state.tone = None;
    state.clone_eq = None;
    state.tone_set = None;
}

#[derive(Clone, Copy)]
enum PresetValidation<'a> {
    Library(&'a DeviceProfile),
    Factory,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PresetVerification {
    Guaranteed,
    Exact,
}

struct PresetWriteOutcome {
    pub name: ToneNameState,
    pub tone: ToneState,
    pub tone_set: ToneSetState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ToneBlock {
    GuitarEq,
    VoiceEq,
    BtEq,
    VoiceReverb,
    Comp,
    Dist,
    Octave,
    Fx,
    Dry,
    Delay,
    Reverb,
}

impl ToneBlock {
    const ALL: [ToneBlock; 11] = [
        Self::GuitarEq,
        Self::VoiceEq,
        Self::BtEq,
        Self::VoiceReverb,
        Self::Comp,
        Self::Dist,
        Self::Octave,
        Self::Fx,
        Self::Dry,
        Self::Delay,
        Self::Reverb,
    ];

    fn read_command(self) -> CommandId {
        match self {
            Self::GuitarEq => CommandId::GetGuitarEq,
            Self::VoiceEq => CommandId::GetVoiceEq,
            Self::BtEq => CommandId::GetBtEq,
            Self::VoiceReverb => CommandId::GetVoiceReverb,
            Self::Comp => CommandId::GetComp,
            Self::Dist => CommandId::GetDist,
            Self::Octave => CommandId::GetOctave,
            Self::Fx => CommandId::GetFx,
            Self::Dry => CommandId::GetDry,
            Self::Delay => CommandId::GetDelay,
            Self::Reverb => CommandId::GetReverb,
        }
    }

    fn write_command(self) -> CommandId {
        match self {
            Self::GuitarEq => CommandId::SetGuitarEq,
            Self::VoiceEq => CommandId::SetVoiceEq,
            Self::BtEq => CommandId::SetBtEq,
            Self::VoiceReverb => CommandId::SetVoiceReverb,
            Self::Comp => CommandId::SetComp,
            Self::Dist => CommandId::SetDist,
            Self::Octave => CommandId::SetOctave,
            Self::Fx => CommandId::SetFx,
            Self::Dry => CommandId::SetDry,
            Self::Delay => CommandId::SetDelay,
            Self::Reverb => CommandId::SetReverb,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::GuitarEq => "guitar_eq",
            Self::VoiceEq => "voice_eq",
            Self::BtEq => "bt_eq",
            Self::VoiceReverb => "voice_reverb",
            Self::Comp => "comp",
            Self::Dist => "dist",
            Self::Octave => "octave",
            Self::Fx => "fx",
            Self::Dry => "dry",
            Self::Delay => "delay",
            Self::Reverb => "reverb",
        }
    }

    fn capability_prefix(self) -> &'static str {
        match self {
            Self::GuitarEq => "tone.eq.guitar.",
            Self::VoiceEq => "tone.eq.voice.",
            Self::BtEq => "tone.eq.bluetooth.",
            Self::VoiceReverb => "tone.eq.voice_reverb.",
            Self::Comp => "tone.effects.comp.",
            Self::Dist => "tone.effects.dist.",
            Self::Octave => "tone.effects.octave.",
            Self::Fx => "tone.effects.fx.",
            Self::Dry => "tone.effects.dry.",
            Self::Delay => "tone.effects.delay.",
            Self::Reverb => "tone.effects.reverb.",
        }
    }

    fn from_capability_id(id: &str) -> Option<Self> {
        // VoiceReverb must be checked before VoiceEq: "tone.eq.voice." is a
        // prefix of "tone.eq.voice_reverb.".
        if id.starts_with(Self::VoiceReverb.capability_prefix()) {
            return Some(Self::VoiceReverb);
        }
        Self::ALL
            .into_iter()
            .find(|block| id.starts_with(block.capability_prefix()))
    }

    fn has_kind(self) -> bool {
        matches!(
            self,
            Self::GuitarEq
                | Self::VoiceEq
                | Self::BtEq
                | Self::VoiceReverb
                | Self::Fx
                | Self::Delay
                | Self::Reverb
        )
    }

    fn is_read_only_kind(self) -> bool {
        matches!(
            self,
            Self::GuitarEq | Self::VoiceEq | Self::BtEq | Self::VoiceReverb
        )
    }
}

fn state_missing() -> ServiceError {
    ServiceError::Unavailable("state_missing".into())
}

fn tone_block_present(tone: Option<&ToneState>, block: ToneBlock) -> bool {
    let Some(tone) = tone else {
        return false;
    };
    match block {
        ToneBlock::GuitarEq => tone.guitar_eq.is_some(),
        ToneBlock::VoiceEq => tone.voice_eq.is_some(),
        ToneBlock::BtEq => tone.bt_eq.is_some(),
        ToneBlock::VoiceReverb => tone.voice_reverb.is_some(),
        ToneBlock::Comp => tone.comp.is_some(),
        ToneBlock::Dist => tone.dist.is_some(),
        ToneBlock::Octave => tone.octave.is_some(),
        ToneBlock::Fx => tone.fx.is_some(),
        ToneBlock::Dry => tone.dry.is_some(),
        ToneBlock::Delay => tone.delay.is_some(),
        ToneBlock::Reverb => tone.reverb.is_some(),
    }
}

fn merge_tone(target: &mut ToneState, source: &ToneState) {
    target.guitar_eq = source.guitar_eq.or(target.guitar_eq);
    target.voice_eq = source.voice_eq.or(target.voice_eq);
    target.bt_eq = source.bt_eq.or(target.bt_eq);
    target.voice_reverb = source.voice_reverb.or(target.voice_reverb);
    target.comp = source.comp.or(target.comp);
    target.dist = source.dist.or(target.dist);
    target.octave = source.octave.or(target.octave);
    target.fx = source.fx.or(target.fx);
    target.dry = source.dry.or(target.dry);
    target.delay = source.delay.or(target.delay);
    target.reverb = source.reverb.or(target.reverb);
}

fn read_back_failed(block: ToneBlock, error: ServiceError) -> ServiceError {
    match error {
        ServiceError::Unavailable(reason)
            if reason == "state_missing" || reason == "ambiguous_read_back" =>
        {
            ServiceError::EffectNotApplied {
                details: ApiErrorDetails::ToneBlock {
                    block: block.name().into(),
                    reason: "read_back_failed".into(),
                },
            }
        }
        error => error,
    }
}

fn ensure_complete_tone(tone: &ToneState) -> Result<(), ServiceError> {
    for block in ToneBlock::ALL {
        if tone_block_switch(tone, block).is_none() {
            return Err(incomplete_tone());
        }
    }
    Ok(())
}

fn neutral_tone() -> ToneState {
    ToneState {
        guitar_eq: Some(EqState {
            switch: 0,
            kind: 0,
            bands: [12; 10],
            level: 60,
        }),
        voice_eq: Some(EqState {
            switch: 0,
            kind: 0,
            bands: [12; 10],
            level: 60,
        }),
        bt_eq: Some(EqState {
            switch: 0,
            kind: 0,
            bands: [12; 10],
            level: 60,
        }),
        voice_reverb: Some(VoiceReverbState {
            switch: 0,
            kind: 0,
            level: 50,
        }),
        comp: Some(CompState {
            switch: 0,
            attack: 10,
            release: 10,
            level: 50,
            ratio: 5,
            threshold: 50,
        }),
        dist: Some(DistState {
            switch: 0,
            level: 75,
            gain: 55,
            tone: 60,
            mix: 100,
        }),
        octave: Some(OctaveState {
            switch: 0,
            dry: 100,
            wet: 50,
        }),
        fx: Some(FxState {
            switch: 0,
            kind: 0,
            pre_delay: 50,
            level: 60,
            rate: 75,
            depth: 13,
            range: 0,
            mix: 0,
        }),
        dry: Some(DryState {
            switch: 0,
            level: 100,
        }),
        delay: Some(DelayState {
            switch: 0,
            kind: 0,
            time: 450,
            feedback: 13,
            level: 50,
        }),
        reverb: Some(ReverbState {
            switch: 0,
            kind: 0,
            decay: 25,
            pre_delay: 20,
            lp: 75,
            hp: 45,
            level: 50,
        }),
    }
}

fn zero_fx_fields(tone: &mut ToneState) {
    if let Some(fx) = tone.fx.as_mut() {
        fx.pre_delay = 0;
        fx.level = 0;
        fx.depth = 0;
        fx.rate = 0;
        fx.range = 0;
        fx.mix = 0;
    }
}

fn invalidate_tone_block(state: &mut DeviceState, block: ToneBlock) {
    let Some(tone) = state.tone.as_mut() else {
        return;
    };
    match block {
        ToneBlock::GuitarEq => tone.guitar_eq = None,
        ToneBlock::VoiceEq => tone.voice_eq = None,
        ToneBlock::BtEq => tone.bt_eq = None,
        ToneBlock::VoiceReverb => tone.voice_reverb = None,
        ToneBlock::Comp => tone.comp = None,
        ToneBlock::Dist => tone.dist = None,
        ToneBlock::Octave => tone.octave = None,
        ToneBlock::Fx => tone.fx = None,
        ToneBlock::Dry => tone.dry = None,
        ToneBlock::Delay => tone.delay = None,
        ToneBlock::Reverb => tone.reverb = None,
    }
    if *tone == ToneState::default() {
        state.tone = None;
    }
}

fn tone_block_switch(tone: &ToneState, block: ToneBlock) -> Option<u8> {
    match block {
        ToneBlock::GuitarEq => tone.guitar_eq.map(|value| value.switch),
        ToneBlock::VoiceEq => tone.voice_eq.map(|value| value.switch),
        ToneBlock::BtEq => tone.bt_eq.map(|value| value.switch),
        ToneBlock::VoiceReverb => tone.voice_reverb.map(|value| value.switch),
        ToneBlock::Comp => tone.comp.map(|value| value.switch),
        ToneBlock::Dist => tone.dist.map(|value| value.switch),
        ToneBlock::Octave => tone.octave.map(|value| value.switch),
        ToneBlock::Fx => tone.fx.map(|value| value.switch),
        ToneBlock::Dry => tone.dry.map(|value| value.switch),
        ToneBlock::Delay => tone.delay.map(|value| value.switch),
        ToneBlock::Reverb => tone.reverb.map(|value| value.switch),
    }
}

fn tone_block_kind(tone: &ToneState, block: ToneBlock) -> Option<u8> {
    match block {
        ToneBlock::GuitarEq => tone.guitar_eq.map(|value| value.kind),
        ToneBlock::VoiceEq => tone.voice_eq.map(|value| value.kind),
        ToneBlock::BtEq => tone.bt_eq.map(|value| value.kind),
        ToneBlock::VoiceReverb => tone.voice_reverb.map(|value| value.kind),
        ToneBlock::Fx => tone.fx.map(|value| value.kind),
        ToneBlock::Delay => tone.delay.map(|value| value.kind),
        ToneBlock::Reverb => tone.reverb.map(|value| value.kind),
        ToneBlock::Comp | ToneBlock::Dist | ToneBlock::Octave | ToneBlock::Dry => None,
    }
}

fn expected_block(
    block: ToneBlock,
    snapshot: &ToneState,
    target_kind: Option<u8>,
) -> Result<ToneState, ServiceError> {
    let kind = if block.is_read_only_kind() {
        target_kind.ok_or_else(|| ServiceError::Unavailable("state_missing".into()))?
    } else if block.has_kind() {
        tone_block_kind(snapshot, block).ok_or_else(incomplete_tone)?
    } else {
        0
    };
    let mut tone = ToneState::default();
    match block {
        ToneBlock::GuitarEq => {
            let value = snapshot.guitar_eq.ok_or_else(incomplete_tone)?;
            tone.guitar_eq = Some(EqState { kind, ..value });
        }
        ToneBlock::VoiceEq => {
            let value = snapshot.voice_eq.ok_or_else(incomplete_tone)?;
            tone.voice_eq = Some(EqState { kind, ..value });
        }
        ToneBlock::BtEq => {
            let value = snapshot.bt_eq.ok_or_else(incomplete_tone)?;
            tone.bt_eq = Some(EqState { kind, ..value });
        }
        ToneBlock::VoiceReverb => {
            let value = snapshot.voice_reverb.ok_or_else(incomplete_tone)?;
            tone.voice_reverb = Some(VoiceReverbState { kind, ..value });
        }
        ToneBlock::Comp => {
            tone.comp = Some(snapshot.comp.ok_or_else(incomplete_tone)?);
        }
        ToneBlock::Dist => {
            tone.dist = Some(snapshot.dist.ok_or_else(incomplete_tone)?);
        }
        ToneBlock::Octave => {
            tone.octave = Some(snapshot.octave.ok_or_else(incomplete_tone)?);
        }
        ToneBlock::Fx => {
            let value = snapshot.fx.ok_or_else(incomplete_tone)?;
            tone.fx = Some(FxState { kind, ..value });
        }
        ToneBlock::Dry => {
            tone.dry = Some(snapshot.dry.ok_or_else(incomplete_tone)?);
        }
        ToneBlock::Delay => {
            let value = snapshot.delay.ok_or_else(incomplete_tone)?;
            tone.delay = Some(DelayState { kind, ..value });
        }
        ToneBlock::Reverb => {
            let value = snapshot.reverb.ok_or_else(incomplete_tone)?;
            tone.reverb = Some(ReverbState { kind, ..value });
        }
    }
    Ok(tone)
}

fn tone_block_payload(block: ToneBlock, tone: &ToneState) -> Result<CommandParams, ServiceError> {
    let params = match block {
        ToneBlock::GuitarEq => {
            let value = tone.guitar_eq.ok_or_else(state_missing)?;
            CommandParams::Eq {
                switch: value.switch,
                kind: value.kind,
                bands: value.bands,
                level: value.level,
            }
        }
        ToneBlock::VoiceEq => {
            let value = tone.voice_eq.ok_or_else(state_missing)?;
            CommandParams::Eq {
                switch: value.switch,
                kind: value.kind,
                bands: value.bands,
                level: value.level,
            }
        }
        ToneBlock::BtEq => {
            let value = tone.bt_eq.ok_or_else(state_missing)?;
            CommandParams::Eq {
                switch: value.switch,
                kind: value.kind,
                bands: value.bands,
                level: value.level,
            }
        }
        ToneBlock::VoiceReverb => {
            let value = tone.voice_reverb.ok_or_else(state_missing)?;
            CommandParams::VoiceReverb {
                switch: value.switch,
                kind: value.kind,
                level: value.level,
            }
        }
        ToneBlock::Comp => {
            let value = tone.comp.ok_or_else(state_missing)?;
            CommandParams::Comp {
                switch: value.switch,
                attack: value.attack,
                release: value.release,
                level: value.level,
                ratio: value.ratio,
                threshold: value.threshold,
            }
        }
        ToneBlock::Dist => {
            let value = tone.dist.ok_or_else(state_missing)?;
            CommandParams::Dist {
                switch: value.switch,
                level: value.level,
                gain: value.gain,
                tone: value.tone,
                mix: value.mix,
            }
        }
        ToneBlock::Octave => {
            let value = tone.octave.ok_or_else(state_missing)?;
            CommandParams::Octave {
                switch: value.switch,
                dry: value.dry,
                wet: value.wet,
            }
        }
        ToneBlock::Fx => {
            let value = tone.fx.ok_or_else(state_missing)?;
            fx_command_params(&value)?
        }
        ToneBlock::Dry => {
            let value = tone.dry.ok_or_else(state_missing)?;
            CommandParams::Dry {
                switch: value.switch,
                level: value.level,
            }
        }
        ToneBlock::Delay => {
            let value = tone.delay.ok_or_else(state_missing)?;
            CommandParams::Delay {
                switch: value.switch,
                kind: value.kind,
                time: value.time,
                feedback: value.feedback,
                level: value.level,
            }
        }
        ToneBlock::Reverb => {
            let value = tone.reverb.ok_or_else(state_missing)?;
            CommandParams::Reverb {
                switch: value.switch,
                kind: value.kind,
                decay: value.decay,
                pre_delay: value.pre_delay,
                lp: value.lp,
                hp: value.hp,
                level: value.level,
            }
        }
    };
    Ok(params)
}

fn block_matches(
    block: ToneBlock,
    expected: &ToneState,
    actual: &ToneState,
) -> Result<(), ServiceError> {
    let expected_switch = tone_block_switch(expected, block).ok_or_else(state_missing)?;
    let switch = tone_block_switch(actual, block).ok_or_else(state_missing)?;
    if switch != expected_switch {
        return Err(block_mismatch(block));
    }
    if switch == 0 {
        return Ok(());
    }
    if block.has_kind() && tone_block_kind(expected, block) != tone_block_kind(actual, block) {
        return Err(block_mismatch(block));
    }
    for param in block_params(block, tone_block_kind(actual, block)) {
        let expected_value = tone_block_field(expected, block, param)?;
        let actual_value = tone_block_field(actual, block, param)?;
        if expected_value != actual_value {
            return Err(block_mismatch(block));
        }
    }
    Ok(())
}

fn block_matches_exact(
    block: ToneBlock,
    expected: &ToneState,
    actual: &ToneState,
) -> Result<(), ServiceError> {
    if block.has_kind() && tone_block_kind(expected, block) != tone_block_kind(actual, block) {
        return Err(block_mismatch(block));
    }
    for param in block_params(block, tone_block_kind(actual, block)) {
        let expected_value = tone_block_field(expected, block, param)?;
        let actual_value = tone_block_field(actual, block, param)?;
        if expected_value != actual_value {
            return Err(block_mismatch(block));
        }
    }
    Ok(())
}

fn block_params(block: ToneBlock, kind: Option<u8>) -> &'static [&'static str] {
    match block {
        ToneBlock::GuitarEq | ToneBlock::VoiceEq | ToneBlock::BtEq => &[
            "switch", "level", "band0", "band1", "band2", "band3", "band4", "band5", "band6",
            "band7", "band8", "band9",
        ],
        ToneBlock::VoiceReverb => &["switch", "level"],
        ToneBlock::Comp => &["switch", "attack", "release", "level", "ratio", "threshold"],
        ToneBlock::Dist => &["switch", "level", "gain", "tone", "mix"],
        ToneBlock::Octave => &["switch", "dry", "wet"],
        ToneBlock::Fx => match kind {
            Some(0) => &["switch", "pre_delay", "level", "depth", "rate"],
            Some(3) => &["switch", "depth", "rate", "range", "mix"],
            _ => &["switch", "depth", "rate"],
        },
        ToneBlock::Dry => &["switch", "level"],
        ToneBlock::Delay => &["switch", "time", "feedback", "level"],
        ToneBlock::Reverb => &["switch", "decay", "pre_delay", "lp", "hp", "level"],
    }
}

fn block_mismatch(block: ToneBlock) -> ServiceError {
    ServiceError::EffectNotApplied {
        details: ApiErrorDetails::ToneBlock {
            block: block.name().into(),
            reason: "mismatch".into(),
        },
    }
}

fn read_back_error(error: ServiceError) -> ServiceError {
    match &error {
        ServiceError::Ble(BleError::DeviceNotFound(_))
        | ServiceError::Link(LinkError::Shutdown)
        | ServiceError::Link(LinkError::Transport(BleError::DeviceNotFound(_)))
        | ServiceError::Plan(PlanError::Link(LinkError::Shutdown))
        | ServiceError::Plan(PlanError::Link(LinkError::Transport(BleError::DeviceNotFound(_))))
        | ServiceError::Link(
            LinkError::NeedsReconnect
            | LinkError::Disconnected
            | LinkError::Gap
            | LinkError::PartialWrite
            | LinkError::Quarantined { .. }
            | LinkError::Busy,
        )
        | ServiceError::Plan(PlanError::Link(
            LinkError::NeedsReconnect
            | LinkError::Disconnected
            | LinkError::Gap
            | LinkError::PartialWrite
            | LinkError::Quarantined { .. }
            | LinkError::Busy,
        )) => error,
        _ => state_missing(),
    }
}

fn identity_error(error: ServiceError) -> ServiceError {
    match read_back_error(error) {
        ServiceError::Unavailable(reason) if reason == "state_missing" => {
            ServiceError::Unavailable("device_identity".into())
        }
        other => other,
    }
}

fn tone_block_field(
    tone: &ToneState,
    block: ToneBlock,
    param: &str,
) -> Result<CapabilityValue, ServiceError> {
    match block {
        ToneBlock::GuitarEq => eq_field(tone.guitar_eq.as_ref().ok_or_else(state_missing)?, param),
        ToneBlock::VoiceEq => eq_field(tone.voice_eq.as_ref().ok_or_else(state_missing)?, param),
        ToneBlock::BtEq => eq_field(tone.bt_eq.as_ref().ok_or_else(state_missing)?, param),
        ToneBlock::VoiceReverb => {
            voice_reverb_field(tone.voice_reverb.as_ref().ok_or_else(state_missing)?, param)
        }
        ToneBlock::Comp => comp_field(tone.comp.as_ref().ok_or_else(state_missing)?, param),
        ToneBlock::Dist => dist_field(tone.dist.as_ref().ok_or_else(state_missing)?, param),
        ToneBlock::Octave => octave_field(tone.octave.as_ref().ok_or_else(state_missing)?, param),
        ToneBlock::Fx => fx_field(tone.fx.as_ref().ok_or_else(state_missing)?, param),
        ToneBlock::Dry => dry_field(tone.dry.as_ref().ok_or_else(state_missing)?, param),
        ToneBlock::Delay => delay_field(tone.delay.as_ref().ok_or_else(state_missing)?, param),
        ToneBlock::Reverb => reverb_field(tone.reverb.as_ref().ok_or_else(state_missing)?, param),
    }
}

fn eq_field(eq: &EqState, param: &str) -> Result<CapabilityValue, ServiceError> {
    match param {
        "switch" => Ok(CapabilityValue::Boolean(eq.switch != 0)),
        "level" => Ok(CapabilityValue::Integer(i64::from(eq.level))),
        other => {
            let index = band_index(other).ok_or_else(|| unknown_tone_field(other))?;
            Ok(CapabilityValue::Integer(i64::from(eq.bands[index])))
        }
    }
}

fn comp_field(comp: &CompState, param: &str) -> Result<CapabilityValue, ServiceError> {
    let value = match param {
        "switch" => CapabilityValue::Boolean(comp.switch != 0),
        "attack" => CapabilityValue::Integer(i64::from(comp.attack)),
        "release" => CapabilityValue::Integer(i64::from(comp.release)),
        "level" => CapabilityValue::Integer(i64::from(comp.level)),
        "ratio" => CapabilityValue::Integer(i64::from(comp.ratio)),
        "threshold" => CapabilityValue::Integer(i64::from(comp.threshold)),
        other => return Err(unknown_tone_field(other)),
    };
    Ok(value)
}

fn dist_field(dist: &DistState, param: &str) -> Result<CapabilityValue, ServiceError> {
    let value = match param {
        "switch" => CapabilityValue::Boolean(dist.switch != 0),
        "level" => CapabilityValue::Integer(i64::from(dist.level)),
        "gain" => CapabilityValue::Integer(i64::from(dist.gain)),
        "tone" => CapabilityValue::Integer(i64::from(dist.tone)),
        "mix" => CapabilityValue::Integer(i64::from(dist.mix)),
        other => return Err(unknown_tone_field(other)),
    };
    Ok(value)
}

fn octave_field(octave: &OctaveState, param: &str) -> Result<CapabilityValue, ServiceError> {
    let value = match param {
        "switch" => CapabilityValue::Boolean(octave.switch != 0),
        "dry" => CapabilityValue::Integer(i64::from(octave.dry)),
        "wet" => CapabilityValue::Integer(i64::from(octave.wet)),
        other => return Err(unknown_tone_field(other)),
    };
    Ok(value)
}

fn fx_field(fx: &FxState, param: &str) -> Result<CapabilityValue, ServiceError> {
    let value = match param {
        "switch" => CapabilityValue::Boolean(fx.switch != 0),
        "kind" => CapabilityValue::Text(fx.kind.to_string()),
        "pre_delay" => CapabilityValue::Integer(i64::from(fx.pre_delay)),
        "level" => CapabilityValue::Integer(i64::from(fx.level)),
        "depth" => CapabilityValue::Integer(i64::from(fx.depth)),
        "rate" => CapabilityValue::Integer(i64::from(fx.rate)),
        "range" => CapabilityValue::Integer(i64::from(fx.range)),
        "mix" => CapabilityValue::Integer(i64::from(fx.mix)),
        other => return Err(unknown_tone_field(other)),
    };
    Ok(value)
}

fn dry_field(dry: &DryState, param: &str) -> Result<CapabilityValue, ServiceError> {
    let value = match param {
        "switch" => CapabilityValue::Boolean(dry.switch != 0),
        "level" => CapabilityValue::Integer(i64::from(dry.level)),
        other => return Err(unknown_tone_field(other)),
    };
    Ok(value)
}

fn delay_field(delay: &DelayState, param: &str) -> Result<CapabilityValue, ServiceError> {
    let value = match param {
        "switch" => CapabilityValue::Boolean(delay.switch != 0),
        "kind" => CapabilityValue::Text(delay.kind.to_string()),
        "time" => CapabilityValue::Integer(i64::from(delay.time)),
        "feedback" => CapabilityValue::Integer(i64::from(delay.feedback)),
        "level" => CapabilityValue::Integer(i64::from(delay.level)),
        other => return Err(unknown_tone_field(other)),
    };
    Ok(value)
}

fn reverb_field(reverb: &ReverbState, param: &str) -> Result<CapabilityValue, ServiceError> {
    let value = match param {
        "switch" => CapabilityValue::Boolean(reverb.switch != 0),
        "kind" => CapabilityValue::Text(reverb.kind.to_string()),
        "decay" => CapabilityValue::Integer(i64::from(reverb.decay)),
        "pre_delay" => CapabilityValue::Integer(i64::from(reverb.pre_delay)),
        "lp" => CapabilityValue::Integer(i64::from(reverb.lp)),
        "hp" => CapabilityValue::Integer(i64::from(reverb.hp)),
        "level" => CapabilityValue::Integer(i64::from(reverb.level)),
        other => return Err(unknown_tone_field(other)),
    };
    Ok(value)
}

fn voice_reverb_field(
    reverb: &VoiceReverbState,
    param: &str,
) -> Result<CapabilityValue, ServiceError> {
    let value = match param {
        "switch" => CapabilityValue::Boolean(reverb.switch != 0),
        "kind" => CapabilityValue::Text(reverb.kind.to_string()),
        "level" => CapabilityValue::Integer(i64::from(reverb.level)),
        other => return Err(unknown_tone_field(other)),
    };
    Ok(value)
}

fn global_field(global: &GlobalSettings, param: &str) -> Result<CapabilityValue, ServiceError> {
    let value = match param {
        "master_volume" => CapabilityValue::Integer(i64::from(global.master_volume)),
        "screen_light" => CapabilityValue::Integer(i64::from(global.screen_light)),
        "auto_close_time" => CapabilityValue::Text(global.auto_close_time.to_string()),
        "language" => CapabilityValue::Text(global.language.to_string()),
        "tuner_sound" => CapabilityValue::Text(global.tuner_sound.to_string()),
        other => return Err(unknown_setting_field(other)),
    };
    Ok(value)
}

fn lamp_field(lamp: &LampState, param: &str) -> Result<CapabilityValue, ServiceError> {
    let value = match param {
        "mode" => CapabilityValue::Text(lamp.mode.to_string()),
        "red" => CapabilityValue::Integer(i64::from(lamp.red)),
        "green" => CapabilityValue::Integer(i64::from(lamp.green)),
        "blue" => CapabilityValue::Integer(i64::from(lamp.blue)),
        other => return Err(unknown_setting_field(other)),
    };
    Ok(value)
}

fn tools_field(tools: &ToolsState, param: &str) -> Result<CapabilityValue, ServiceError> {
    let value = match param {
        "drum_follow" => CapabilityValue::Boolean(tools.drum_follow != 0),
        "drum_switch" => CapabilityValue::Boolean(tools.drum_switch != 0),
        "drum_style" => CapabilityValue::Text(tools.drum_style.to_string()),
        "bpm" => CapabilityValue::Integer(i64::from(tools.bpm)),
        "loop_volume" => CapabilityValue::Integer(i64::from(tools.loop_volume)),
        "drum_volume" => CapabilityValue::Integer(i64::from(tools.drum_volume)),
        other => return Err(unknown_setting_field(other)),
    };
    Ok(value)
}

fn unknown_setting_field(param: &str) -> ServiceError {
    ServiceError::Unavailable(format!("unknown setting field: {param}"))
}

fn switch_value(param: &str, value: &CapabilityValue) -> Result<u8, ServiceError> {
    match value {
        CapabilityValue::Boolean(on) => Ok(u8::from(*on)),
        _ => Err(ServiceError::InvalidArgument(format!(
            "{param} needs a boolean"
        ))),
    }
}

fn u8_value(param: &str, value: &CapabilityValue) -> Result<u8, ServiceError> {
    match value {
        CapabilityValue::Integer(integer) => u8::try_from(*integer)
            .map_err(|_| ServiceError::InvalidArgument(format!("{param} is out of range"))),
        CapabilityValue::Text(text) => text
            .parse::<u8>()
            .map_err(|_| ServiceError::InvalidArgument(format!("{param} is not a number"))),
        CapabilityValue::Boolean(_) => Err(ServiceError::InvalidArgument(format!(
            "{param} needs a number"
        ))),
    }
}

fn u16_value(param: &str, value: &CapabilityValue) -> Result<u16, ServiceError> {
    let CapabilityValue::Integer(integer) = value else {
        return Err(ServiceError::InvalidArgument(format!(
            "{param} needs an integer"
        )));
    };
    u16::try_from(*integer)
        .map_err(|_| ServiceError::InvalidArgument(format!("{param} is out of range")))
}

fn band_index(param: &str) -> Option<usize> {
    let index = param.strip_prefix("band")?.parse::<usize>().ok()?;
    (index < 10).then_some(index)
}

fn clone_gain_index(param: &str) -> Option<usize> {
    let index = param.strip_prefix("gain")?.parse::<usize>().ok()?;
    (index < 20).then_some(index)
}

fn unknown_tone_field(param: &str) -> ServiceError {
    ServiceError::Unavailable(format!("unknown tone field: {param}"))
}

fn eq_params(
    current: EqState,
    param: &str,
    value: &CapabilityValue,
) -> Result<CommandParams, ServiceError> {
    let mut eq = current;
    match param {
        "switch" => eq.switch = switch_value(param, value)?,
        "level" => eq.level = u16_value(param, value)?,
        other => {
            let index = band_index(other).ok_or_else(|| unknown_tone_field(other))?;
            eq.bands[index] = u16_value(param, value)?;
        }
    }
    Ok(CommandParams::Eq {
        switch: eq.switch,
        kind: eq.kind,
        bands: eq.bands,
        level: eq.level,
    })
}

fn clone_eq_field(clone_eq: &CloneEqState, param: &str) -> Result<CapabilityValue, ServiceError> {
    let index = clone_gain_index(param).ok_or_else(|| unknown_tone_field(param))?;
    Ok(CapabilityValue::Integer(i64::from(clone_eq.gains[index])))
}

fn clone_eq_params(
    current: CloneEqState,
    param: &str,
    value: &CapabilityValue,
) -> Result<CommandParams, ServiceError> {
    let mut clone_eq = current;
    let index = clone_gain_index(param).ok_or_else(|| unknown_tone_field(param))?;
    clone_eq.gains[index] = u16_value(param, value)?;
    Ok(CommandParams::CloneEq {
        switch: clone_eq.switch,
        kind: clone_eq.kind,
        freqs: clone_eq.freqs,
        gains: clone_eq.gains,
    })
}

fn comp_params(
    current: CompState,
    param: &str,
    value: &CapabilityValue,
) -> Result<CommandParams, ServiceError> {
    let mut comp = current;
    match param {
        "switch" => comp.switch = switch_value(param, value)?,
        "attack" => comp.attack = u16_value(param, value)?,
        "release" => comp.release = u16_value(param, value)?,
        "level" => comp.level = u16_value(param, value)?,
        "ratio" => comp.ratio = u16_value(param, value)?,
        "threshold" => comp.threshold = u16_value(param, value)?,
        other => return Err(unknown_tone_field(other)),
    }
    Ok(CommandParams::Comp {
        switch: comp.switch,
        attack: comp.attack,
        release: comp.release,
        level: comp.level,
        ratio: comp.ratio,
        threshold: comp.threshold,
    })
}

fn dist_params(
    current: DistState,
    param: &str,
    value: &CapabilityValue,
) -> Result<CommandParams, ServiceError> {
    let mut dist = current;
    match param {
        "switch" => dist.switch = switch_value(param, value)?,
        "level" => dist.level = u16_value(param, value)?,
        "gain" => dist.gain = u16_value(param, value)?,
        "tone" => dist.tone = u16_value(param, value)?,
        "mix" => dist.mix = u16_value(param, value)?,
        other => return Err(unknown_tone_field(other)),
    }
    Ok(CommandParams::Dist {
        switch: dist.switch,
        level: dist.level,
        gain: dist.gain,
        tone: dist.tone,
        mix: dist.mix,
    })
}

fn octave_params(
    current: OctaveState,
    param: &str,
    value: &CapabilityValue,
) -> Result<CommandParams, ServiceError> {
    let mut octave = current;
    match param {
        "switch" => octave.switch = switch_value(param, value)?,
        "dry" => octave.dry = u16_value(param, value)?,
        "wet" => octave.wet = u16_value(param, value)?,
        other => return Err(unknown_tone_field(other)),
    }
    Ok(CommandParams::Octave {
        switch: octave.switch,
        dry: octave.dry,
        wet: octave.wet,
    })
}

fn fx_params(
    current: FxState,
    param: &str,
    value: &CapabilityValue,
) -> Result<CommandParams, ServiceError> {
    let mut fx = current;
    match param {
        "switch" => fx.switch = switch_value(param, value)?,
        "depth" => fx.depth = u16_value(param, value)?,
        "rate" => fx.rate = u16_value(param, value)?,
        "pre_delay" | "level" => {
            if current.kind != 0 {
                return Err(ServiceError::Unavailable("not_applicable".into()));
            }
            if param == "pre_delay" {
                fx.pre_delay = u16_value(param, value)?;
            } else {
                fx.level = u16_value(param, value)?;
            }
        }
        "range" | "mix" => {
            if current.kind != 3 {
                return Err(ServiceError::Unavailable("not_applicable".into()));
            }
            if param == "range" {
                fx.range = u16_value(param, value)?;
            } else {
                fx.mix = u16_value(param, value)?;
            }
        }
        other => return Err(unknown_tone_field(other)),
    }
    fx_command_params(&fx)
}

fn fx_command_params(fx: &FxState) -> Result<CommandParams, ServiceError> {
    let params = match fx.kind {
        0 => CommandParams::Fx {
            switch: fx.switch,
            kind: fx.kind,
            pre_delay: Some(fx.pre_delay),
            level: Some(fx.level),
            depth: fx.depth,
            rate: fx.rate,
            range: None,
            mix: None,
        },
        1 | 2 => CommandParams::Fx {
            switch: fx.switch,
            kind: fx.kind,
            pre_delay: None,
            level: None,
            depth: fx.depth,
            rate: fx.rate,
            range: None,
            mix: None,
        },
        3 => CommandParams::Fx {
            switch: fx.switch,
            kind: fx.kind,
            pre_delay: None,
            level: None,
            depth: fx.depth,
            rate: fx.rate,
            range: Some(fx.range),
            mix: Some(fx.mix),
        },
        _ => return Err(state_missing()),
    };
    Ok(params)
}

fn dry_params(
    current: DryState,
    param: &str,
    value: &CapabilityValue,
) -> Result<CommandParams, ServiceError> {
    let mut dry = current;
    match param {
        "switch" => dry.switch = switch_value(param, value)?,
        "level" => dry.level = u16_value(param, value)?,
        other => return Err(unknown_tone_field(other)),
    }
    Ok(CommandParams::Dry {
        switch: dry.switch,
        level: dry.level,
    })
}

fn delay_params(
    current: DelayState,
    param: &str,
    value: &CapabilityValue,
) -> Result<CommandParams, ServiceError> {
    let mut delay = current;
    match param {
        "switch" => delay.switch = switch_value(param, value)?,
        "kind" => delay.kind = u8_value(param, value)?,
        "time" => delay.time = u16_value(param, value)?,
        "feedback" => delay.feedback = u16_value(param, value)?,
        "level" => delay.level = u16_value(param, value)?,
        other => return Err(unknown_tone_field(other)),
    }
    Ok(CommandParams::Delay {
        switch: delay.switch,
        kind: delay.kind,
        time: delay.time,
        feedback: delay.feedback,
        level: delay.level,
    })
}

fn reverb_params(
    current: ReverbState,
    param: &str,
    value: &CapabilityValue,
) -> Result<CommandParams, ServiceError> {
    let mut reverb = current;
    match param {
        "switch" => reverb.switch = switch_value(param, value)?,
        "kind" => reverb.kind = u8_value(param, value)?,
        "decay" => reverb.decay = u16_value(param, value)?,
        "pre_delay" => reverb.pre_delay = u16_value(param, value)?,
        "lp" => reverb.lp = u16_value(param, value)?,
        "hp" => reverb.hp = u16_value(param, value)?,
        "level" => reverb.level = u16_value(param, value)?,
        other => return Err(unknown_tone_field(other)),
    }
    Ok(CommandParams::Reverb {
        switch: reverb.switch,
        kind: reverb.kind,
        decay: reverb.decay,
        pre_delay: reverb.pre_delay,
        lp: reverb.lp,
        hp: reverb.hp,
        level: reverb.level,
    })
}

fn voice_reverb_params(
    current: VoiceReverbState,
    param: &str,
    value: &CapabilityValue,
) -> Result<CommandParams, ServiceError> {
    let mut reverb = current;
    match param {
        "switch" => reverb.switch = switch_value(param, value)?,
        "kind" => reverb.kind = u8_value(param, value)?,
        "level" => reverb.level = u16_value(param, value)?,
        other => return Err(unknown_tone_field(other)),
    }
    Ok(CommandParams::VoiceReverb {
        switch: reverb.switch,
        kind: reverb.kind,
        level: reverb.level,
    })
}

fn global_params(
    current: GlobalSettings,
    param: &str,
    value: &CapabilityValue,
) -> Result<CommandParams, ServiceError> {
    let mut global = current;
    match param {
        "master_volume" => global.master_volume = u8_value(param, value)?,
        "screen_light" => global.screen_light = u8_value(param, value)?,
        "auto_close_time" => global.auto_close_time = u8_value(param, value)?,
        "language" => global.language = u8_value(param, value)?,
        "tuner_sound" => global.tuner_sound = u8_value(param, value)?,
        other => return Err(unknown_setting_field(other)),
    }
    Ok(CommandParams::GlobalSettings {
        master_volume: global.master_volume,
        screen_light: global.screen_light,
        auto_close_time: global.auto_close_time,
        language: global.language,
        tuner_sound: global.tuner_sound,
    })
}

fn lamp_params(
    current: LampState,
    param: &str,
    value: &CapabilityValue,
) -> Result<CommandParams, ServiceError> {
    let mut lamp = current;
    match param {
        "mode" => lamp.mode = u8_value(param, value)?,
        "red" => lamp.red = u8_value(param, value)?,
        "green" => lamp.green = u8_value(param, value)?,
        "blue" => lamp.blue = u8_value(param, value)?,
        other => return Err(unknown_setting_field(other)),
    }
    Ok(CommandParams::Lamp {
        mode: lamp.mode,
        red: lamp.red,
        green: lamp.green,
        blue: lamp.blue,
    })
}

fn tools_params(
    current: ToolsState,
    param: &str,
    value: &CapabilityValue,
) -> Result<CommandParams, ServiceError> {
    let mut tools = current;
    match param {
        "drum_follow" => tools.drum_follow = switch_value(param, value)?,
        "drum_switch" => tools.drum_switch = switch_value(param, value)?,
        "drum_style" => tools.drum_style = u8_value(param, value)?,
        "bpm" => tools.bpm = u8_value(param, value)?,
        "loop_volume" => tools.loop_volume = u8_value(param, value)?,
        "drum_volume" => tools.drum_volume = u8_value(param, value)?,
        other => return Err(unknown_setting_field(other)),
    }
    Ok(CommandParams::Tools {
        drum_follow: tools.drum_follow,
        drum_switch: tools.drum_switch,
        drum_style: tools.drum_style,
        bpm: tools.bpm,
        loop_volume: tools.loop_volume,
        drum_volume: tools.drum_volume,
        // Setting changes stop the pads; pad presses are a separate action.
        board_key: 0,
    })
}

fn validate_preset_index(bank: u8, preset: u8) -> Result<(), ServiceError> {
    if bank > 3 {
        return Err(ServiceError::InvalidArgument(format!(
            "bank {bank} is outside 0..=3"
        )));
    }
    if preset > 4 {
        return Err(ServiceError::InvalidArgument(format!(
            "preset {preset} is outside 0..=4"
        )));
    }
    Ok(())
}

fn preset_select_available(mode: ToneMode, effect_verified: bool) -> Result<(), ServiceError> {
    if !effect_verified {
        return Err(ServiceError::Unavailable("effect_verified".into()));
    }
    match mode {
        ToneMode::None | ToneMode::Single { .. } | ToneMode::PerBank { .. } => Ok(()),
        ToneMode::Partial { .. } | ToneMode::Unsupported => {
            Err(ServiceError::Unavailable("tone_mode".into()))
        }
    }
}

fn validate_preset_name(name: &str) -> Result<(), ServiceError> {
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > 16 {
        return Err(ServiceError::InvalidArgument(
            "preset name must be 1..=16 bytes".into(),
        ));
    }
    if !bytes.iter().all(|byte| (0x20..=0x7E).contains(byte)) {
        return Err(ServiceError::InvalidArgument(
            "preset name must be printable ASCII".into(),
        ));
    }
    if name.starts_with(' ') || name.ends_with(' ') {
        return Err(ServiceError::InvalidArgument(
            "preset name must not have leading or trailing whitespace".into(),
        ));
    }
    Ok(())
}

fn validate_value(kind: &CapabilityKind, value: &CapabilityValue) -> Result<(), ServiceError> {
    if let CapabilityValue::Text(text) = value
        && text.is_empty()
    {
        return Err(ServiceError::InvalidArgument("text value is empty".into()));
    }
    match kind {
        CapabilityKind::Slider { min, max, step, .. } => {
            let CapabilityValue::Integer(integer) = value else {
                return Err(ServiceError::InvalidArgument(
                    "slider needs an integer".into(),
                ));
            };
            let integer = i32::try_from(*integer)
                .map_err(|_| ServiceError::InvalidArgument("slider value out of range".into()))?;
            if integer < *min || integer > *max {
                return Err(ServiceError::InvalidArgument(format!(
                    "slider value {integer} is outside {min}..={max}"
                )));
            }
            let step = i64::from(*step);
            if step != 0 && (i64::from(integer) - i64::from(*min)) % step != 0 {
                return Err(ServiceError::InvalidArgument(format!(
                    "slider value {integer} is not a multiple of {step}"
                )));
            }
            Ok(())
        }
        CapabilityKind::Toggle => match value {
            CapabilityValue::Boolean(_) => Ok(()),
            _ => Err(ServiceError::InvalidArgument(
                "toggle needs a boolean".into(),
            )),
        },
        CapabilityKind::Enum { options } => match value {
            CapabilityValue::Text(text) if options.iter().any(|option| option.value == *text) => {
                Ok(())
            }
            _ => Err(ServiceError::InvalidArgument(
                "enum value is not an option".into(),
            )),
        },
        CapabilityKind::Readout { .. }
        | CapabilityKind::Group
        | CapabilityKind::PresetGrid(_)
        | CapabilityKind::LevelMeter
        | CapabilityKind::EqCurve(_)
        | CapabilityKind::Transport(_)
        | CapabilityKind::DrumGrid(_)
        | CapabilityKind::ColorPicker => Err(ServiceError::Unavailable(
            "capability is not settable".into(),
        )),
    }
}

fn validate_snapshot_against_profile(
    tone: &ToneState,
    profile: &DeviceProfile,
) -> Result<(), ServiceError> {
    if let Some(kind) = tone.fx.map(|fx| fx.kind)
        && kind > 3
    {
        return Err(library_invalid_value(format!(
            "tone.fx.kind must be 0..=3, got {kind}"
        )));
    }
    for capability in &profile.capabilities {
        if capability.read_only {
            continue;
        }
        let Some(block) = ToneBlock::from_capability_id(&capability.id.0) else {
            continue;
        };
        let CapabilityBinding::Scalar { param, .. } = &capability.binding else {
            continue;
        };
        if block == ToneBlock::Fx && !fx_param_applicable(tone.fx.map(|value| value.kind), &param.0)
        {
            continue;
        }
        let value = if param.0 == "switch" {
            let switch = tone_block_switch(tone, block).ok_or_else(incomplete_tone)?;
            if switch > 1 {
                return Err(library_invalid_value(format!(
                    "{} must be 0 or 1",
                    capability.id.0
                )));
            }
            CapabilityValue::Boolean(switch == 1)
        } else {
            tone_block_field(tone, block, &param.0).map_err(|_| {
                library_invalid_value(format!("{} is missing from the snapshot", capability.id.0))
            })?
        };
        validate_value(&capability.kind, &value)
            .map_err(|error| library_invalid_value(format!("{}: {error}", capability.id.0)))?;
    }
    Ok(())
}

fn fx_param_applicable(kind: Option<u8>, param: &str) -> bool {
    match param {
        "pre_delay" | "level" => kind == Some(0),
        "range" | "mix" => kind == Some(3),
        _ => true,
    }
}

fn build_mixer_command(
    state: &SoundConsoleState,
    param: &str,
    value: &CapabilityValue,
    switch_policy: SwitchPolicy,
) -> Result<CommandParams, ServiceError> {
    let mut channels = state
        .channels
        .ok_or_else(|| ServiceError::Unavailable("state_missing".into()))?;
    let mut switch = state.switch;
    match param {
        "channels.line_out" => channels.line_out = channel_value(param, value)?,
        "channels.line_in" => channels.line_in = channel_value(param, value)?,
        "channels.otg" => channels.otg = channel_value(param, value)?,
        "channels.mic" => channels.mic = channel_value(param, value)?,
        "channels.hp" => channels.hp = channel_value(param, value)?,
        "channels.bt" => channels.bt = channel_value(param, value)?,
        "channels.gt" => channels.gt = channel_value(param, value)?,
        other => {
            return Err(ServiceError::Unavailable(format!(
                "unknown mixer param: {other}"
            )));
        }
    }
    if param.starts_with("channels.") && switch_policy == SwitchPolicy::ForceOn {
        switch = 1;
    }
    Ok(CommandParams::SoundConsole {
        switch,
        kind: state.kind,
        gt_in: state.gt_in,
        channels: Some(channels),
    })
}

fn channel_value(param: &str, value: &CapabilityValue) -> Result<u16, ServiceError> {
    let CapabilityValue::Integer(integer) = value else {
        return Err(ServiceError::InvalidArgument(format!(
            "{param} needs an integer"
        )));
    };
    u16::try_from(*integer)
        .map_err(|_| ServiceError::InvalidArgument(format!("{param} is out of range")))
}

fn mixer_field(state: &SoundConsoleState, param: &str) -> Result<CapabilityValue, ServiceError> {
    let channels = state
        .channels
        .ok_or_else(|| ServiceError::Unavailable("state_missing".into()))?;
    let value = match param {
        "channels.line_out" => channels.line_out,
        "channels.line_in" => channels.line_in,
        "channels.otg" => channels.otg,
        "channels.mic" => channels.mic,
        "channels.hp" => channels.hp,
        "channels.bt" => channels.bt,
        "channels.gt" => channels.gt,
        other => {
            return Err(ServiceError::Unavailable(format!(
                "unknown mixer param: {other}"
            )));
        }
    };
    Ok(CapabilityValue::Integer(i64::from(value)))
}

#[cfg(any(test, debug_assertions))]
#[derive(Debug, Clone)]
pub struct TestSnapshot {
    pub state: DeviceState,
    pub preset_cache: Vec<ToneNameState>,
    pub connected: bool,
    pub needs_resync: bool,
}

#[cfg(any(test, debug_assertions))]
impl Service {
    pub async fn test_snapshot(&self) -> TestSnapshot {
        let slot = self.session.lock().await;
        TestSnapshot {
            state: slot.state.clone(),
            preset_cache: slot.preset_cache.to_vec(),
            connected: slot.session.is_some(),
            needs_resync: slot.needs_resync,
        }
    }

    pub async fn clear_version_for_test(&self) {
        self.session.lock().await.state.version = None;
    }

    pub async fn test_kill_link(&self) {
        let slot = self.session.lock().await;
        if let Some(session) = slot.session.as_ref() {
            let _ = session.link.shutdown().await;
        }
    }

    pub async fn test_emit_link_events(&self, count: usize) {
        let slot = self.session.lock().await;
        if let Some(session) = slot.session.as_ref() {
            for _ in 0..count {
                session.link.test_emit(LinkEvent::NeedsResync);
            }
        }
    }

    pub async fn test_fail_next_link_error(&self, error: LinkError) {
        let slot = self.session.lock().await;
        if let Some(session) = slot.session.as_ref() {
            session.link.test_fail_next(error);
        }
    }

    pub async fn test_fail_link_error_on_call(&self, n: usize, error: LinkError) {
        let slot = self.session.lock().await;
        if let Some(session) = slot.session.as_ref() {
            session.link.test_fail_on_call(n, error);
        }
    }

    pub async fn test_fail_link_error_on_opcode(&self, opcode: u16, error: LinkError) {
        let slot = self.session.lock().await;
        if let Some(session) = slot.session.as_ref() {
            session.link.test_fail_on_opcode(opcode, error);
        }
    }

    pub async fn test_insert_library_preset(
        &self,
        name: &str,
        tone: enya_core::ToneState,
    ) -> Result<String, ServiceError> {
        let library = self.library()?;
        let preset = library
            .insert(NewLibraryPreset {
                name: name.into(),
                tone,
                source: None,
                captured_at: Some(crate::library::now_timestamp()),
            })
            .await
            .map_err(library_service_error)?;
        Ok(preset.id)
    }

    pub async fn test_insert_incomplete_library_preset(
        &self,
        name: &str,
        tone: enya_core::ToneState,
    ) -> Result<String, ServiceError> {
        let library = self.library()?;
        let preset = library
            .insert_unchecked(NewLibraryPreset {
                name: name.into(),
                tone,
                source: None,
                captured_at: Some(crate::library::now_timestamp()),
            })
            .await
            .map_err(library_service_error)?;
        Ok(preset.id)
    }

    pub async fn test_insert_library_preset_with_source(
        &self,
        name: &str,
        tone: enya_core::ToneState,
        source: Option<LibrarySource>,
    ) -> Result<String, ServiceError> {
        let library = self.library()?;
        let preset = library
            .insert(NewLibraryPreset {
                name: name.into(),
                tone,
                source,
                captured_at: None,
            })
            .await
            .map_err(library_service_error)?;
        Ok(preset.id)
    }
}

fn is_base_command(id: CommandId) -> bool {
    matches!(
        id,
        CommandId::GetVersion
            | CommandId::GetActiveState
            | CommandId::GetDeviceId
            | CommandId::GetGlobalSettings
    )
}

fn state_issue(id: CommandId, reason: StateIssueReason) -> StateIssue {
    StateIssue {
        paths: state_paths_for(id)
            .iter()
            .map(|path| StatePath((*path).to_string()))
            .collect(),
        reason,
    }
}

fn issue_reason(error: &ServiceError) -> Option<StateIssueReason> {
    match error {
        ServiceError::Plan(PlanError::Link(LinkError::ResponseTimeout)) => {
            Some(StateIssueReason::Timeout)
        }
        ServiceError::Plan(PlanError::Decode(_)) => Some(StateIssueReason::Decode),
        ServiceError::Plan(PlanError::UnsupportedCommand(_)) => Some(StateIssueReason::Unsupported),
        _ => None,
    }
}

fn is_session_dead(error: &ServiceError) -> bool {
    matches!(
        error,
        ServiceError::Ble(BleError::DeviceNotFound(_))
            | ServiceError::Link(LinkError::Shutdown)
            | ServiceError::Link(LinkError::Transport(BleError::DeviceNotFound(_)))
            | ServiceError::Plan(PlanError::Link(LinkError::Shutdown))
            | ServiceError::Plan(PlanError::Link(LinkError::Transport(
                BleError::DeviceNotFound(_),
            )))
    )
}

fn is_supported_profile(profile: &DeviceProfile) -> bool {
    matches!(
        profile.enum_id,
        EnyaGuitarDeviceEnum::NexgSe | EnyaGuitarDeviceEnum::Nexg2 | EnyaGuitarDeviceEnum::Nexg2n
    )
}

fn selector_matches(selector: &DeviceSelector, session: &DeviceSession) -> bool {
    match selector {
        DeviceSelector::Auto => true,
        DeviceSelector::Id { id } => *id == session.summary.id,
        DeviceSelector::BleName { name } => session.summary.name.as_deref() == Some(name.as_str()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use enya_ble_api::chunk::ChunkError;
    use enya_client::ApiErrorCode;
    use enya_core::{CapabilityKind, MixerChannels, SoundConsoleState};
    use enya_mock::CannedTransport;
    use enya_protocol::command_map::{SwitchPolicy, ToneMode};
    use enya_protocol::frame::{EncodeError, Frame};
    use enya_protocol::plan::ResponseMatcher;
    use std::sync::Arc;

    #[test]
    fn partial_or_unsupported_tone_mode_disables_select() {
        assert!(
            preset_select_available(
                ToneMode::Partial {
                    modes: [5, -1, 2, -1]
                },
                true
            )
            .is_err()
        );
        assert!(preset_select_available(ToneMode::Unsupported, true).is_err());
        assert!(preset_select_available(ToneMode::None, true).is_ok());
        assert!(preset_select_available(ToneMode::Single { mode: 5 }, true).is_ok());
        assert!(
            preset_select_available(
                ToneMode::PerBank {
                    modes: [5, 0, 2, 5]
                },
                true
            )
            .is_ok()
        );
    }

    #[test]
    fn preset_name_boundary_and_whitespace() {
        assert!(validate_preset_name("0123456789abcde").is_ok());
        assert!(validate_preset_name("0123456789abcdef").is_ok());
        assert!(validate_preset_name("0123456789abcdefg").is_err());
        assert!(validate_preset_name("Clean Tone").is_ok());
        assert!(validate_preset_name(" Clean").is_err());
        assert!(validate_preset_name("Clean ").is_err());
        assert!(validate_preset_name("Пресет").is_err());
    }

    #[test]
    fn slider_step_is_validated() {
        let kind = CapabilityKind::Slider {
            min: 0,
            max: 100,
            step: 5,
            unit: None,
        };
        assert!(validate_value(&kind, &CapabilityValue::Integer(50)).is_ok());
        assert!(validate_value(&kind, &CapabilityValue::Integer(51)).is_err());
    }

    #[test]
    fn mixer_write_preserves_or_forces_switch() {
        let state = SoundConsoleState {
            switch: 0,
            kind: 2,
            gt_in: 3,
            channels: Some(MixerChannels {
                line_out: 50,
                line_in: 60,
                otg: 70,
                mic: 80,
                hp: 90,
                bt: 40,
                gt: 30,
            }),
        };
        let preserved = build_mixer_command(
            &state,
            "channels.line_out",
            &CapabilityValue::Integer(51),
            SwitchPolicy::Preserve,
        )
        .unwrap();
        assert!(matches!(
            preserved,
            CommandParams::SoundConsole { switch: 0, .. }
        ));
        let forced = build_mixer_command(
            &state,
            "channels.line_out",
            &CapabilityValue::Integer(51),
            SwitchPolicy::ForceOn,
        )
        .unwrap();
        assert!(matches!(
            forced,
            CommandParams::SoundConsole { switch: 1, .. }
        ));
        assert!(
            build_mixer_command(
                &state,
                "switch",
                &CapabilityValue::Boolean(false),
                SwitchPolicy::ForceOn,
            )
            .is_err(),
            "the switch is not part of the 18-byte mixer payload"
        );
    }

    #[tokio::test]
    async fn write_transport_failure_invalidates_the_mixer() {
        let transport = Arc::new(CannedTransport::nexg2());
        let service = Service::new(transport.clone(), ServiceConfig::mock()).unwrap();
        service.scan(Duration::from_millis(100)).await.unwrap();
        service.connect(DeviceSelector::Auto).await.unwrap();
        service.state().await.unwrap();
        transport.fail_next_write();
        let error = service
            .set_capability(
                &CapabilityId("mixer.line_out".into()),
                CapabilityValue::Integer(51),
                false,
            )
            .await
            .unwrap_err();
        assert_eq!(error.code(), ApiErrorCode::Transport);
        let snapshot = service.test_snapshot().await;
        assert!(snapshot.state.mixer.is_none());
    }

    #[test]
    fn identity_error_maps_only_non_dead_errors() {
        assert!(matches!(
            identity_error(ServiceError::Link(LinkError::ResponseTimeout)),
            ServiceError::Unavailable(reason) if reason == "device_identity"
        ));
        for error in [
            ServiceError::Link(LinkError::Shutdown),
            ServiceError::Link(LinkError::Transport(BleError::DeviceNotFound(DeviceId(
                "mock".into(),
            )))),
            ServiceError::Plan(PlanError::Link(LinkError::Shutdown)),
        ] {
            assert!(matches!(
                identity_error(error),
                ServiceError::Link(_) | ServiceError::Plan(_)
            ));
        }
    }

    #[test]
    fn fresh_state_retry_matches_only_the_six_retryable_errors() {
        for error in [
            LinkError::NeedsReconnect,
            LinkError::Disconnected,
            LinkError::Gap,
            LinkError::PartialWrite,
            LinkError::Busy,
            LinkError::Quarantined {
                until: Instant::now(),
            },
        ] {
            assert!(
                fresh_state_retry(&ServiceError::Link(error)).is_some(),
                "retryable error was rejected"
            );
        }
        assert!(
            fresh_state_retry(&ServiceError::Plan(PlanError::Link(
                LinkError::NeedsReconnect
            )))
            .is_some(),
            "the Plan wrapper was rejected"
        );
        for error in [
            LinkError::ResponseTimeout,
            LinkError::Transport(BleError::Transport("x".into())),
            LinkError::Transport(BleError::DeviceNotFound(DeviceId("x".into()))),
            LinkError::Encode(EncodeError::TooLarge(1)),
            LinkError::Chunk(ChunkError::ZeroChunkSize),
            LinkError::Shutdown,
        ] {
            assert!(
                fresh_state_retry(&ServiceError::Link(error)).is_none(),
                "non-retryable error was accepted"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn execute_write_retries_busy_for_a_fresh_state_plan() {
        let transport = Arc::new(CannedTransport::nexg_se_identity());
        let service = Service::new(
            transport.clone(),
            ServiceConfig {
                db_path: Some(":memory:".into()),
                ..ServiceConfig::embedded()
            },
        )
        .unwrap();
        service.connect(DeviceSelector::Auto).await.unwrap();
        let (link, executor) = {
            let slot = service.session.lock().await;
            let session = slot.session.as_ref().unwrap();
            (session.link.clone(), session.executor.clone())
        };
        let pending = tokio::spawn({
            let link = link.clone();
            async move {
                link.write(
                    Frame {
                        opcode: 0x1004,
                        payload: vec![],
                    },
                    ResponseMatcher::Opcode(0x2004),
                    Duration::from_secs(60),
                )
                .await
            }
        });
        let before = transport.writes().len();
        for _ in 0..200 {
            if transport.writes()[before..]
                .iter()
                .any(|write| write.bytes.get(4..6) == Some(&[0x10, 0x04]))
            {
                break;
            }
            tokio::task::yield_now().await;
        }
        let plan = CommandPlan {
            steps: vec![PlanStep {
                command: Command {
                    id: CommandId::SetLamp,
                    params: CommandParams::Lamp {
                        mode: 0,
                        red: 254,
                        green: 0,
                        blue: 0,
                    },
                },
                timeout: None,
                requires_fresh_state: true,
            }],
            allow_destructive: false,
        };
        let result = Service::execute_write(&executor, &plan).await;
        assert!(
            result.is_ok(),
            "fresh-state plan did not retry Busy: {result:?}"
        );
        pending.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn execute_read_reports_link_busy_after_the_budget() {
        let transport = Arc::new(CannedTransport::nexg_se_identity());
        let service = Service::new(
            transport.clone(),
            ServiceConfig {
                db_path: Some(":memory:".into()),
                ..ServiceConfig::embedded()
            },
        )
        .unwrap();
        service.connect(DeviceSelector::Auto).await.unwrap();
        let (link, executor) = {
            let slot = service.session.lock().await;
            let session = slot.session.as_ref().unwrap();
            (session.link.clone(), session.executor.clone())
        };
        transport.drop_response_once(0x1004);
        let pending = tokio::spawn({
            let link = link.clone();
            async move {
                link.write(
                    Frame {
                        opcode: 0x1004,
                        payload: vec![],
                    },
                    ResponseMatcher::Opcode(0x2004),
                    Duration::from_secs(60),
                )
                .await
            }
        });
        let before = transport.writes().len();
        for _ in 0..200 {
            if transport.writes()[before..]
                .iter()
                .any(|write| write.bytes.get(4..6) == Some(&[0x10, 0x04]))
            {
                break;
            }
            tokio::task::yield_now().await;
        }
        let plan = Service::read_plan(Command {
            id: CommandId::GetActiveState,
            params: CommandParams::None,
        });
        let started = tokio::time::Instant::now();
        let error = Service::execute_read(&executor, &plan).await.unwrap_err();
        assert!(matches!(error, ServiceError::Unavailable(reason) if reason == "link_busy"));
        assert!(started.elapsed() >= Duration::from_secs(5));
        pending.abort();
    }

    fn full_tone() -> ToneState {
        ToneState {
            guitar_eq: Some(EqState {
                switch: 1,
                kind: 7,
                bands: [9; 10],
                level: 60,
            }),
            voice_eq: Some(EqState {
                switch: 1,
                kind: 7,
                bands: [7; 10],
                level: 60,
            }),
            bt_eq: Some(EqState {
                switch: 1,
                kind: 7,
                bands: [12; 10],
                level: 60,
            }),
            voice_reverb: Some(VoiceReverbState {
                switch: 1,
                kind: 7,
                level: 50,
            }),
            comp: Some(CompState {
                switch: 1,
                attack: 10,
                release: 10,
                level: 50,
                ratio: 5,
                threshold: 50,
            }),
            dist: Some(DistState {
                switch: 1,
                level: 75,
                gain: 55,
                tone: 60,
                mix: 100,
            }),
            octave: Some(OctaveState {
                switch: 1,
                dry: 100,
                wet: 50,
            }),
            fx: Some(FxState {
                switch: 1,
                kind: 1,
                pre_delay: 50,
                level: 60,
                rate: 75,
                depth: 13,
                range: 0,
                mix: 0,
            }),
            dry: Some(DryState {
                switch: 1,
                level: 100,
            }),
            delay: Some(DelayState {
                switch: 1,
                kind: 1,
                time: 450,
                feedback: 13,
                level: 13,
            }),
            reverb: Some(ReverbState {
                switch: 1,
                kind: 1,
                decay: 25,
                pre_delay: 20,
                lp: 75,
                hp: 45,
                level: 15,
            }),
        }
    }

    #[test]
    fn read_only_types_come_from_the_target_slot() {
        let snapshot = full_tone();
        let target = full_tone();
        let expected = expected_block(ToneBlock::GuitarEq, &snapshot, Some(3)).unwrap();
        assert_eq!(expected.guitar_eq.unwrap().kind, 3);
        assert_eq!(target.guitar_eq.unwrap().kind, 7);
    }

    #[test]
    fn writable_kinds_come_from_the_snapshot() {
        let snapshot = full_tone();
        for block in [ToneBlock::Fx, ToneBlock::Delay, ToneBlock::Reverb] {
            let expected = expected_block(block, &snapshot, Some(0)).unwrap();
            let kind = tone_block_kind(&expected, block).unwrap();
            assert_eq!(kind, 1, "{block:?}");
        }
    }

    #[test]
    fn fx_payload_keeps_only_the_fields_applicable_to_each_kind() {
        for kind in 0..=3u8 {
            let mut snapshot = full_tone();
            snapshot.fx = Some(FxState {
                switch: 1,
                kind,
                pre_delay: 11,
                level: 12,
                rate: 13,
                depth: 14,
                range: 15,
                mix: 16,
            });
            let expected = expected_block(ToneBlock::Fx, &snapshot, None).unwrap();
            match tone_block_payload(ToneBlock::Fx, &expected).unwrap() {
                CommandParams::Fx {
                    kind: written,
                    pre_delay,
                    level,
                    range,
                    mix,
                    ..
                } => {
                    assert_eq!(written, kind);
                    assert_eq!(pre_delay.is_some(), kind == 0);
                    assert_eq!(level.is_some(), kind == 0);
                    assert_eq!(range.is_some(), kind == 3);
                    assert_eq!(mix.is_some(), kind == 3);
                }
                other => panic!("unexpected payload: {other:?}"),
            }
        }
    }

    #[test]
    fn switch_off_compares_only_the_switch() {
        let mut expected = full_tone();
        expected.comp = Some(CompState {
            switch: 0,
            attack: 1,
            release: 2,
            level: 3,
            ratio: 4,
            threshold: 5,
        });
        let mut actual = expected;
        actual.comp = Some(CompState {
            switch: 0,
            attack: 99,
            release: 99,
            level: 99,
            ratio: 99,
            threshold: 99,
        });
        assert!(block_matches(ToneBlock::Comp, &expected, &actual).is_ok());
    }

    #[test]
    fn an_enabled_snapshot_does_not_match_a_disabled_block() {
        let expected = full_tone();
        let mut actual = full_tone();
        actual.comp.as_mut().unwrap().switch = 0;
        let error = block_matches(ToneBlock::Comp, &expected, &actual).unwrap_err();
        assert!(matches!(
            error,
            ServiceError::EffectNotApplied {
                details: ApiErrorDetails::ToneBlock { block, reason }
            } if block == "comp" && reason == "mismatch"
        ));
    }

    #[test]
    fn an_enabled_block_compares_all_applicable_fields() {
        let expected = full_tone();
        let mut actual = expected;
        actual.dist.as_mut().unwrap().gain = 54;
        let error = block_matches(ToneBlock::Dist, &expected, &actual).unwrap_err();
        assert!(matches!(
            error,
            ServiceError::EffectNotApplied {
                details: ApiErrorDetails::ToneBlock { block, reason }
            } if block == "dist" && reason == "mismatch"
        ));
    }

    #[test]
    fn exact_matches_disabled_fields_but_guaranteed_does_not() {
        let mut expected = full_tone();
        expected.comp = Some(CompState {
            switch: 0,
            attack: 10,
            release: 10,
            level: 50,
            ratio: 5,
            threshold: 50,
        });
        let mut actual = expected;
        actual.comp = Some(CompState {
            switch: 0,
            attack: 1,
            release: 10,
            level: 50,
            ratio: 5,
            threshold: 50,
        });
        assert!(block_matches(ToneBlock::Comp, &expected, &actual).is_ok());
        let error = block_matches_exact(ToneBlock::Comp, &expected, &actual).unwrap_err();
        assert!(matches!(
            error,
            ServiceError::EffectNotApplied {
                details: ApiErrorDetails::ToneBlock { block, reason }
            } if block == "comp" && reason == "mismatch"
        ));
    }

    #[test]
    fn exact_ignores_non_applicable_fx_fields() {
        let mut expected = full_tone();
        expected.fx = Some(FxState {
            switch: 1,
            kind: 2,
            pre_delay: 0,
            level: 0,
            rate: 75,
            depth: 13,
            range: 0,
            mix: 0,
        });
        let mut actual = expected;
        actual.fx = Some(FxState {
            switch: 1,
            kind: 2,
            pre_delay: 99,
            level: 99,
            rate: 75,
            depth: 13,
            range: 99,
            mix: 99,
        });
        assert!(block_matches_exact(ToneBlock::Fx, &expected, &actual).is_ok());
    }

    #[test]
    fn exact_rejects_applicable_fx_field_mismatch() {
        let mut expected = full_tone();
        expected.fx = Some(FxState {
            switch: 1,
            kind: 2,
            pre_delay: 0,
            level: 0,
            rate: 75,
            depth: 13,
            range: 0,
            mix: 0,
        });
        let mut actual = expected;
        actual.fx = Some(FxState {
            switch: 1,
            kind: 2,
            pre_delay: 0,
            level: 0,
            rate: 60,
            depth: 13,
            range: 0,
            mix: 0,
        });
        let error = block_matches_exact(ToneBlock::Fx, &expected, &actual).unwrap_err();
        assert!(matches!(
            error,
            ServiceError::EffectNotApplied {
                details: ApiErrorDetails::ToneBlock { block, reason }
            } if block == "fx" && reason == "mismatch"
        ));
    }

    #[test]
    fn capability_ids_map_to_blocks() {
        assert_eq!(
            ToneBlock::from_capability_id("tone.eq.guitar.band0"),
            Some(ToneBlock::GuitarEq)
        );
        assert_eq!(
            ToneBlock::from_capability_id("tone.eq.voice_reverb.level"),
            Some(ToneBlock::VoiceReverb)
        );
        assert_eq!(
            ToneBlock::from_capability_id("tone.effects.delay.type"),
            Some(ToneBlock::Delay)
        );
        assert_eq!(ToneBlock::from_capability_id("global.master_volume"), None);
    }

    #[test]
    fn tone_block_write_commands_are_distinct() {
        let mut seen: Vec<CommandId> = Vec::new();
        for block in ToneBlock::ALL {
            let command = block.write_command();
            assert!(!seen.contains(&command), "{block:?}");
            seen.push(command);
        }
        assert_eq!(seen.len(), ToneBlock::ALL.len());
    }

    #[test]
    fn validation_rejects_out_of_range_values_before_any_write() {
        let store = ProfileStore::from_toml(ServiceConfig::embedded().profiles_toml).unwrap();
        let profile = store.get(&enya_core::ProfileId("nexg2/0".into())).unwrap();
        let mut tone = full_tone();
        tone.dist.as_mut().unwrap().gain = 999;
        let error = validate_snapshot_against_profile(&tone, profile).unwrap_err();
        assert!(matches!(
            error,
            ServiceError::Library { reason, .. } if reason == "library.invalid_value"
        ));
    }

    #[test]
    fn validation_rejects_a_switch_outside_zero_one() {
        let store = ProfileStore::from_toml(ServiceConfig::embedded().profiles_toml).unwrap();
        let profile = store.get(&enya_core::ProfileId("nexg2/0".into())).unwrap();
        let mut tone = full_tone();
        tone.comp.as_mut().unwrap().switch = 2;
        let error = validate_snapshot_against_profile(&tone, profile).unwrap_err();
        assert!(matches!(
            error,
            ServiceError::Library { reason, .. } if reason == "library.invalid_value"
        ));
    }

    #[test]
    fn validation_ignores_inapplicable_fx_fields() {
        let store = ProfileStore::from_toml(ServiceConfig::embedded().profiles_toml).unwrap();
        let profile = store.get(&enya_core::ProfileId("nexg2/0".into())).unwrap();
        let mut tone = full_tone();
        tone.fx.as_mut().unwrap().kind = 1;
        tone.fx.as_mut().unwrap().pre_delay = 999;
        tone.fx.as_mut().unwrap().range = 999;
        assert!(validate_snapshot_against_profile(&tone, profile).is_ok());
    }

    #[test]
    fn ensure_complete_tone_rejects_a_missing_block() {
        let mut tone = full_tone();
        tone.comp = None;
        assert!(matches!(
            ensure_complete_tone(&tone),
            Err(ServiceError::Library { reason, .. }) if reason == "library.incomplete_tone"
        ));
    }

    #[test]
    fn neutral_tone_is_valid_for_nexg2() {
        let profiles = ProfileStore::from_toml(ServiceConfig::embedded().profiles_toml).unwrap();
        let profile = profiles.get(&ProfileId("nexg2/0".into())).unwrap();
        validate_snapshot_against_profile(&neutral_tone(), profile)
            .expect("neutral tone must be valid for nexg2/0");
    }

    #[test]
    fn profile_validation_still_rejects_dry_level_175() {
        let catalog = FactoryCatalog::embedded().expect("catalog");
        let photo = catalog.preset(3, 2).expect("photo");
        let profiles = ProfileStore::from_toml(ServiceConfig::embedded().profiles_toml).unwrap();
        let profile = profiles.get(&ProfileId("nexg_se/0".into())).unwrap();
        let error = validate_snapshot_against_profile(&photo.tone, profile).unwrap_err();
        assert!(
            matches!(error, ServiceError::Library { ref reason, .. } if reason == "library.invalid_value"),
            "unexpected error: {error:?}"
        );
    }

    const TEST_COMMANDS: &str = include_str!("../../../docs/protocols/nexg2/commands.toml");

    #[test]
    fn catalog_encodes_for_every_tone_write() {
        use enya_protocol::command_map::CommandMap;

        let command_map = Nexg2CommandMap::from_toml(TEST_COMMANDS).unwrap();
        let catalog = FactoryCatalog::embedded().expect("catalog");
        for preset in catalog.presets() {
            for block in ToneBlock::ALL {
                let params = tone_block_payload(block, &preset.tone).unwrap_or_else(|error| {
                    panic!(
                        "({}, {}) {}: {error}",
                        preset.bank,
                        preset.preset,
                        block.name()
                    )
                });
                command_map
                    .encode(&Command {
                        id: block.write_command(),
                        params,
                    })
                    .unwrap_or_else(|error| {
                        panic!(
                            "({}, {}) {}: {error}",
                            preset.bank,
                            preset.preset,
                            block.name()
                        )
                    });
            }
        }
    }
}
