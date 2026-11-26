use enya_core::{
    Command, CommandId, CommandParams, DeviceIdentity, Event, GlobalSettings, SoundConsoleState,
    ToneNameState, ToneSetState, VersionInfo,
};
use enya_protocol::command_map::nexg2::Nexg2CommandMap;
use enya_protocol::command_map::{CommandMap, CommandMapError, Correlation};
use enya_protocol::frame::RawFrame;
use enya_protocol::plan::ResponseMatcher;

const COMMANDS: &str = include_str!("../../../docs/protocols/nexg2/commands.toml");

fn map() -> Nexg2CommandMap {
    Nexg2CommandMap::from_toml(COMMANDS).unwrap()
}

fn fixed(text: &str, len: usize) -> Vec<u8> {
    let mut out = vec![0u8; len];
    out[..text.len()].copy_from_slice(text.as_bytes());
    out
}

fn raw(opcode: u16, payload: Vec<u8>) -> RawFrame {
    RawFrame {
        opcode,
        payload,
        bytes: Vec::new(),
    }
}

#[test]
fn loads_all_read_specs_with_exact_opcodes() {
    let map = map();
    let expected = [
        (CommandId::GetVersion, 0x0000, 0x2000),
        (CommandId::GetActiveState, 0x1004, 0x2004),
        (CommandId::GetDeviceId, 0x1005, 0x2005),
        (CommandId::GetGlobalSettings, 0x1021, 0x2021),
        (CommandId::GetSoundConsole, 0x1020, 0x2020),
        (CommandId::GetToneSet, 0x1031, 0x2031),
        (CommandId::GetToneName, 0x1032, 0x2032),
    ];
    for (id, request_opcode, response_opcode) in expected {
        let spec = map
            .spec(id)
            .unwrap_or_else(|| panic!("missing spec for {id:?}"));
        assert_eq!(
            spec.request_opcode, request_opcode,
            "request opcode for {id:?}"
        );
        assert_eq!(
            spec.response_opcode, response_opcode,
            "response opcode for {id:?}"
        );
        assert!(
            !spec.verified,
            "read spec for {id:?} is not capture-verified yet"
        );
        assert!(
            map.fixture(id).is_none(),
            "unverified spec for {id:?} has no fixture"
        );
    }
}

#[test]
fn encodes_tone_name_query() {
    let map = map();
    let frames = map
        .encode(&Command {
            id: CommandId::GetToneName,
            params: CommandParams::ToneName { bank: 0, preset: 2 },
        })
        .unwrap();
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].opcode, 0x1032);
    assert_eq!(frames[0].payload, vec![0x01, 0x00, 0x02]);
}

#[test]
fn decodes_version_response() {
    let map = map();
    let mut payload = fixed("NEXG SE", 32);
    payload.extend(fixed("1.0.0", 7));
    payload.extend(fixed("2.0.0", 7));
    payload.extend(fixed("3.0.0", 7));
    payload.extend(fixed("00", 2));
    let events = map
        .decode(CommandId::GetVersion, &raw(0x2000, payload))
        .unwrap();
    assert_eq!(
        events,
        vec![Event::VersionInfo(VersionInfo {
            device_name: "NEXG SE".into(),
            boot_version: "1.0.0".into(),
            app_version: "2.0.0".into(),
            device_version: "3.0.0".into(),
            run_mode: "00".into(),
        })]
    );
}

#[test]
fn decodes_battery_from_global_settings() {
    let map = map();
    let events = map
        .decode(
            CommandId::GetGlobalSettings,
            &raw(0x2021, vec![50, 80, 30, 1, 0, 87]),
        )
        .unwrap();
    assert_eq!(
        events,
        vec![Event::GlobalSettings(GlobalSettings {
            master_volume: 50,
            screen_light: 80,
            auto_close_time: 30,
            language: 1,
            tuner_sound: 0,
            battery: 87,
        })]
    );
}

