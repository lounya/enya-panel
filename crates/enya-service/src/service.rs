use crate::capability::build_capability_views;
use crate::config::ServiceConfig;
use crate::error::ServiceError;
use crate::get::command_for;
use enya_ble_api::{BleEvent, BleTransport, CharacteristicId, DeviceId, ScanEvent, ScanFilter};
use enya_client::{
    ApiValue, CapabilitiesInfo, DeviceInfo, DeviceSelector, DeviceSummary, StateIssue,
    StateIssueReason, StateSnapshot,
};
use enya_core::{
    Command, CommandId, CommandParams, DeviceProfile, DeviceState, EnyaGuitarDeviceEnum, Event,
    ProfileStore, StatePath, ToneNameState, state_paths_for,
};
use enya_protocol::codec::nexg2::Nexg2Codec;
use enya_protocol::command_map::nexg2::Nexg2CommandMap;
use enya_protocol::executor::{Executor, ExecutorConfig, PlanExecutor};
use enya_protocol::link::{LinkConfig, LinkError, LinkHandle, LinkTask};
use enya_protocol::plan::{CommandPlan, PlanError, PlanOutcome, PlanStep};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Mutex as AsyncMutex;
use tokio::sync::broadcast;

const MAX_SCAN_TIMEOUT: Duration = Duration::from_secs(30);
const BUSY_RETRIES: u8 = 2;
const BUSY_RETRY_DELAY: Duration = Duration::from_millis(10);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceStatus {
    pub connected: bool,
    pub device: Option<DeviceSummary>,
}

pub struct Service {
    transport: Arc<dyn BleTransport>,
    config: ServiceConfig,
    command_map: Arc<Nexg2CommandMap>,
    profiles: ProfileStore,
    session: AsyncMutex<SessionSlot>,
    scan_guard: AsyncMutex<()>,
    last_scan: Mutex<Vec<DeviceSummary>>,
    status: Mutex<ServiceStatus>,
}

#[derive(Default)]
struct SessionSlot {
    session: Option<DeviceSession>,
    state: DeviceState,
    preset_cache: PresetCache,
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

impl Service {
    pub fn new(
        transport: Arc<dyn BleTransport>,
        config: ServiceConfig,
    ) -> Result<Self, ServiceError> {
        let command_map = Nexg2CommandMap::from_toml(config.command_map_toml)?;
        let profiles = ProfileStore::from_toml(config.profiles_toml)?;
        Ok(Self {
            transport,
            config,
            command_map: Arc::new(command_map),
            profiles,
            session: AsyncMutex::new(SessionSlot::default()),
            scan_guard: AsyncMutex::new(()),
            last_scan: Mutex::new(Vec::new()),
            status: Mutex::new(ServiceStatus {
                connected: false,
                device: None,
            }),
        })
    }

    pub fn status(&self) -> ServiceStatus {
        self.status.lock().unwrap().clone()
    }

