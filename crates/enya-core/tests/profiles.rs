use enya_core::{
    BindingError, CapabilityBinding, CommandId, EnyaGuitarDeviceEnum, Family, ProfileError,
    ProfileId, ProfileOrigin, ProfileStore,
};

const MODELS: &str = include_str!("../../../docs/protocols/models.toml");

fn profile(id: &str, enum_id: &str, variant: Option<u16>, origin: &str) -> String {
    let variant_line = variant
        .map(|v| format!("variant_index = {v}\n"))
        .unwrap_or_default();
    format!(
        r#"
[[profiles]]
profile_id = "{id}"
enum = "{enum_id}"
{variant_line}ble_names = ["Test Device"]
family = "nexg2"
write_uuid = "0000ab0c-0000-1000-8000-00805f9b34fb"
notify_uuid = "0000ab0d-0000-1000-8000-00805f9b34fb"
origin = "{origin}"

[profiles.firmware]
min = "0.0.0"
max = "999.999.999"

[profiles.detection]
names = ["Test Device"]
service_uuids = []
expected_fields = []
"#
    )
}

#[test]
fn loads_nexg_se_profile() {
    let store = ProfileStore::from_toml(MODELS).unwrap();
    let p = store.get(&ProfileId("nexg_se/0".into())).unwrap();
    assert_eq!(p.enum_id, EnyaGuitarDeviceEnum::NexgSe);
    assert_eq!(p.variant_index, Some(0));
    assert_eq!(p.ble_names, vec!["NEXG SE System"]);
    assert_eq!(p.family, Family::Nexg2);
    assert_eq!(
        p.write_uuid.to_string(),
        "0000ab0c-0000-1000-8000-00805f9b34fb"
    );
    assert_eq!(
        p.notify_uuid.to_string(),
        "0000ab0d-0000-1000-8000-00805f9b34fb"
    );
    assert_eq!(p.origin, ProfileOrigin::C3981g);
    assert_eq!(p.detection.probe_command, Some(CommandId::GetVersion));
    assert_eq!(p.chunk_size, 20);
}

#[test]
fn loads_nexg2_profile() {
    let store = ProfileStore::from_toml(MODELS).unwrap();
    let p = store.get(&ProfileId("nexg2/0".into())).unwrap();
    assert_eq!(p.enum_id, EnyaGuitarDeviceEnum::Nexg2);
    assert_eq!(p.variant_index, Some(0));
    assert_eq!(
        p.ble_names,
        vec!["NEXG2 System", "ENYA_Module_BLE", "NEXG II_ble"]
    );
    assert_eq!(p.family, Family::Nexg2);
    assert_eq!(
        p.write_uuid.to_string(),
        "0000ab0c-0000-1000-8000-00805f9b34fb"
    );
    assert_eq!(
        p.notify_uuid.to_string(),
        "0000ab0d-0000-1000-8000-00805f9b34fb"
    );
    assert_eq!(p.origin, ProfileOrigin::C3981g);
    assert_eq!(p.chunk_size, 20);
}

#[test]
fn loads_nexg2n_profiles() {
    let store = ProfileStore::from_toml(MODELS).unwrap();
    let standard = store.get(&ProfileId("nexg2n/0".into())).unwrap();
    assert_eq!(standard.enum_id, EnyaGuitarDeviceEnum::Nexg2n);
    assert_eq!(standard.variant_index, Some(0));
    assert_eq!(standard.ble_names, vec!["NEXG2N System"]);
    assert_eq!(standard.family, Family::Nexg2);

    let lcf = store.get(&ProfileId("nexg2n/1".into())).unwrap();
    assert_eq!(lcf.enum_id, EnyaGuitarDeviceEnum::Nexg2n);
    assert_eq!(lcf.variant_index, Some(1));
    assert_eq!(lcf.ble_names, vec!["NEXG2N_LCF System"]);
    assert_eq!(lcf.family, Family::Nexg2);
}