#[test]
fn decodes_device_identity() {
    let map = map();
    let events = map
        .decode(
            CommandId::GetDeviceId,
            &raw(
                0x2005,
                vec![2, 0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77],
            ),
        )
        .unwrap();
    assert_eq!(
        events,
        vec![Event::DeviceIdentity(DeviceIdentity {
            device_level: 2,
            device_id: "0011223344556677".into(),
        })]
    );
}

#[test]
fn decodes_sound_console() {
    let map = map();
    let events = map
        .decode(
            CommandId::GetSoundConsole,
            &raw(0x2020, vec![1, 2, 0x01, 0xF4]),
        )
        .unwrap();
    assert_eq!(
        events,
        vec![Event::SoundConsole(SoundConsoleState {
            switch: 1,
            kind: 2,
            gt_in: 500,
            channels: None,
        })]
    );
}

#[test]
fn decodes_tone_set() {
    let map = map();
    let events = map
        .decode(CommandId::GetToneSet, &raw(0x2031, vec![3, 1, 2, 3, 4]))
        .unwrap();
    assert_eq!(
        events,
        vec![Event::ToneSet(ToneSetState {
            bank: 3,
            presets: [1, 2, 3, 4],
        })]
    );
}

#[test]
fn decodes_tone_name() {
    let map = map();
    let mut payload = vec![0x01, 3, 4];
    payload.extend(fixed("Clean", 16));
    let events = map
        .decode(CommandId::GetToneName, &raw(0x2032, payload))
        .unwrap();
    assert_eq!(
        events,
        vec![Event::ToneName(ToneNameState {
            bank: 3,
            preset: 4,
            name: "Clean".into(),
        })]
    );
}

#[test]
fn loads_write_specs_with_exact_opcodes() {
    let map = map();
    for (id, request_opcode, response_opcode) in [
        (CommandId::SetToneSet, 0x0031, 0x2031),
        (CommandId::SaveToneName, 0x0032, 0x2032),
    ] {
        let spec = map
            .spec(id)
            .unwrap_or_else(|| panic!("missing spec for {id:?}"));
        assert_eq!(spec.request_opcode, request_opcode);
        assert_eq!(spec.response_opcode, response_opcode);
        assert!(spec.verified, "write spec for {id:?} is hardware-verified");
        assert!(
            map.fixture(id).is_some(),
            "verified spec for {id:?} has a fixture"
        );
    }
}

#[test]
fn encodes_tone_set_write() {
    let frames = map()
        .encode(&Command {
            id: CommandId::SetToneSet,
            params: CommandParams::ToneSet {
                bank: 0,
                presets: [0, 0, 2, 0],
            },
        })
        .unwrap();
    assert_eq!(frames[0].opcode, 0x0031);
    assert_eq!(frames[0].payload, vec![0, 0, 0, 2, 0]);
}

#[test]
fn encodes_tone_name_write() {
    let frames = map()
        .encode(&Command {
            id: CommandId::SaveToneName,
            params: CommandParams::SaveToneName {
                bank: 0,
                preset: 0,
                name: "Dread".into(),
            },
        })
        .unwrap();
    let mut expected = vec![0, 0, 0];
    expected.extend(fixed("Dread", 16));
    assert_eq!(frames[0].opcode, 0x0032);
    assert_eq!(frames[0].payload, expected);
}

