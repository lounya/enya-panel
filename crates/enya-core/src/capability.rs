use crate::model::{CommandId, SafetyLevel};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CapabilityId(pub String);
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ParamPath(pub String);
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StatePath(pub String);
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SampleKey(pub String);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Capability {
    pub id: CapabilityId,
    pub kind: CapabilityKind,
    pub label_key: String,
    pub binding: CapabilityBinding,
    pub visible_when: VisibleWhen,
    pub read_only: bool,
    pub safety: SafetyLevel,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CapabilityKind {
    Slider,
    Toggle,
    Enum,
    Readout,
    LevelMeter,
    EqCurve(EqCurveSpec),
    PresetGrid(PresetGridSpec),
    Transport(TransportSpec),
    DrumGrid(DrumGridSpec),
    ColorPicker,
    Group,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EqCurveSpec {
    pub channels: Vec<EqChannelSpec>,
    pub bands: Vec<EqBandSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EqChannelSpec {
    pub id: String,
    pub label_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EqBandSpec {
    pub index: u8,
    pub freq_hz: u16,
    pub q_x100: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresetGridSpec {
    pub banks: u8,
    pub slots_per_bank: u8,
    pub name_max_len: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransportSpec {
    pub actions: Vec<CapabilityId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrumGridSpec {
    pub styles: Vec<String>,
    pub patterns_per_style: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CapabilityBinding {
    Scalar {
        command: CommandId,
        param: ParamPath,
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
        load: ActionBinding,
        save: ActionBinding,
        rename: ActionBinding,
        copy: ActionBinding,
        delete: ActionBinding,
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
pub struct EqChannelBinding {
    pub channel: String,
    pub state_path: StatePath,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EqBandBinding {
    pub index: u8,
    pub gain_param: ParamPath,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionBinding {
    pub command: Option<CommandId>,
    pub source: ActionSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionSource {
    Ble,
    Local,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VisibleWhen {
    Always,
    Capability(CapabilityId),
    ParamEquals {
        path: ParamPath,
        value: serde_json::Value,
    },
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
