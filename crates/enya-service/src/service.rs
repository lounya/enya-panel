use crate::capability::{build_capability_views, is_stage3_id};
use crate::config::ServiceConfig;
use crate::error::ServiceError;
use crate::get::command_for;
use enya_ble_api::{BleEvent, BleTransport, CharacteristicId, DeviceId, ScanEvent, ScanFilter};
use enya_client::{
    ApiErrorDetails, ApiValue, CapabilitiesInfo, CapabilityValue, CloneEqSnapshot, DeviceInfo,
    DeviceSelector, DeviceSummary, StateIssue, StateIssueReason, StateSnapshot, ToneSnapshot,
    ToolsSnapshot,
};
use enya_core::{
    CapabilityBinding, CapabilityId, CapabilityKind, Command, CommandId, CommandParams,
    DeviceProfile, DeviceState, EnyaGuitarDeviceEnum, Event, ProfileStore, SafetyLevel,
    SoundConsoleModeState, SoundConsoleState, StatePath, ToneNameState, ToneSetState,
    state_paths_for,
};
use enya_protocol::codec::nexg2::Nexg2Codec;
use enya_protocol::command_map::nexg2::Nexg2CommandMap;
use enya_protocol::command_map::{CommandSpec, SwitchPolicy, ToneMode};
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
const MIXER_WRITE_SETTLE: Duration = Duration::from_secs(4);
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
        let mut slot = self.session.lock().await;
        if slot.state.version.is_none() {
            let outcome = {
                let session = slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
                let plan = Self::read_plan(Command {
                    id: CommandId::GetVersion,
                    params: CommandParams::None,
                });
                Self::execute_read(&session.executor, &plan).await
            };
            // A failed version read keeps the stage 2 views; only stage 3 needs the name.
            if let Ok(PlanOutcome::Completed { events }) = outcome {
                for event in &events {
                    slot.state.apply(event);
                }
            }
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
        // The stage 3 blocks have their own reads; a stage 2 refresh keeps them.
        let mut state = DeviceState {
            tone: slot.state.tone,
            tools: slot.state.tools,
            clone_eq: slot.state.clone_eq,
            ..DeviceState::default()
        };
        let mut missing = Vec::new();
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
                Err(error) => match issue_reason(&error) {
                    Some(reason) => missing.push(state_issue(id, reason)),
                    None => return Err(error),
                },
            }
        }
        slot.state = state.clone();
        Ok(StateSnapshot { state, missing })
    }

    pub async fn tone(&self) -> Result<ToneSnapshot, ServiceError> {
        let mut slot = self.session.lock().await;
        let session = slot.session.as_ref().ok_or(ServiceError::NotConnected)?;
        // Start from the previous block so a failed read keeps its last value.
        let mut state = DeviceState {
            tone: slot.state.tone,
            ..DeviceState::default()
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
                Err(error) => match issue_reason(&error) {
                    Some(reason) => missing.push(state_issue(id, reason)),
                    None => return Err(error),
                },
            }
        }
        let tone = state.tone.unwrap_or_default();
        slot.state.tone = Some(tone);
        Ok(ToneSnapshot { tone, missing })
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
                None => Err(error),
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
                None => Err(error),
            },
        }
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

    pub async fn preset_select(&self, bank: u8, preset: u8) -> Result<ToneSetState, ServiceError> {
        validate_preset_index(bank, preset)?;
        let mut slot = self.session.lock().await;
        let SessionSlot {
            session,
            state,
            preset_cache: _,
        } = &mut *slot;
        let session = session.as_ref().ok_or(ServiceError::NotConnected)?;
        if !session.profile.hardware_verified {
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

        Self::require_active_guitar(state, &session.executor).await?;
        let current = Self::read_tone_set(&session.executor).await?;
        let mut expected = current;
        expected.bank = bank;
        expected.presets[usize::from(bank)] = preset;

        if needs_mode {
            Self::require_active_guitar(state, &session.executor).await?;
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
                }],
                allow_destructive: false,
            };
            Self::execute_write(&session.executor, &plan).await?;
            if spec.mode_settle_ms > 0 {
                tokio::time::sleep(Duration::from_millis(spec.mode_settle_ms)).await;
            }
        }

        Self::require_active_guitar(state, &session.executor).await?;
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
            }],
            allow_destructive: false,
        };
        if let Err(error) = Self::execute_write(&session.executor, &plan).await {
            state.tone_set = None;
            return Err(error);
        }
        let actual = match Self::read_tone_set(&session.executor).await {
            Ok(actual) => actual,
            Err(error) => {
                state.tone_set = None;
                return Err(error);
            }
        };
        state.tone_set = Some(actual.clone());
        if actual != expected {
            return Err(ServiceError::EffectNotApplied {
                details: ApiErrorDetails::ToneSet { expected, actual },
            });
        }
        // The tone chain follows the selected preset; tools and lamp are global.
        state.tone = None;
        state.clone_eq = None;
        Ok(actual)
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
        let SessionSlot {
            session,
            state: _,
            preset_cache,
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
        let SessionSlot {
            session,
            state,
            preset_cache: _,
        } = &mut *slot;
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
        validate_value(&capability.kind, &value)?;
        match command {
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
            _ => Err(ServiceError::Unavailable(format!(
                "unsupported set command: {command:?}"
            ))),
        }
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
                Err(_) => {
                    state.mixer = None;
                    return Err(ServiceError::Unavailable("state_missing".into()));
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
        state.mixer = Some(second);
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
        let current = Self::read_console_mode(executor).await?;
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
            }],
            allow_destructive,
        };
        Self::execute_write(executor, &plan).await?;
        if spec.response_opcode == 0 {
            tokio::time::sleep(MIXER_WRITE_SETTLE).await;
        }
        let first = Self::read_console_mode(executor).await?;
        let second = Self::read_console_mode(executor).await?;
        if first != second {
            return Err(ServiceError::Unavailable("ambiguous_read_back".into()));
        }
        let actual = first.switch != 0;
        let mixer = state.mixer.get_or_insert_default();
        mixer.switch = first.switch;
        mixer.kind = first.kind;
        if actual != on {
            return Err(ServiceError::EffectNotApplied {
                details: ApiErrorDetails::Capability {
                    expected: value,
                    actual: CapabilityValue::Boolean(actual),
                },
            });
        }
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

    async fn execute_write(
        executor: &Executor,
        plan: &CommandPlan,
    ) -> Result<PlanOutcome, ServiceError> {
        let mut retries = 0;
        loop {
            match executor.execute(plan).await {
                // Busy means LinkTask rejected the step before writing; a sent frame is never replayed
                Err(PlanError::Link(LinkError::Busy)) if retries < BUSY_RETRIES => {
                    retries += 1;
                    tokio::time::sleep(BUSY_RETRY_DELAY).await;
                }
                result => return result.map_err(Into::into),
            }
        }
    }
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

    pub async fn clear_version_for_test(&self) {
        self.session.lock().await.state.version = None;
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
    use enya_client::ApiErrorCode;
    use enya_core::{CapabilityKind, MixerChannels, SoundConsoleState};
    use enya_mock::CannedTransport;
    use enya_protocol::command_map::{SwitchPolicy, ToneMode};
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
}