#[test]
fn finds_profile_by_advertised_name() {
    let store = ProfileStore::from_toml(MODELS).unwrap();
    assert_eq!(
        store
            .find_by_ble_name("NEXG SE System")
            .unwrap()
            .profile_id
            .0,
        "nexg_se/0"
    );
    for name in ["NEXG2 System", "ENYA_Module_BLE", "NEXG II_ble"] {
        assert_eq!(
            store.find_by_ble_name(name).unwrap().profile_id.0,
            "nexg2/0"
        );
    }
    assert_eq!(
        store
            .find_by_ble_name("NEXG2N System")
            .unwrap()
            .profile_id
            .0,
        "nexg2n/0"
    );
    assert_eq!(
        store
            .find_by_ble_name("NEXG2N_LCF System")
            .unwrap()
            .profile_id
            .0,
        "nexg2n/1"
    );
}

#[test]
fn rejects_duplicate_profile_id() {
    let input = format!(
        "{}{}",
        profile("dup/0", "NEXG_SE", Some(0), "c3981g"),
        profile("dup/0", "NEXG2", Some(0), "c3981g")
    );
    let err = ProfileStore::from_toml(&input).unwrap_err();
    assert!(matches!(err, ProfileError::DuplicateProfileId(id) if id == "dup/0"));
}

#[test]
fn rejects_duplicate_enum_variant() {
    let input = format!(
        "{}{}",
        profile("a/0", "NEXG_SE", Some(0), "c3981g"),
        profile("b/0", "NEXG_SE", Some(0), "c3981g")
    );
    let err = ProfileStore::from_toml(&input).unwrap_err();
    assert!(matches!(err, ProfileError::DuplicateEnumVariant(_, 0)));
}

#[test]
fn manual_profile_omits_variant_index() {
    let store = ProfileStore::from_toml(MODELS).unwrap();
    let p = store.get(&ProfileId("x3_pro/sp1s-g".into())).unwrap();
    assert_eq!(p.variant_index, None);
    assert_eq!(p.origin, ProfileOrigin::Manual);
}

#[test]
fn c3981g_origin_requires_variant_index() {
    let input = profile("bad/0", "NEXG_SE", None, "c3981g");
    let err = ProfileStore::from_toml(&input).unwrap_err();
    assert!(matches!(err, ProfileError::MissingVariantIndex(id) if id == "bad/0"));
}

fn group_capability() -> &'static str {
    r#"
[[profiles.capabilities]]
id = "mixer"
label_key = "capability.mixer"
read_only = true
safety = "safe"
visible_when = "always"

[profiles.capabilities.kind]
kind = "group"

[profiles.capabilities.binding]
kind = "group"
children = []
"#
}

#[test]
fn profile_resolves_shared_capability_set() {
    let store = ProfileStore::from_toml(MODELS).unwrap();
    let profile = store.get(&ProfileId("nexg2/0".into())).unwrap();
    assert!(
        profile.hardware_verified,
        "verified by the 2026-11-27 hardware prologue"
    );
    assert!(
        profile
            .capabilities
            .iter()
            .any(|c| c.id.0 == "mixer.line_out")
    );
    assert!(profile.capabilities.iter().any(|c| c.id.0 == "preset.grid"));
}

#[test]
fn profile_has_the_three_groups() {
    let store = ProfileStore::from_toml(MODELS).unwrap();
    let profile = store.get(&ProfileId("nexg2/0".into())).unwrap();
    for (id, count) in [("device", 12), ("settings", 5), ("mixer", 8)] {
        let group = profile.capabilities.iter().find(|c| c.id.0 == id).unwrap();
        match &group.binding {
            CapabilityBinding::Group { children } => assert_eq!(children.len(), count),
            other => panic!("expected group, got {other:?}"),
        }
    }
}

#[test]
fn hardware_verified_defaults_false() {
    let input = profile("new/0", "NEXG2", Some(0), "c3981g");
    let store = ProfileStore::from_toml(&input).unwrap();
    assert!(
        !store
            .get(&ProfileId("new/0".into()))
            .unwrap()
            .hardware_verified
    );
}

#[test]
fn rejects_duplicate_capability() {
    let input = format!(
        "{}{}{}",
        profile("dup_cap/0", "NEXG2", Some(0), "c3981g"),
        group_capability(),
        group_capability()
    );
    let err = ProfileStore::from_toml(&input).unwrap_err();
    assert!(matches!(err, ProfileError::DuplicateCapability(_, id) if id == "mixer"));
}

