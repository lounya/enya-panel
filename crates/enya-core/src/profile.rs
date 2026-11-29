use crate::capability::{
    ActionBinding, ActionSource, BindingError, Capability, CapabilityBinding, CapabilityKind,
};
use crate::model::{
    CommandId, EnyaGuitarDeviceEnum, Family, FirmwareRange, ProfileId, ProfileOrigin,
};
use serde::Deserialize;
use std::collections::HashMap;

fn default_chunk_size() -> usize {
    20
}

#[derive(Debug, Clone, Deserialize)]
pub struct DeviceProfile {
    pub profile_id: ProfileId,
    #[serde(rename = "enum")]
    pub enum_id: EnyaGuitarDeviceEnum,
    pub variant_index: Option<u16>,
    pub ble_names: Vec<String>,
    pub family: Family,
    pub write_uuid: uuid::Uuid,
    pub notify_uuid: uuid::Uuid,
    #[serde(default = "default_chunk_size")]
    pub chunk_size: usize,
    pub detection: DetectionRules,
    #[serde(default)]
    pub hardware_verified: bool,
    #[serde(default)]
    pub capability_set: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<Capability>,
    pub firmware: FirmwareRange,
    pub origin: ProfileOrigin,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DetectionRules {
    pub names: Vec<String>,
    #[serde(default)]
    pub service_uuids: Vec<uuid::Uuid>,
    #[serde(default)]
    pub probe_command: Option<CommandId>,
    #[serde(default)]
    pub expected_fields: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectionResult {
    pub profile_id: ProfileId,
    pub confidence: u32,
    pub evidence: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct CapabilitySetToml {
    #[serde(default)]
    capabilities: Vec<Capability>,
}

#[derive(Debug, Deserialize)]
struct ProfileFile {
    profiles: Vec<DeviceProfile>,
    #[serde(default)]
    capability_sets: HashMap<String, CapabilitySetToml>,
}

#[derive(Debug, Default)]
pub struct ProfileStore {
    profiles: HashMap<ProfileId, DeviceProfile>,
}

#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    #[error("invalid profile toml: {0}")]
    Toml(#[from] toml::de::Error),
    #[error("duplicate profile_id: {0}")]
    DuplicateProfileId(String),
    #[error("duplicate enum variant: {0:?}/{1}")]
    DuplicateEnumVariant(EnyaGuitarDeviceEnum, u16),
    #[error("profile {0} has no ble_names")]
    EmptyBleNames(String),
    #[error("profile {0} has c3981g origin without variant_index")]
    MissingVariantIndex(String),
    #[error("profile {0} has invalid action binding: {1}")]
    Binding(String, BindingError),
    #[error("profile {0} has invalid default for {1}: {2}")]
    InvalidDefault(String, String, String),
    #[error("missing capability set: {0}")]
    MissingCapabilitySet(String),
    #[error("profile {0} has duplicate capability {1}")]
    DuplicateCapability(String, String),
}

impl ProfileStore {
    pub fn from_toml(input: &str) -> Result<Self, ProfileError> {
        let file: ProfileFile = toml::from_str(input)?;
        let mut profiles = HashMap::new();
        let mut seen_variants = std::collections::HashSet::new();
        for mut profile in file.profiles {
            let id = profile.profile_id.0.clone();
            if profile.ble_names.is_empty() {
                return Err(ProfileError::EmptyBleNames(id));
            }
            if profile.origin == ProfileOrigin::C3981g && profile.variant_index.is_none() {
                return Err(ProfileError::MissingVariantIndex(id));
            }
            if let Some(variant) = profile.variant_index
                && !seen_variants.insert((profile.enum_id, variant))
            {
                return Err(ProfileError::DuplicateEnumVariant(profile.enum_id, variant));
            }
            if let Some(set_name) = &profile.capability_set {
                let set = file
                    .capability_sets
                    .get(set_name)
                    .ok_or_else(|| ProfileError::MissingCapabilitySet(set_name.clone()))?;
                let mut merged = set.capabilities.clone();
                merged.append(&mut profile.capabilities);
                profile.capabilities = merged;
            }
            let mut seen_capabilities = std::collections::HashSet::new();
            for capability in &profile.capabilities {
                if !seen_capabilities.insert(capability.id.0.as_str()) {
                    return Err(ProfileError::DuplicateCapability(
                        id,
                        capability.id.0.clone(),
                    ));
                }
            }
            for capability in &profile.capabilities {
                validate_binding(&id, &capability.binding)?;
                validate_default(&id, capability)?;
            }
            if profiles
                .insert(profile.profile_id.clone(), profile)
                .is_some()
            {
                return Err(ProfileError::DuplicateProfileId(id));
            }
        }
        Ok(Self { profiles })
    }

    pub fn get(&self, id: &ProfileId) -> Option<&DeviceProfile> {
        self.profiles.get(id)
    }

    pub fn find_by_enum(
        &self,
        enum_id: EnyaGuitarDeviceEnum,
        variant_index: Option<u16>,
    ) -> Option<&DeviceProfile> {
        self.profiles
            .values()
            .find(|p| p.enum_id == enum_id && p.variant_index == variant_index)
    }

    pub fn find_by_ble_name(&self, name: &str) -> Option<&DeviceProfile> {
        self.profiles
            .values()
            .find(|p| p.ble_names.iter().any(|candidate| candidate == name))
    }
}

fn validate_binding(profile_id: &str, binding: &CapabilityBinding) -> Result<(), ProfileError> {
    let actions: Vec<&ActionBinding> = match binding {
        CapabilityBinding::Scalar { set, .. } => set.iter().collect(),
        CapabilityBinding::PresetGrid {
            select,
            save,
            rename,
            copy,
            delete,
        } => [select, save, rename, copy, delete]
            .into_iter()
            .filter_map(|action| action.as_ref())
            .collect(),
        CapabilityBinding::Transport {
            rec,
            play,
            stop,
            undo,
            clear,
        } => {
            vec![rec, play, stop, undo, clear]
        }
        CapabilityBinding::DrumGrid {
            style,
            tempo,
            pattern,
            volume,
        } => {
            vec![style, tempo, pattern, volume]
        }
        _ => Vec::new(),
    };
    for action in actions {
        action
            .validate()
            .map_err(|e| ProfileError::Binding(profile_id.to_string(), e))?;
    }
    Ok(())
}

fn validate_default(profile_id: &str, capability: &Capability) -> Result<(), ProfileError> {
    let Some(default) = capability.default else {
        return Ok(());
    };
    let invalid = |reason: &str| {
        ProfileError::InvalidDefault(
            profile_id.to_string(),
            capability.id.0.clone(),
            reason.to_string(),
        )
    };
    if capability.read_only {
        return Err(invalid("read-only capability cannot carry a default"));
    }
    let CapabilityBinding::Scalar {
        set: Some(action), ..
    } = &capability.binding
    else {
        return Err(invalid(
            "default requires a scalar binding with a set action",
        ));
    };
    if action.source != ActionSource::Ble {
        return Err(invalid("default requires a BLE set action"));
    }
    if action.command.is_none() {
        return Err(invalid("default requires a command on the set action"));
    }
    match &capability.kind {
        CapabilityKind::Slider { min, max, step, .. } => {
            let (min, max, step, default) = (
                i64::from(*min),
                i64::from(*max),
                i64::from(*step),
                i64::from(default),
            );
            if step == 0 {
                return Err(invalid("default requires a non-zero slider step"));
            }
            if default < min || default > max {
                return Err(invalid("default is outside the slider range"));
            }
            if (default - min) % step != 0 {
                return Err(invalid("default is not on a slider step"));
            }
            Ok(())
        }
        CapabilityKind::Toggle => {
            if matches!(default, 0 | 1) {
                Ok(())
            } else {
                Err(invalid("toggle default must be 0 or 1"))
            }
        }
        CapabilityKind::Enum { options } => {
            let default = default.to_string();
            if options.iter().any(|option| option.value == default) {
                Ok(())
            } else {
                Err(invalid("default is not an enum option"))
            }
        }
        _ => Err(invalid("default is not supported for this kind")),
    }
}
