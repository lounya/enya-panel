use crate::model::{CommandId, SafetyLevel};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct CapabilityId(pub String);
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ParamPath(pub String);
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct StatePath(pub String);
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SampleKey(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Capability {
    pub id: CapabilityId,
    pub kind: CapabilityKind,
    pub label_key: String,
    pub binding: CapabilityBinding,
    pub visible_when: VisibleWhen,
    pub read_only: bool,
    pub safety: SafetyLevel,
    pub default: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum CapabilityKind {
    Slider {
        min: i32,
        max: i32,
        step: u32,
        unit: Option<String>,
    },
    Toggle,
    Enum {
        options: Vec<EnumOption>,
    },
    Readout {
        format: ReadoutFormat,
    },
    LevelMeter,
    EqCurve(EqCurveSpec),
    PresetGrid(PresetGridSpec),
    Transport(TransportSpec),
    DrumGrid(DrumGridSpec),
    ColorPicker,
    Group,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum ReadoutFormat {
    Text,
    Integer,
    Percent,
    Enum,
    Version,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct EnumOption {
    pub value: String,
    pub label_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct EqCurveSpec {
    pub channels: Vec<EqChannelSpec>,
    pub bands: Vec<EqBandSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct EqChannelSpec {
    pub id: String,
    pub label_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct EqBandSpec {
    pub index: u8,
    pub freq_hz: u16,
    pub q_x100: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PresetGridSpec {
    pub banks: u8,
    pub presets_per_bank: u8,
    pub name_max_len: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct TransportSpec {
    pub actions: Vec<CapabilityId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct DrumGridSpec {
    pub styles: Vec<String>,
    pub patterns_per_style: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum CapabilityBinding {
    Scalar {
        state_path: StatePath,
        param: ParamPath,
        #[serde(default)]
        set: Option<ActionBinding>,
    },
    Readout {
        state_path: StatePath,
    },
    LevelMeter {
        sample_key: SampleKey,
    },
    ColorPicker {
        command: CommandId,
        param: ParamPath,
    },
    EqCurve {
        channels: Vec<EqChannelBinding>,
        bands: Vec<EqBandBinding>,
    },
    PresetGrid {
        #[serde(default)]
        select: Option<ActionBinding>,
        #[serde(default)]
        save: Option<ActionBinding>,
        #[serde(default)]
        rename: Option<ActionBinding>,
        #[serde(default)]
        copy: Option<ActionBinding>,
        #[serde(default)]
        delete: Option<ActionBinding>,
    },
    Transport {
        rec: ActionBinding,
        play: ActionBinding,
        stop: ActionBinding,
        undo: ActionBinding,
        clear: ActionBinding,
    },
    DrumGrid {
        style: ActionBinding,
        tempo: ActionBinding,
        pattern: ActionBinding,
        volume: ActionBinding,
    },
    Group {
        children: Vec<CapabilityId>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct EqChannelBinding {
    pub channel: String,
    pub state_path: StatePath,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct EqBandBinding {
    pub index: u8,
    pub gain_param: ParamPath,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ActionBinding {
    pub command: Option<CommandId>,
    pub source: ActionSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum ActionSource {
    Ble,
    Local,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum VisibleWhen {
    Always,
    Capability(CapabilityId),
    ParamEquals { path: ParamPath, value: ParamValue },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum ParamValue {
    Integer(i64),
    Boolean(bool),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BindingError {
    #[error("BLE action requires a command")]
    BleWithoutCommand,
    #[error("local action must not carry a command")]
    LocalWithCommand,
}

impl ActionBinding {
    pub fn validate(&self) -> Result<(), BindingError> {
        match (self.source, self.command) {
            (ActionSource::Ble, None) => Err(BindingError::BleWithoutCommand),
            (ActionSource::Local, Some(_)) => Err(BindingError::LocalWithCommand),
            _ => Ok(()),
        }
    }
}

#[test]
fn ble_action_requires_command() {
    let action = ActionBinding {
        command: None,
        source: ActionSource::Ble,
    };
    assert_eq!(action.validate(), Err(BindingError::BleWithoutCommand));
}

#[test]
fn local_action_rejects_command() {
    let action = ActionBinding {
        command: Some(CommandId::GetGlobalSettings),
        source: ActionSource::Local,
    };
    assert_eq!(action.validate(), Err(BindingError::LocalWithCommand));
}

#[test]
fn ble_action_with_command_is_valid() {
    let action = ActionBinding {
        command: Some(CommandId::GetGlobalSettings),
        source: ActionSource::Ble,
    };
    assert_eq!(action.validate(), Ok(()));
}

#[test]
fn slider_capability_serde_round_trip() {
    let kind = CapabilityKind::Slider {
        min: 0,
        max: 100,
        step: 1,
        unit: Some("%".into()),
    };
    let json = serde_json::to_string(&kind).unwrap();
    let back: CapabilityKind = serde_json::from_str(&json).unwrap();
    assert_eq!(back, kind);
}

#[test]
fn preset_grid_uses_presets_per_bank() {
    let spec = PresetGridSpec {
        banks: 4,
        presets_per_bank: 5,
        name_max_len: 16,
    };
    let json = serde_json::to_value(&spec).unwrap();
    assert_eq!(json["presets_per_bank"], 5);
    assert!(json.get("slots_per_bank").is_none());
}

#[test]
fn param_equals_uses_typed_value() {
    let when = VisibleWhen::ParamEquals {
        path: ParamPath("mode".into()),
        value: ParamValue::Integer(2),
    };
    let json = serde_json::to_string(&when).unwrap();
    assert!(json.contains("\"integer\":2"));
}