fn profile_with_capability(capability: &str) -> String {
    format!(
        "{}{}",
        profile("defaults/0", "NEXG2", Some(0), "c3981g"),
        capability
    )
}

fn scalar_capability(
    id: &str,
    kind_block: &str,
    default: Option<i32>,
    read_only: bool,
    action_block: &str,
) -> String {
    let default_line = default
        .map(|value| format!("default = {value}\n"))
        .unwrap_or_default();
    let set_block = if action_block.is_empty() {
        String::new()
    } else {
        format!("\n[profiles.capabilities.binding.set]\n{action_block}\n")
    };
    format!(
        r#"
[[profiles.capabilities]]
id = "{id}"
label_key = "test"
read_only = {read_only}
safety = "state_changing"
visible_when = "always"
{default_line}
[profiles.capabilities.kind]
{kind_block}

[profiles.capabilities.binding]
kind = "scalar"
state_path = "test.value"
param = "value"
{set_block}"#
    )
}

#[test]
fn accepts_toggle_default_one() {
    let input = profile_with_capability(&scalar_capability(
        "test.cap",
        "kind = \"toggle\"",
        Some(1),
        false,
        "command = \"set_guitar_eq\"\nsource = \"ble\"",
    ));
    let store = ProfileStore::from_toml(&input).unwrap();
    let profile = store.get(&ProfileId("defaults/0".into())).unwrap();
    let capability = profile
        .capabilities
        .iter()
        .find(|c| c.id.0 == "test.cap")
        .unwrap();
    assert_eq!(capability.default, Some(1));
}

#[test]
fn rejects_default_on_read_only() {
    let input = profile_with_capability(&scalar_capability(
        "test.cap",
        "kind = \"slider\"\nmin = 0\nmax = 24\nstep = 1",
        Some(12),
        true,
        "command = \"set_guitar_eq\"\nsource = \"ble\"",
    ));
    let err = ProfileStore::from_toml(&input).unwrap_err();
    assert!(matches!(err, ProfileError::InvalidDefault(_, id, _) if id == "test.cap"));
}

#[test]
fn rejects_default_out_of_range() {
    let input = profile_with_capability(&scalar_capability(
        "test.cap",
        "kind = \"slider\"\nmin = 0\nmax = 24\nstep = 1",
        Some(25),
        false,
        "command = \"set_guitar_eq\"\nsource = \"ble\"",
    ));
    let err = ProfileStore::from_toml(&input).unwrap_err();
    assert!(matches!(err, ProfileError::InvalidDefault(_, id, _) if id == "test.cap"));
}

#[test]
fn rejects_default_off_step() {
    let input = profile_with_capability(&scalar_capability(
        "test.cap",
        "kind = \"slider\"\nmin = 0\nmax = 24\nstep = 2",
        Some(11),
        false,
        "command = \"set_guitar_eq\"\nsource = \"ble\"",
    ));
    let err = ProfileStore::from_toml(&input).unwrap_err();
    assert!(matches!(err, ProfileError::InvalidDefault(_, id, _) if id == "test.cap"));
}

#[test]
fn rejects_default_on_toggle_outside_zero_one() {
    let input = profile_with_capability(&scalar_capability(
        "test.cap",
        "kind = \"toggle\"",
        Some(2),
        false,
        "command = \"set_guitar_eq\"\nsource = \"ble\"",
    ));
    let err = ProfileStore::from_toml(&input).unwrap_err();
    assert!(matches!(err, ProfileError::InvalidDefault(_, id, _) if id == "test.cap"));
}

#[test]
fn rejects_default_not_in_enum_options() {
    let input = profile_with_capability(&scalar_capability(
        "test.cap",
        "kind = \"enum\"\noptions = [{ value = \"0\", label_key = \"test.0\" }, { value = \"30\", label_key = \"test.30\" }, { value = \"60\", label_key = \"test.60\" }]",
        Some(45),
        false,
        "command = \"set_guitar_eq\"\nsource = \"ble\"",
    ));
    let err = ProfileStore::from_toml(&input).unwrap_err();
    assert!(matches!(err, ProfileError::InvalidDefault(_, id, _) if id == "test.cap"));
}

