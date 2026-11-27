use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum EnyaGuitarDeviceEnum {
    #[serde(rename = "UNKNOWN")]
    Unknown,
    #[serde(rename = "NovaGo")]
    NovaGo,
    #[serde(rename = "NovaU")]
    NovaU,
    #[serde(rename = "NEXG")]
    Nexg,
    #[serde(rename = "NEXG2")]
    Nexg2,
    #[serde(rename = "FS_DEVICE")]
    FsDevice,
    #[serde(rename = "NEXG2N")]
    Nexg2n,
    #[serde(rename = "CYBER_G")]
    CyberG,
    #[serde(rename = "X3_PRO")]
    X3Pro,
    #[serde(rename = "NOVA_SONIC")]
    NovaSonic,
    #[serde(rename = "NEXG_SE")]
    NexgSe,
    #[serde(rename = "INSPIRE")]
    Inspire,
    #[serde(rename = "SONIC_SPEC")]
    SonicSpec,
    #[serde(rename = "SONIC_2025")]
    Sonic2025,
    #[serde(rename = "INSPIRE_PRO")]
    InspirePro,
    #[serde(rename = "CYBER_MINI")]
    CyberMini,
    #[serde(rename = "INSPIRE_NEO")]
    InspireNeo,
    #[serde(rename = "XMARI_ST")]
    XmariSt,
    #[serde(rename = "INSPIRE_PLUS")]
    InspirePlus,
    #[serde(rename = "SP1_1")]
    Sp1_1,
    #[serde(rename = "CYBER_G_PRO")]
    CyberGPro,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Family {
    LegacyNova,
    GenericAa55,
    Nexg,
    Nexg2,
    #[serde(rename = "devicetool")]
    DeviceTool,
    Sonic,
    Xmari,
    Fs,
    Misc,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ModelId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ProfileId(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SafetyLevel {
    Safe,
    StateChanging,
    Destructive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ProfileOrigin {
    C3981g,
    Manual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FirmwareRange {
    pub min: String,
    pub max: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum CommandId {
    GetVersion,
    GetActiveState,
    GetDeviceId,
    GetGlobalSettings,
    GetSoundConsole,
    GetSoundConsoleMode,
    GetToneSet,
    GetToneName,
    GetResetStatus,
    GetWirelessPair,
    SetGlobalSettings,
    SetSoundConsole,
    SetSoundConsoleMode,
    SetToneSet,
    SaveToneName,
    SetActiveState,
    SetToneMode,
    GetGuitarEq,
    GetVoiceEq,
    GetBtEq,
    GetVoiceReverb,
    GetComp,
    GetDist,
    GetOctave,
    GetFx,
    GetDry,
    GetDelay,
    GetReverb,
    GetCloneEq,
    GetLamp,
    GetTools,
    SetGuitarEq,
    SetVoiceEq,
    SetBtEq,
    SetVoiceReverb,
    SetComp,
    SetDist,
    SetOctave,
    SetFx,
    SetDry,
    SetDelay,
    SetReverb,
    SetCloneEq,
    SetLamp,
    SetTools,
    SetWirelessPair,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub id: CommandId,
    pub params: CommandParams,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandParams {
    None,
    GlobalSettings {
        master_volume: u8,
        screen_light: u8,
        auto_close_time: u8,
        language: u8,
        tuner_sound: u8,
    },
    SoundConsole {
        switch: u8,
        kind: u8,
        gt_in: u16,
        channels: Option<MixerChannels>,
    },
    SoundConsoleMode {
        switch: u8,
        kind: u8,
        volume: u16,
    },
    ToneSet {
        bank: u8,
        presets: [u8; 4],
    },
    ToneName {
        bank: u8,
        preset: u8,
    },
    SaveToneName {
        bank: u8,
        preset: u8,
        name: String,
    },
    ActiveState(bool),
    ToneMode {
        mode: u8,
    },
    Eq {
        switch: u8,
        kind: u8,
        bands: [u16; 10],
        level: u16,
    },
    VoiceReverb {
        switch: u8,
        kind: u8,
        level: u16,
    },
    Comp {
        switch: u8,
        attack: u16,
        release: u16,
        level: u16,
        ratio: u16,
        threshold: u16,
    },
    Dist {
        switch: u8,
        level: u16,
        gain: u16,
        tone: u16,
        mix: u16,
    },
    Octave {
        switch: u8,
        dry: u16,
        wet: u16,
    },
    Fx {
        switch: u8,
        kind: u8,
        pre_delay: Option<u16>,
        level: Option<u16>,
        depth: u16,
        rate: u16,
        range: Option<u16>,
        mix: Option<u16>,
    },
    Dry {
        switch: u8,
        level: u16,
    },
    Delay {
        switch: u8,
        kind: u8,
        time: u16,
        feedback: u16,
        level: u16,
    },
    Reverb {
        switch: u8,
        kind: u8,
        decay: u16,
        pre_delay: u16,
        lp: u16,
        hp: u16,
        level: u16,
    },
    CloneEq {
        switch: u8,
        kind: u8,
        freqs: [u16; 20],
        gains: [u16; 20],
    },
    Lamp {
        mode: u8,
        red: u8,
        green: u8,
        blue: u8,
    },
    Tools {
        drum_follow: u8,
        drum_switch: u8,
        drum_style: u8,
        bpm: u8,
        loop_volume: u8,
        drum_volume: u8,
        board_key: u8,
    },
    WirelessPair {
        part_type: u8,
        mode: u8,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    VersionInfo(VersionInfo),
    ActiveState(u8),
    DeviceIdentity(DeviceIdentity),
    GlobalSettings(GlobalSettings),
    SoundConsole(SoundConsoleState),
    SoundConsoleMode(SoundConsoleModeState),
    ToneSet(ToneSetState),
    ToneName(ToneNameState),
    ResetStatus(u8),
    WirelessPair(WirelessPairState),
    GuitarEq(EqState),
    VoiceEq(EqState),
    BtEq(EqState),
    VoiceReverb(VoiceReverbState),
    Comp(CompState),
    Dist(DistState),
    Octave(OctaveState),
    Fx(FxState),
    Dry(DryState),
    Delay(DelayState),
    Reverb(ReverbState),
    CloneEq(CloneEqState),
    Lamp(LampState),
    Tools(ToolsState),
    Raw { opcode: u16, payload: Vec<u8> },
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VersionInfo {
    pub device_name: String,
    pub boot_version: String,
    pub app_version: String,
    pub device_version: String,
    pub run_mode: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DeviceIdentity {
    pub device_level: u8,
    pub device_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct GlobalSettings {
    pub master_volume: u8,
    pub screen_light: u8,
    pub auto_close_time: u8,
    pub language: u8,
    pub tuner_sound: u8,
    pub battery: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MixerChannels {
    pub line_out: u16,
    pub line_in: u16,
    pub otg: u16,
    pub mic: u16,
    pub hp: u16,
    pub bt: u16,
    pub gt: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SoundConsoleState {
    pub switch: u8,
    #[serde(rename = "type")]
    pub kind: u8,
    pub gt_in: u16,
    pub channels: Option<MixerChannels>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SoundConsoleModeState {
    pub switch: u8,
    #[serde(rename = "type")]
    pub kind: u8,
    pub volume: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct WirelessPairState {
    pub fs_status: u8,
    pub mic_status: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ToneSetState {
    pub bank: u8,
    pub presets: [u8; 4],
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ToneNameState {
    pub bank: u8,
    pub preset: u8,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct EqState {
    pub switch: u8,
    #[serde(rename = "type")]
    pub kind: u8,
    pub bands: [u16; 10],
    pub level: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct CompState {
    pub switch: u8,
    pub attack: u16,
    pub release: u16,
    pub level: u16,
    pub ratio: u16,
    pub threshold: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DistState {
    pub switch: u8,
    pub level: u16,
    pub gain: u16,
    pub tone: u16,
    pub mix: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct OctaveState {
    pub switch: u8,
    pub dry: u16,
    pub wet: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FxState {
    pub switch: u8,
    #[serde(rename = "type")]
    pub kind: u8,
    pub pre_delay: u16,
    pub level: u16,
    pub rate: u16,
    pub depth: u16,
    pub range: u16,
    pub mix: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DryState {
    pub switch: u8,
    pub level: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DelayState {
    pub switch: u8,
    #[serde(rename = "type")]
    pub kind: u8,
    pub time: u16,
    pub feedback: u16,
    pub level: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ReverbState {
    pub switch: u8,
    #[serde(rename = "type")]
    pub kind: u8,
    pub decay: u16,
    pub pre_delay: u16,
    pub lp: u16,
    pub hp: u16,
    pub level: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct VoiceReverbState {
    pub switch: u8,
    #[serde(rename = "type")]
    pub kind: u8,
    pub level: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct CloneEqState {
    pub switch: u8,
    #[serde(rename = "type")]
    pub kind: u8,
    pub freqs: [u16; 20],
    pub gains: [u16; 20],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct LampState {
    pub mode: u8,
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ToolsState {
    pub drum_follow: u8,
    pub drum_switch: u8,
    pub drum_style: u8,
    /// Wire value, UI = bpm + 40.
    pub bpm: u8,
    pub loop_volume: u8,
    pub drum_volume: u8,
    pub ft_status: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ToneState {
    pub guitar_eq: Option<EqState>,
    pub voice_eq: Option<EqState>,
    pub bt_eq: Option<EqState>,
    pub voice_reverb: Option<VoiceReverbState>,
    pub comp: Option<CompState>,
    pub dist: Option<DistState>,
    pub octave: Option<OctaveState>,
    pub fx: Option<FxState>,
    pub dry: Option<DryState>,
    pub delay: Option<DelayState>,
    pub reverb: Option<ReverbState>,
}

pub fn clamp_clone_gain(value: u16) -> u16 {
    value.min(24)
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DeviceState {
    pub version: Option<VersionInfo>,
    pub active_state: Option<u8>,
    pub identity: Option<DeviceIdentity>,
    pub global: Option<GlobalSettings>,
    pub mixer: Option<SoundConsoleState>,
    pub tone_set: Option<ToneSetState>,
    pub reset_status: Option<u8>,
    pub wireless: Option<WirelessPairState>,
    pub tone: Option<ToneState>,
    pub tools: Option<ToolsState>,
    pub lamp: Option<LampState>,
    pub clone_eq: Option<CloneEqState>,
}

#[test]
fn enum_serde_uses_app_names() {
    let json = serde_json::to_string(&EnyaGuitarDeviceEnum::NexgSe).unwrap();
    assert_eq!(json, "\"NEXG_SE\"");
    let back: EnyaGuitarDeviceEnum = serde_json::from_str("\"NEXG2N\"").unwrap();
    assert_eq!(back, EnyaGuitarDeviceEnum::Nexg2n);
}

#[test]
fn device_state_starts_empty() {
    let state = DeviceState::default();
    assert_eq!(state.version, None);
    assert_eq!(state.active_state, None);
    assert_eq!(state.identity, None);
    assert_eq!(state.global, None);
    assert_eq!(state.mixer, None);
    assert_eq!(state.tone_set, None);
    assert_eq!(state.reset_status, None);
    assert_eq!(state.wireless, None);
}

#[test]
fn command_id_serde_uses_snake_case() {
    let json = serde_json::to_string(&CommandId::GetGlobalSettings).unwrap();
    assert_eq!(json, "\"get_global_settings\"");
}

#[test]
fn sound_console_short_state_has_no_channels() {
    let state = SoundConsoleState {
        switch: 1,
        kind: 2,
        gt_in: 3,
        channels: None,
    };
    let json = serde_json::to_value(state).unwrap();
    assert_eq!(json["type"], 2);
    assert!(json["channels"].is_null());
}

#[test]
fn sound_console_full_state_round_trips() {
    let state = SoundConsoleState {
        switch: 1,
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
    let back: SoundConsoleState =
        serde_json::from_str(&serde_json::to_string(&state).unwrap()).unwrap();
    assert_eq!(back, state);
}

#[test]
fn device_state_applies_reset_status_and_wireless() {
    let mut state = DeviceState::default();
    state.apply(&Event::ResetStatus(1));
    state.apply(&Event::WirelessPair(WirelessPairState {
        fs_status: 2,
        mic_status: 0,
    }));
    assert_eq!(state.reset_status, Some(1));
    assert_eq!(
        state.wireless,
        Some(WirelessPairState {
            fs_status: 2,
            mic_status: 0
        })
    );
}

#[test]
fn tone_state_round_trips() {
    let state = ToneState {
        guitar_eq: Some(EqState {
            switch: 1,
            kind: 0,
            bands: [10; 10],
            level: 60,
        }),
        ..ToneState::default()
    };
    let json = serde_json::to_value(state).unwrap();
    assert_eq!(json["guitar_eq"]["type"], 0);
    assert_eq!(json["guitar_eq"]["bands"][0], 10);
}

#[test]
fn tools_bpm_is_wire_value() {
    let tools = ToolsState {
        bpm: 80,
        ..ToolsState::default()
    };
    assert_eq!(tools.bpm + 40, 120);
}

#[test]
fn clone_gain_is_clamped_to_twenty_four() {
    assert_eq!(clamp_clone_gain(25), 24);
    assert_eq!(clamp_clone_gain(24), 24);
}
