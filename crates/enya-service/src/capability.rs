use enya_client::{ActionView, CapabilityActions, CapabilityView};
use enya_core::{
    ActionBinding, ActionSource, Capability, CapabilityBinding, CommandId, DeviceProfile,
    SafetyLevel, StatePath, command_for_state_path,
};
use enya_protocol::command_map::CommandSpec;
use enya_protocol::command_map::nexg2::Nexg2CommandMap;
use std::collections::BTreeSet;

const SOUND_CONSOLE_PATHS: [&str; 10] = [
    "mixer.switch",
    "mixer.type",
    "mixer.gt_in",
    "mixer.channels.line_out",
    "mixer.channels.line_in",
    "mixer.channels.otg",
    "mixer.channels.mic",
    "mixer.channels.hp",
    "mixer.channels.bt",
    "mixer.channels.gt",
];

// active_state lets the frontend disable selection while the guitar is deactivated.
const TONE_SET_PATHS: [&str; 3] = ["active_state", "tone_set.bank", "tone_set.presets"];

pub fn stage3_groups() -> &'static [&'static str] {
    &["tone", "tools", "lamp", "global", "wireless", "reset"]
}

pub fn is_stage3_id(id: &str) -> bool {
    stage3_groups().iter().any(|root| {
        id == *root
            || id
                .strip_prefix(root)
                .is_some_and(|rest| rest.starts_with('.'))
    })
}

// The NEXG SE firmware keeps the tools block readable but ignores every 0x0028
// write; the official app sends the same frame and the model has no drum machine.
pub fn is_tools_id(id: &str) -> bool {
    id == "tools" || id.starts_with("tools.")
}