    pub async fn scan(&self, timeout: Duration) -> Result<Vec<DeviceSummary>, ServiceError> {
        if timeout.is_zero() || timeout > MAX_SCAN_TIMEOUT {
            return Err(ServiceError::InvalidArgument(format!(
                "scan timeout out of range: {timeout:?}"
            )));
        }
        let _guard = self.scan_guard.lock().await;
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
        if let Some(session) = slot.session.as_ref() {
            if selector_matches(&selector, session) {
                return Ok(session.summary.clone());
            }
            return Err(ServiceError::InvalidArgument(
                "already connected to a different device".into(),
            ));
        }
        let summary = self.resolve_selector(&selector).await?;
        let profile = self.profile_for(&summary)?.clone();
        let device_id = DeviceId(summary.id.clone());
        let characteristics: Result<(CharacteristicId, CharacteristicId), ServiceError> = async {
            self.transport.connect(&device_id).await?;
            let discovered = self.transport.discover(&device_id).await?;
            let write = discovered
                .iter()
                .find(|info| info.id == CharacteristicId(profile.write_uuid))
                .map(|info| info.id)
                .ok_or_else(|| {
                    ServiceError::Internal(format!(
                        "write characteristic missing for {}",
                        summary.id
                    ))
                })?;
            let notify = discovered
                .iter()
                .find(|info| info.id == CharacteristicId(profile.notify_uuid))
                .map(|info| info.id)
                .ok_or_else(|| {
                    ServiceError::Internal(format!(
                        "notify characteristic missing for {}",
                        summary.id
                    ))
                })?;
            self.transport.subscribe(&device_id, notify).await?;
            Ok((write, notify))
        }
        .await;
        let (write_characteristic, notify_characteristic) = match characteristics {
            Ok(characteristics) => characteristics,
            Err(error) => {
                let _ = self.transport.disconnect(&device_id).await;
                slot.state = DeviceState::default();
                slot.preset_cache = PresetCache::default();
                return Err(error);
            }
        };
        let (link, _link_events) = LinkTask::spawn(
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
        if let Err(error) = Self::resync(&executor, &mut slot.state).await {
            let _ = link.shutdown().await;
            let _ = self.transport.disconnect(&device_id).await;
            slot.state = DeviceState::default();
            slot.preset_cache = PresetCache::default();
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

    pub async fn disconnect(&self) -> Result<(), ServiceError> {
        let mut slot = self.session.lock().await;
        let session = slot.session.take();
        slot.state = DeviceState::default();
        slot.preset_cache = PresetCache::default();
        let mut first_error: Option<ServiceError> = None;
        if let Some(session) = session {
            if let Err(error) = session.link.shutdown().await {
                first_error = Some(ServiceError::Link(error));
            }
            if let Err(error) = self.transport.disconnect(&session.device_id).await
                && first_error.is_none()
            {
                first_error = Some(ServiceError::Ble(error));
            }
        }
        *self.status.lock().unwrap() = ServiceStatus {
            connected: false,
            device: None,
        };
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    pub async fn info(&self) -> Result<DeviceInfo, ServiceError> {
        let slot = self.session.lock().await;
        if slot.session.is_none() {
            return Err(ServiceError::NotConnected);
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
        let slot = self.session.lock().await;
        let session = slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
        Ok(CapabilitiesInfo {
            profile_id: session.profile.profile_id.clone(),
            hardware_verified: session.profile.hardware_verified,
            capabilities: build_capability_views(&session.profile, &self.command_map),
        })
    }

    pub async fn get(
        &self,
        path: &str,
        bank: Option<u8>,
        preset: Option<u8>,
    ) -> Result<ApiValue, ServiceError> {
        let mut slot = self.session.lock().await;
        let SessionSlot {
            session,
            state,
            preset_cache: _,
        } = &mut *slot;
        let session = session.as_ref().ok_or(ServiceError::NotConnected)?;
        let (id, params) = command_for(path, bank, preset)?;
        let plan = CommandPlan {
            steps: vec![PlanStep {
                command: Command { id, params },
                timeout: None,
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

    pub async fn state(&self) -> Result<StateSnapshot, ServiceError> {
        let mut slot = self.session.lock().await;
        let session = slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
        let mut state = DeviceState::default();
        let mut missing = Vec::new();
        for id in [
            CommandId::GetVersion,
            CommandId::GetActiveState,
            CommandId::GetDeviceId,
            CommandId::GetGlobalSettings,
            CommandId::GetSoundConsole,
            CommandId::GetToneSet,
            CommandId::GetResetStatus,
            CommandId::GetWirelessPair,
        ] {
            let plan = Self::read_plan(Command {
                id,
                params: CommandParams::None,
            });
            match Self::execute_read(&session.executor, &plan).await {
                Ok(PlanOutcome::Completed { events }) => {
                    for event in &events {
                        state.apply(event);
                    }
                }
                Err(ServiceError::Plan(PlanError::Link(LinkError::ResponseTimeout))) => {
                    missing.push(state_issue(id, StateIssueReason::Timeout));
                }
                Err(ServiceError::Plan(PlanError::Decode(_))) => {
                    missing.push(state_issue(id, StateIssueReason::Decode));
                }
                Err(ServiceError::Plan(PlanError::UnsupportedCommand(_))) => {
                    missing.push(state_issue(id, StateIssueReason::Unsupported));
                }
                Err(error) => return Err(error),
            }
        }
        slot.state = state.clone();
        Ok(StateSnapshot { state, missing })
    }

    pub async fn presets(&self) -> Result<Vec<ToneNameState>, ServiceError> {
        let mut slot = self.session.lock().await;
        let session = slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
        let mut names = BTreeMap::new();
        for bank in 0..4 {
            for preset in 0..5 {
                let plan = Self::read_plan(Command {
                    id: CommandId::GetToneName,
                    params: CommandParams::ToneName { bank, preset },
                });
                let PlanOutcome::Completed { events } =
                    Self::execute_read(&session.executor, &plan).await?;
                for event in &events {
                    if let Event::ToneName(name) = event {
                        names.insert((name.bank, name.preset), name.name.clone());
                    }
                }
            }
        }
        slot.preset_cache.replace(names);
        Ok(slot.preset_cache.to_vec())
    }

    pub async fn shutdown(&self) {
        let mut slot = self.session.lock().await;
        let session = slot.session.take();
        slot.state = DeviceState::default();
        slot.preset_cache = PresetCache::default();
        if let Some(session) = session {
            let _ = session.link.shutdown().await;
            let _ = self.transport.disconnect(&session.device_id).await;
        }
        *self.status.lock().unwrap() = ServiceStatus {
            connected: false,
            device: None,
        };
    }

    async fn resolve_selector(
        &self,
        selector: &DeviceSelector,
    ) -> Result<DeviceSummary, ServiceError> {
        let snapshot = self.scan_snapshot();
        if let Some(summary) = self.match_selector(selector, &snapshot)? {
            return Ok(summary);
        }
        self.scan(self.config.default_scan_timeout).await?;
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

    fn read_plan(command: Command) -> CommandPlan {
        CommandPlan {
            steps: vec![PlanStep {
                command,
                timeout: None,
            }],
            allow_destructive: false,
        }
    }

    async fn resync(executor: &Executor, state: &mut DeviceState) -> Result<(), ServiceError> {
        let ids = [
            CommandId::GetVersion,
            CommandId::GetActiveState,
            CommandId::GetDeviceId,
            CommandId::GetGlobalSettings,
        ];
        let plan = CommandPlan {
            steps: ids
                .into_iter()
                .map(|id| PlanStep {
                    command: Command {
                        id,
                        params: CommandParams::None,
                    },
                    timeout: None,
                })
                .collect(),
            allow_destructive: false,
        };
        let PlanOutcome::Completed { events } = Self::execute_read(executor, &plan).await?;
        for event in &events {
            state.apply(event);
        }
        Ok(())
    }

    async fn execute_read(
        executor: &Executor,
        plan: &CommandPlan,
    ) -> Result<PlanOutcome, ServiceError> {
        let mut retries = 0;
        loop {
            match executor.execute(plan).await {
                // Busy means LinkTask rejected the step before writing; read-only replays are safe
                Err(PlanError::Link(LinkError::Busy)) if retries < BUSY_RETRIES => {
                    retries += 1;
                    tokio::time::sleep(BUSY_RETRY_DELAY).await;
                }
                result => return result.map_err(Into::into),
            }
        }
    }
}

#[cfg(any(test, debug_assertions))]
#[derive(Debug, Clone)]
pub struct TestSnapshot {
    pub state: DeviceState,
    pub preset_cache: Vec<ToneNameState>,
    pub connected: bool,
}

#[cfg(any(test, debug_assertions))]
impl Service {
    pub async fn test_snapshot(&self) -> TestSnapshot {
        let slot = self.session.lock().await;
        TestSnapshot {
            state: slot.state.clone(),
            preset_cache: slot.preset_cache.to_vec(),
            connected: slot.session.is_some(),
        }
    }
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
