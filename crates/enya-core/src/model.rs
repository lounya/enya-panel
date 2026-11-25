use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
pub struct ModelId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ProfileId(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SafetyLevel {
    Safe,
    StateChanging,
    Destructive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileOrigin {
    C3981g,
    Manual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirmwareRange {
    pub min: String,
    pub max: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandId {
    GetVersion,
    GetActiveState,
    GetDeviceId,
    GetGlobalSettings,
    GetSoundConsole,
    GetToneSet,
    GetToneName,
    SetGlobalSettings,
    SetSoundConsole,
    SetToneSet,
    SaveToneName,
    SetActiveState,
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    VersionInfo(VersionInfo),
    ActiveState(u8),
    DeviceIdentity(DeviceIdentity),
    GlobalSettings(GlobalSettings),
    SoundConsole(SoundConsoleState),
    ToneSet(ToneSetState),
    ToneName(ToneNameState),
    Raw { opcode: u16, payload: Vec<u8> },
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct VersionInfo {
    pub device_name: String,
    pub boot_version: String,
    pub app_version: String,
    pub device_version: String,
    pub run_mode: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DeviceIdentity {
    pub device_level: u8,
    pub device_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GlobalSettings {
    pub master_volume: u8,
    pub screen_light: u8,
    pub auto_close_time: u8,
    pub language: u8,
    pub tuner_sound: u8,
    pub battery: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SoundConsoleState {
    pub switch: u8,
    pub kind: u8,
    pub gt_in: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ToneSetState {
    pub bank: u8,
    pub presets: [u8; 4],
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ToneNameState {
    pub bank: u8,
    pub preset: u8,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeviceState {
    pub version: Option<VersionInfo>,
    pub active_state: Option<u8>,
    pub identity: Option<DeviceIdentity>,
    pub global: Option<GlobalSettings>,
    pub sound_console: Option<SoundConsoleState>,
    pub tone_set: Option<ToneSetState>,
    pub tone_name: Option<ToneNameState>,
    pub battery: Option<u8>,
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
    assert_eq!(state.sound_console, None);
    assert_eq!(state.tone_set, None);
    assert_eq!(state.tone_name, None);
    assert_eq!(state.battery, None);
}

#[test]
fn command_id_serde_uses_snake_case() {
    let json = serde_json::to_string(&CommandId::GetGlobalSettings).unwrap();
    assert_eq!(json, "\"get_global_settings\"");
}