pub fn build_capability_views(
    profile: &DeviceProfile,
    command_map: &Nexg2CommandMap,
) -> Vec<CapabilityView> {
    let mut kept: BTreeSet<&str> = profile
        .capabilities
        .iter()
        .filter(|capability| leaf_survives(capability, command_map))
        .map(|capability| capability.id.0.as_str())
        .collect();
    // Groups survive only while at least one child does, so resolve them to a fixed point.
    loop {
        let mut changed = false;
        for capability in &profile.capabilities {
            if kept.contains(capability.id.0.as_str()) {
                continue;
            }
            if let CapabilityBinding::Group { children } = &capability.binding
                && children.iter().any(|child| kept.contains(child.0.as_str()))
            {
                kept.insert(capability.id.0.as_str());
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    profile
        .capabilities
        .iter()
        .filter(|capability| kept.contains(capability.id.0.as_str()))
        .map(|capability| capability_view(capability, command_map))
        .collect()
}

pub fn action_view(
    capability: &Capability,
    binding: &ActionBinding,
    command_map: &Nexg2CommandMap,
) -> Option<ActionView> {
    if binding.source != ActionSource::Ble {
        return None;
    }
    let command = binding.command.filter(|id| command_map.spec(*id).is_some());
    let effect_verified = command
        .and_then(|id| command_map.spec(id))
        .is_some_and(|spec| spec.effect_verified);
    let (safety, required_state_paths) = match binding.command {
        Some(CommandId::SetSoundConsole) => (capability.safety, sound_console_paths()),
        Some(CommandId::SetToneSet) => (
            SafetyLevel::StateChanging,
            TONE_SET_PATHS
                .iter()
                .map(|path| StatePath((*path).to_string()))
                .collect(),
        ),
        Some(CommandId::SaveToneName) => (SafetyLevel::Destructive, Vec::new()),
        _ => (capability.safety, required_state_paths(capability)),
    };
    Some(ActionView {
        command,
        effect_verified,
        safety,
        required_state_paths,
    })
}

pub fn required_state_paths(capability: &Capability) -> Vec<StatePath> {
    match &capability.binding {
        CapabilityBinding::Scalar { state_path, .. }
        | CapabilityBinding::Readout { state_path } => vec![state_path.clone()],
        _ => Vec::new(),
    }
}

fn leaf_survives(capability: &Capability, command_map: &Nexg2CommandMap) -> bool {
    match &capability.binding {
        CapabilityBinding::Readout { state_path } => {
            read_spec(state_path, command_map).is_some_and(|spec| spec.verified)
        }
        CapabilityBinding::Scalar { state_path, .. } => {
            read_spec(state_path, command_map).is_some()
        }
        CapabilityBinding::Group { .. } => false,
        _ => true,
    }
}

fn read_spec<'a>(
    state_path: &StatePath,
    command_map: &'a Nexg2CommandMap,
) -> Option<&'a CommandSpec> {
    command_for_state_path(&state_path.0).and_then(|id| command_map.spec(id))
}

fn capability_view(capability: &Capability, command_map: &Nexg2CommandMap) -> CapabilityView {
    let mut actions = CapabilityActions {
        set: None,
        select: None,
        rename: None,
    };
    match &capability.binding {
        CapabilityBinding::Scalar {
            set: Some(binding), ..
        } => actions.set = action_view(capability, binding, command_map),
        CapabilityBinding::PresetGrid { select, rename, .. } => {
            actions.select = select
                .as_ref()
                .and_then(|binding| action_view(capability, binding, command_map));
            actions.rename = rename
                .as_ref()
                .and_then(|binding| action_view(capability, binding, command_map));
        }
        _ => {}
    }
    CapabilityView {
        capability: capability.clone(),
        required_state_paths: required_state_paths(capability),
        actions,
    }
}

fn sound_console_paths() -> Vec<StatePath> {
    SOUND_CONSOLE_PATHS
        .iter()
        .map(|path| StatePath((*path).to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ServiceConfig;
    use enya_core::{
        ActionBinding, Capability, CapabilityBinding, CapabilityId, CapabilityKind, ProfileId,
        ProfileStore, ReadoutFormat, SafetyLevel, StatePath, VisibleWhen, command_for_state_path,
        state_paths_for,
    };
    use enya_protocol::command_map::nexg2::Nexg2CommandMap;

    #[test]
    fn read_without_a_command_is_omitted() {
        let store =
            ProfileStore::from_toml(include_str!("../../../docs/protocols/models.toml")).unwrap();
        let mut profile = store.get(&ProfileId("nexg2/0".into())).unwrap().clone();
        profile.capabilities = vec![Capability {
            id: CapabilityId("device.bogus".into()),
            kind: CapabilityKind::Readout {
                format: ReadoutFormat::Text,
            },
            label_key: "capability.device.bogus".into(),
            binding: CapabilityBinding::Readout {
                state_path: StatePath("bogus.path".into()),
            },
            visible_when: VisibleWhen::Always,
            read_only: true,
            safety: SafetyLevel::Safe,
            default: None,
        }];
        let map =
            Nexg2CommandMap::from_toml(include_str!("../../../docs/protocols/nexg2/commands.toml"))
                .unwrap();
        assert!(build_capability_views(&profile, &map).is_empty());
    }

    #[test]
    fn unverified_readout_is_omitted() {
        let store =
            ProfileStore::from_toml(include_str!("../../../docs/protocols/models.toml")).unwrap();
        let mut profile = store.get(&ProfileId("nexg2/0".into())).unwrap().clone();
        profile.capabilities = vec![Capability {
            id: CapabilityId("device.battery".into()),
            kind: CapabilityKind::Readout {
                format: ReadoutFormat::Integer,
            },
            label_key: "capability.device.battery".into(),
            binding: CapabilityBinding::Readout {
                state_path: StatePath("global.battery".into()),
            },
            visible_when: VisibleWhen::Always,
            read_only: true,
            safety: SafetyLevel::Safe,
            default: None,
        }];
        let table = r#"
[[commands]]
id = "get_global_settings"
request_opcode = 0x1021
response_opcode = 0x2021
request = []
safety = "safe"
idempotent = true
event = "global_settings"
verified = false

[commands.request_layout]
params = []

[commands.response]
kind = "fields"
fields = [
  { name = "master_volume", offset = 0, len = 1, encoding = "u8" },
  { name = "screen_light", offset = 1, len = 1, encoding = "u8" },
  { name = "auto_close_time", offset = 2, len = 1, encoding = "u8" },
  { name = "language", offset = 3, len = 1, encoding = "u8" },
  { name = "tuner_sound", offset = 4, len = 1, encoding = "u8" },
  { name = "battery", offset = 5, len = 1, encoding = "u8" },
]
"#;
        let map = Nexg2CommandMap::from_toml(table).unwrap();
        assert!(build_capability_views(&profile, &map).is_empty());
    }

    #[test]
    fn missing_write_command_reports_command_missing() {
        let store =
            ProfileStore::from_toml(include_str!("../../../docs/protocols/models.toml")).unwrap();
        let profile = store.get(&ProfileId("nexg2/0".into())).unwrap().clone();
        let table = r#"
[[commands]]
id = "get_sound_console"
request_opcode = 0x1020
response_opcode = 0x2020
request = []
safety = "safe"
idempotent = true
event = "sound_console"
verified = false

[commands.request_layout]
params = []

[commands.response]
kind = "fields"
fields = [
  { name = "switch", offset = 0, len = 1, encoding = "u8" },
  { name = "kind", offset = 1, len = 1, encoding = "u8" },
  { name = "gt_in", offset = 2, len = 2, encoding = "u16_be" },
]
"#;
        let map = Nexg2CommandMap::from_toml(table).unwrap();
        let views = build_capability_views(&profile, &map);
        let line_out = views
            .iter()
            .find(|v| v.capability.id.0 == "mixer.line_out")
            .unwrap();
        let set = line_out.actions.set.as_ref().unwrap();
        assert_eq!(set.command, None);
        assert!(!set.effect_verified);
    }

    #[test]
    fn unverified_effect_is_reported() {
        let store =
            ProfileStore::from_toml(include_str!("../../../docs/protocols/models.toml")).unwrap();
        let profile = store.get(&ProfileId("nexg2/0".into())).unwrap().clone();
        let table = r#"
[[commands]]
id = "get_sound_console"
request_opcode = 0x1020
response_opcode = 0x2020
request = []
safety = "safe"
idempotent = true
event = "sound_console"
verified = false

[commands.request_layout]
params = []

[commands.response]
kind = "fields"
fields = [
  { name = "switch", offset = 0, len = 1, encoding = "u8" },
  { name = "kind", offset = 1, len = 1, encoding = "u8" },
  { name = "gt_in", offset = 2, len = 2, encoding = "u16_be" },
]

[[commands]]
id = "set_sound_console"
request_opcode = 0x0020
response_opcode = 0x2020
request = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
safety = "state_changing"
idempotent = true
event = "sound_console"
verified = false
effect_verified = false
switch_policy = "preserve"

[commands.request_layout]
params = [
  { name = "switch", offset = 0, len = 1 },
  { name = "kind", offset = 1, len = 1 },
  { name = "gt_in", offset = 2, len = 2 },
  { name = "line_out", offset = 4, len = 2 },
  { name = "line_in", offset = 6, len = 2 },
  { name = "otg", offset = 8, len = 2 },
  { name = "mic", offset = 10, len = 2 },
  { name = "hp", offset = 12, len = 2 },
  { name = "bt", offset = 14, len = 2 },
  { name = "gt", offset = 16, len = 2 },
]

[commands.response]
kind = "fields"
fields = [
  { name = "switch", offset = 0, len = 1, encoding = "u8" },
  { name = "kind", offset = 1, len = 1, encoding = "u8" },
  { name = "gt_in", offset = 2, len = 2, encoding = "u16_be" },
]
"#;
        let map = Nexg2CommandMap::from_toml(table).unwrap();
        let views = build_capability_views(&profile, &map);
        let line_out = views
            .iter()
            .find(|v| v.capability.id.0 == "mixer.line_out")
            .unwrap();
        assert!(!line_out.actions.set.as_ref().unwrap().effect_verified);
    }

    fn stage3_views() -> Vec<CapabilityView> {
        let config = ServiceConfig::embedded();
        let map = Nexg2CommandMap::from_toml(config.command_map_toml).unwrap();
        let profiles = ProfileStore::from_toml(config.profiles_toml).unwrap();
        let profile = profiles.get(&ProfileId("nexg2/0".into())).unwrap();
        build_capability_views(profile, &map)
    }

    #[test]
    fn tone_controls_have_set_actions_and_ranges() {
        let views = stage3_views();
        let dist = views
            .iter()
            .find(|v| v.capability.id.0 == "tone.effects.dist.gain")
            .unwrap();
        assert!(!dist.capability.read_only);
        assert_eq!(dist.capability.safety, SafetyLevel::StateChanging);
        assert!(dist.actions.set.is_some());
        let eq = views
            .iter()
            .find(|v| v.capability.id.0 == "tone.eq.guitar.band0")
            .unwrap();
        assert!(matches!(
            &eq.capability.kind,
            CapabilityKind::Slider {
                min: 0,
                max: 24,
                ..
            }
        ));
        let delay_type = views
            .iter()
            .find(|v| v.capability.id.0 == "tone.effects.delay.type")
            .unwrap();
        assert!(
            matches!(&delay_type.capability.kind, CapabilityKind::Enum { options } if options.len() == 2)
        );
        assert!(delay_type.actions.set.is_some());
    }

    #[test]
    fn every_manifest_path_has_a_read_command() {
        let config = ServiceConfig::embedded();
        let map = Nexg2CommandMap::from_toml(config.command_map_toml).unwrap();
        let profiles = ProfileStore::from_toml(config.profiles_toml).unwrap();
        let profile = profiles.get(&ProfileId("nexg2/0".into())).unwrap();
        let views = build_capability_views(profile, &map);
        let tone = views
            .iter()
            .find(|view| view.capability.id.0 == "tone")
            .expect("tone group");
        assert!(
            matches!(tone.capability.binding, CapabilityBinding::Group { .. }),
            "tone is not a group"
        );
        let mut reachable: BTreeSet<&str> = BTreeSet::new();
        let mut stack = vec!["tone"];
        while let Some(id) = stack.pop() {
            let Some(view) = views.iter().find(|view| view.capability.id.0 == id) else {
                continue;
            };
            if let CapabilityBinding::Group { children } = &view.capability.binding {
                for child in children {
                    reachable.insert(child.0.as_str());
                    stack.push(child.0.as_str());
                }
            }
        }
        assert!(
            reachable.contains("tone.effects.dist.gain"),
            "tone is missing tone.effects.dist.gain"
        );
        for view in views {
            for path in &view.required_state_paths {
                let command = command_for_state_path(&path.0)
                    .unwrap_or_else(|| panic!("no read command for {}", path.0));
                assert!(
                    state_paths_for(command).contains(&path.0.as_str()),
                    "{} is missing from {command:?}",
                    path.0
                );
            }
        }
    }

    #[test]
    fn every_manifest_binding_resolves_to_a_command() {
        let config = ServiceConfig::embedded();
        let map = Nexg2CommandMap::from_toml(config.command_map_toml).unwrap();
        let profiles = ProfileStore::from_toml(config.profiles_toml).unwrap();
        let profile = profiles.get(&ProfileId("nexg2/0".into())).unwrap();
        let mut seen = BTreeSet::new();
        for capability in &profile.capabilities {
            assert!(
                seen.insert(capability.id.0.clone()),
                "duplicate {}",
                capability.id.0
            );
            match &capability.binding {
                CapabilityBinding::Scalar {
                    state_path, set, ..
                } => {
                    let command = command_for_state_path(&state_path.0)
                        .unwrap_or_else(|| panic!("no read command for {}", state_path.0));
                    assert!(map.spec(command).is_some());
                    if let Some(set) = set {
                        check_action(&capability.id, set, &map);
                    }
                }
                CapabilityBinding::Readout { state_path } => {
                    let command = command_for_state_path(&state_path.0)
                        .unwrap_or_else(|| panic!("no read command for {}", state_path.0));
                    assert!(map.spec(command).is_some());
                }
                CapabilityBinding::ColorPicker { command, .. } => {
                    assert!(map.spec(*command).is_some());
                }
                // EqBandBinding carries a write param on SetCloneEq, not a read
                // command; the bands are reachable as tone.eq.clone.gainN scalars.
                CapabilityBinding::EqCurve { channels, .. } => {
                    for channel in channels {
                        let command =
                            command_for_state_path(&channel.state_path.0).unwrap_or_else(|| {
                                panic!("no read command for {}", channel.state_path.0)
                            });
                        assert!(map.spec(command).is_some());
                    }
                }
                CapabilityBinding::PresetGrid {
                    select,
                    save,
                    rename,
                    copy,
                    delete,
                } => {
                    for action in [select, save, rename, copy, delete].into_iter().flatten() {
                        check_action(&capability.id, action, &map);
                    }
                }
                CapabilityBinding::Transport {
                    rec,
                    play,
                    stop,
                    undo,
                    clear,
                } => {
                    for action in [rec, play, stop, undo, clear] {
                        check_action(&capability.id, action, &map);
                    }
                }
                CapabilityBinding::DrumGrid {
                    style,
                    tempo,
                    pattern,
                    volume,
                } => {
                    for action in [style, tempo, pattern, volume] {
                        check_action(&capability.id, action, &map);
                    }
                }
                CapabilityBinding::Group { .. } | CapabilityBinding::LevelMeter { .. } => {}
            }
        }
    }

    fn check_action(id: &CapabilityId, action: &ActionBinding, map: &Nexg2CommandMap) {
        if let Some(command) = action.command {
            let spec = map
                .spec(command)
                .unwrap_or_else(|| panic!("no spec for {command:?}"));
            if !spec.effect_verified {
                assert!(
                    id.0.starts_with("tools."),
                    "{} exposes an unverified effect",
                    id.0
                );
            }
        }
    }

    #[test]
    fn clone_eq_band_params_are_reachable() {
        let store =
            ProfileStore::from_toml(include_str!("../../../docs/protocols/models.toml")).unwrap();
        let profile = store.get(&ProfileId("nexg2/0".into())).unwrap();
        for band in 0..20 {
            let id = format!("tone.eq.clone.gain{band}");
            assert!(
                profile
                    .capabilities
                    .iter()
                    .any(|capability| capability.id.0 == id),
                "missing {id}"
            );
        }
    }

    #[test]
    fn global_auto_close_default_is_exposed() {
        let store =
            ProfileStore::from_toml(include_str!("../../../docs/protocols/models.toml")).unwrap();
        let profile = store.get(&ProfileId("nexg2/0".into())).unwrap();
        let map =
            Nexg2CommandMap::from_toml(include_str!("../../../docs/protocols/nexg2/commands.toml"))
                .unwrap();
        let views = build_capability_views(profile, &map);
        let view = views
            .iter()
            .find(|view| view.capability.id.0 == "global.auto_close_time")
            .unwrap();
        assert_eq!(view.capability.default, Some(30));
        let json = serde_json::to_value(&view.capability).unwrap();
        assert_eq!(json["default"], 30);
        let eq = views
            .iter()
            .find(|view| view.capability.id.0 == "tone.eq.guitar.band0")
            .unwrap();
        assert_eq!(eq.capability.default, None);
    }
}