#[test]
fn synthetic_write_table_encodes_and_matches_fixture() {
    let table = r#"
[[commands]]
id = "set_sound_console"
request_opcode = 0x0019
response_opcode = 0x2020
request = [0, 0, 0, 0]
verified = true
safety = "state_changing"
idempotent = true
event = "sound_console"

[commands.request_layout]
params = [
  { name = "switch", offset = 0, len = 1 },
  { name = "kind", offset = 1, len = 1 },
  { name = "gt_in", offset = 2, len = 2 },
]

[commands.response]
kind = "fields"
fields = [
  { name = "switch", offset = 0, len = 1, encoding = "u8" },
  { name = "kind", offset = 1, len = 1, encoding = "u8" },
  { name = "gt_in", offset = 2, len = 2, encoding = "u16_be" },
]

[commands.fixture]
request = "010201F4"
response = "010201F4"
"#;
    let map = Nexg2CommandMap::from_toml(table).unwrap();
    let command = Command {
        id: CommandId::SetSoundConsole,
        params: CommandParams::SoundConsole {
            switch: 1,
            kind: 2,
            gt_in: 500,
            channels: None,
        },
    };
    let frames = map.encode(&command).unwrap();
    assert_eq!(frames[0].payload, vec![1, 2, 0x01, 0xF4]);
    assert_eq!(
        frames[0].payload,
        map.fixture(CommandId::SetSoundConsole).unwrap().request
    );
    let events = map
        .decode(
            CommandId::SetSoundConsole,
            &raw(0x2020, vec![1, 2, 0x01, 0xF4]),
        )
        .unwrap();
    assert_eq!(events.len(), 1);
}

#[test]
fn correlate_matches_response_opcode_not_request_opcode() {
    let map = map();
    let matcher = map.matcher_for(CommandId::GetActiveState).unwrap();
    assert_eq!(matcher, ResponseMatcher::Opcode(0x2004));
    assert_eq!(
        map.correlate(&matcher, &raw(0x2004, vec![1])),
        Correlation::Match
    );
    assert_eq!(
        map.correlate(&matcher, &raw(0x1004, vec![1])),
        Correlation::Unknown
    );
}

#[test]
fn rejects_verified_command_without_fixture() {
    let table = r#"
[[commands]]
id = "get_version"
request_opcode = 0x0000
response_opcode = 0x2000
request = []
verified = true
safety = "safe"
idempotent = true
event = "version_info"

[commands.response]
kind = "fields"
fields = []
"#;
    assert!(matches!(
        Nexg2CommandMap::from_toml(table),
        Err(CommandMapError::MissingFixture(CommandId::GetVersion))
    ));
}

#[test]
fn rejects_zero_opcode() {
    let table = r#"
[[commands]]
id = "get_active_state"
request_opcode = 0
response_opcode = 0x2004
request = []
safety = "safe"
idempotent = true
event = "active_state"

[commands.response]
kind = "fields"
fields = [{ name = "active_state", offset = 0, len = 1, encoding = "u8" }]
"#;
    assert!(matches!(
        Nexg2CommandMap::from_toml(table),
        Err(CommandMapError::ZeroOpcode(CommandId::GetActiveState))
    ));
}

#[test]
fn accepts_zero_request_opcode_only_for_version() {
    let map = map();
    let spec = map.spec(CommandId::GetVersion).unwrap();
    assert_eq!(spec.request_opcode, 0x0000);
}

#[test]
fn rejects_zero_response_opcode() {
    let table = r#"
[[commands]]
id = "get_active_state"
request_opcode = 0x1004
response_opcode = 0
request = []
safety = "safe"
idempotent = true
event = "active_state"

[commands.response]
kind = "fields"
fields = [{ name = "active_state", offset = 0, len = 1, encoding = "u8" }]
"#;
    assert!(matches!(
        Nexg2CommandMap::from_toml(table),
        Err(CommandMapError::ZeroOpcode(CommandId::GetActiveState))
    ));
}

#[test]
fn rejects_duplicate_command_id() {
    let one = r#"
[[commands]]
id = "get_active_state"
request_opcode = 0x1004
response_opcode = 0x2004
request = []
safety = "safe"
idempotent = true
event = "active_state"

[commands.response]
kind = "fields"
fields = [{ name = "active_state", offset = 0, len = 1, encoding = "u8" }]
"#;
    let input = format!("{one}{one}");
    assert!(matches!(
        Nexg2CommandMap::from_toml(&input),
        Err(CommandMapError::DuplicateCommand(CommandId::GetActiveState))
    ));
}