#[test]
fn rejects_default_on_non_scalar_binding() {
    let input = profile_with_capability(
        r#"
[[profiles.capabilities]]
id = "test.cap"
label_key = "test"
read_only = false
safety = "state_changing"
visible_when = "always"
default = 0
binding = { kind = "group", children = [] }

[profiles.capabilities.kind]
kind = "group"
"#,
    );
    let err = ProfileStore::from_toml(&input).unwrap_err();
    assert!(matches!(err, ProfileError::InvalidDefault(_, id, _) if id == "test.cap"));
}

#[test]
fn rejects_default_without_set() {
    let input = profile_with_capability(&scalar_capability(
        "test.cap",
        "kind = \"slider\"\nmin = 0\nmax = 24\nstep = 1",
        Some(0),
        false,
        "",
    ));
    let err = ProfileStore::from_toml(&input).unwrap_err();
    assert!(matches!(err, ProfileError::InvalidDefault(_, id, _) if id == "test.cap"));
}

#[test]
fn rejects_default_on_local_action() {
    let input = profile_with_capability(&scalar_capability(
        "test.cap",
        "kind = \"slider\"\nmin = 0\nmax = 24\nstep = 1",
        Some(0),
        false,
        "source = \"local\"",
    ));
    let err = ProfileStore::from_toml(&input).unwrap_err();
    assert!(matches!(err, ProfileError::InvalidDefault(_, id, _) if id == "test.cap"));
}

#[test]
fn rejects_zero_step_without_panic() {
    let input = profile_with_capability(&scalar_capability(
        "test.cap",
        "kind = \"slider\"\nmin = 0\nmax = 24\nstep = 0",
        Some(0),
        false,
        "command = \"set_guitar_eq\"\nsource = \"ble\"",
    ));
    let err = ProfileStore::from_toml(&input).unwrap_err();
    assert!(matches!(err, ProfileError::InvalidDefault(_, id, _) if id == "test.cap"));
}

#[test]
fn loads_documented_global_defaults() {
    let store = ProfileStore::from_toml(MODELS).unwrap();
    let profile = store.get(&ProfileId("nexg2/0".into())).unwrap();
    let default = |id: &str| {
        profile
            .capabilities
            .iter()
            .find(|c| c.id.0 == id)
            .unwrap()
            .default
    };
    assert_eq!(default("global.screen_light"), Some(60));
    assert_eq!(default("global.auto_close_time"), Some(30));
    assert_eq!(default("global.language"), Some(0));
    assert_eq!(default("global.tuner_sound"), Some(1));
    assert_eq!(default("global.master_volume"), None);
    assert_eq!(default("tone.eq.guitar.band0"), None);
}

#[test]
fn only_four_capabilities_have_defaults() {
    let store = ProfileStore::from_toml(MODELS).unwrap();
    for id in ["nexg_se/0", "nexg2/0", "nexg2n/0", "nexg2n/1"] {
        let profile = store.get(&ProfileId(id.into())).unwrap();
        assert_eq!(
            profile
                .capabilities
                .iter()
                .filter(|c| c.default.is_some())
                .count(),
            4,
            "{id}"
        );
    }
}

#[test]
fn ble_set_without_command_is_binding_error() {
    let input = profile_with_capability(&scalar_capability(
        "test.cap",
        "kind = \"slider\"\nmin = 0\nmax = 24\nstep = 1",
        Some(12),
        false,
        "source = \"ble\"",
    ));
    let err = ProfileStore::from_toml(&input).unwrap_err();
    assert!(matches!(
        err,
        ProfileError::Binding(_, BindingError::BleWithoutCommand)
    ));
}

#[test]
fn local_action_with_command_is_binding_error() {
    let input = profile_with_capability(&scalar_capability(
        "test.cap",
        "kind = \"slider\"\nmin = 0\nmax = 24\nstep = 1",
        Some(12),
        false,
        "command = \"set_guitar_eq\"\nsource = \"local\"",
    ));
    let err = ProfileStore::from_toml(&input).unwrap_err();
    assert!(matches!(
        err,
        ProfileError::Binding(_, BindingError::LocalWithCommand)
    ));
}
