use enya_core::{
    Command, CommandId, CommandParams, DeviceIdentity, Event, GlobalSettings, MixerChannels,
    SoundConsoleModeState, SoundConsoleState, ToneNameState, ToneSetState, VersionInfo,
    WirelessPairState,
};
use enya_protocol::command_map::nexg2::Nexg2CommandMap;
use enya_protocol::command_map::{
    CommandMap, CommandMapError, Correlation, EventMapping, ResponseSpec,
};
use enya_protocol::frame::{EncodeError, Frame, RawFrame};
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

fn hex_payload(input: &str) -> Vec<u8> {
    let compact: String = input.split_whitespace().collect();
    hex::decode(compact).unwrap()
}

fn encode(id: CommandId, params: CommandParams) -> Frame {
    map().encode(&Command { id, params }).unwrap().remove(0)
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
        (CommandId::GetSoundConsoleMode, 0x1019, 0x2019),
        (CommandId::GetToneSet, 0x1031, 0x2031),
        (CommandId::GetToneName, 0x1032, 0x2032),
        (CommandId::GetResetStatus, 0x1029, 0x2029),
        (CommandId::GetWirelessPair, 0x1024, 0x2024),
        (CommandId::GetGuitarEq, 0x1011, 0x2011),
        (CommandId::GetComp, 0x1012, 0x2012),
        (CommandId::GetDist, 0x1013, 0x2013),
        (CommandId::GetOctave, 0x1014, 0x2014),
        (CommandId::GetFx, 0x1015, 0x2015),
        (CommandId::GetDry, 0x1016, 0x2016),
        (CommandId::GetDelay, 0x1017, 0x2017),
        (CommandId::GetReverb, 0x1018, 0x2018),
        (CommandId::GetCloneEq, 0x101A, 0x201A),
        (CommandId::GetLamp, 0x1022, 0x2022),
        (CommandId::GetVoiceReverb, 0x1025, 0x2025),
        (CommandId::GetVoiceEq, 0x1026, 0x2026),
        (CommandId::GetBtEq, 0x1027, 0x2027),
        (CommandId::GetTools, 0x1028, 0x2028),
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
    }

    for id in [
        CommandId::GetVersion,
        CommandId::GetActiveState,
        CommandId::GetDeviceId,
        CommandId::GetGlobalSettings,
        CommandId::GetSoundConsole,
        CommandId::GetSoundConsoleMode,
        CommandId::GetToneSet,
        CommandId::GetToneName,
        CommandId::GetResetStatus,
        CommandId::GetWirelessPair,
        CommandId::GetGuitarEq,
        CommandId::GetComp,
        CommandId::GetDist,
        CommandId::GetOctave,
        CommandId::GetFx,
        CommandId::GetDry,
        CommandId::GetDelay,
        CommandId::GetReverb,
        CommandId::GetCloneEq,
        CommandId::GetLamp,
        CommandId::GetVoiceReverb,
        CommandId::GetVoiceEq,
        CommandId::GetBtEq,
        CommandId::GetTools,
    ] {
        let spec = map.spec(id).unwrap();
        assert!(spec.verified, "read spec for {id:?} has evidence");
        assert!(
            map.fixture(id).is_some(),
            "verified spec for {id:?} has a fixture"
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
fn decodes_short_sound_console() {
    let events = map()
        .decode(CommandId::GetSoundConsole, &raw(0x2020, vec![1, 2, 0, 3]))
        .unwrap();
    assert_eq!(
        events,
        vec![Event::SoundConsole(SoundConsoleState {
            switch: 1,
            kind: 2,
            gt_in: 3,
            channels: None,
        })]
    );
}

#[test]
fn decodes_full_sound_console() {
    let payload = vec![1, 2, 0, 3, 0, 50, 0, 60, 0, 70, 0, 80, 0, 90, 0, 40, 0, 30];
    let events = map()
        .decode(CommandId::GetSoundConsole, &raw(0x2020, payload))
        .unwrap();
    assert_eq!(
        events,
        vec![Event::SoundConsole(SoundConsoleState {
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
        })]
    );
}

#[test]
fn rejects_malformed_sound_console_lengths() {
    for payload in [vec![1, 2, 0], vec![1, 2, 0, 3, 0], vec![0; 19]] {
        assert!(
            map()
                .decode(CommandId::GetSoundConsole, &raw(0x2020, payload))
                .is_err()
        );
    }
}

#[test]
fn decodes_sound_console_mode() {
    let events = map()
        .decode(
            CommandId::GetSoundConsoleMode,
            &raw(0x2019, vec![1, 0, 0, 90]),
        )
        .unwrap();
    assert_eq!(
        events,
        vec![Event::SoundConsoleMode(SoundConsoleModeState {
            switch: 1,
            kind: 0,
            volume: 90,
        })]
    );
}

#[test]
fn encodes_sound_console_mode() {
    let frames = map()
        .encode(&Command {
            id: CommandId::SetSoundConsoleMode,
            params: CommandParams::SoundConsoleMode {
                switch: 1,
                kind: 0,
                volume: 90,
            },
        })
        .unwrap();
    assert_eq!(frames[0].opcode, 0x0019);
    assert_eq!(frames[0].payload, vec![1, 0, 0, 90]);
}

#[test]
fn sound_console_mode_read_matches_the_hardware_fixture() {
    let map = map();
    let fixture = map.fixture(CommandId::GetSoundConsoleMode).unwrap();
    assert_eq!(fixture.response, vec![1, 0, 0, 90]);
    assert_eq!(
        map.decode(
            CommandId::GetSoundConsoleMode,
            &raw(0x2019, fixture.response.clone())
        )
        .unwrap()
        .len(),
        1
    );
}

#[test]
fn encodes_full_sound_console() {
    let frames = map()
        .encode(&Command {
            id: CommandId::SetSoundConsole,
            params: CommandParams::SoundConsole {
                switch: 1,
                kind: 0,
                gt_in: 0,
                channels: Some(MixerChannels {
                    line_out: 50,
                    line_in: 60,
                    otg: 70,
                    mic: 80,
                    hp: 90,
                    bt: 40,
                    gt: 30,
                }),
            },
        })
        .unwrap();
    assert_eq!(frames[0].opcode, 0x0020);
    assert_eq!(
        frames[0].payload,
        vec![1, 0, 0, 0, 0, 50, 0, 60, 0, 70, 0, 80, 0, 90, 0, 40, 0, 30]
    );
}

#[test]
fn rejects_missing_channels_for_sound_console() {
    let result = map().encode(&Command {
        id: CommandId::SetSoundConsole,
        params: CommandParams::SoundConsole {
            switch: 1,
            kind: 0,
            gt_in: 0,
            channels: None,
        },
    });
    assert!(matches!(result, Err(EncodeError::ParamsMismatch)));
}

#[test]
fn decodes_reset_status_and_wireless_pair() {
    assert_eq!(
        map()
            .decode(CommandId::GetResetStatus, &raw(0x2029, vec![1]))
            .unwrap(),
        vec![Event::ResetStatus(1)]
    );
    assert_eq!(
        map()
            .decode(CommandId::GetWirelessPair, &raw(0x2024, vec![2, 0]))
            .unwrap(),
        vec![Event::WirelessPair(WirelessPairState {
            fs_status: 2,
            mic_status: 0,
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
fn encodes_tone_mode_from_a_synthetic_write_table() {
    let table = r#"
[[commands]]
id = "set_tone_mode"
request_opcode = 0x0023
response_opcode = 0
request = [0, 0]
safety = "state_changing"
idempotent = true
event = "none"

[commands.request_layout]
params = [{ name = "mode", offset = 0, len = 1 }]

[commands.response]
kind = "none"
"#;
    let map = Nexg2CommandMap::from_toml(table).unwrap();
    let frames = map
        .encode(&Command {
            id: CommandId::SetToneMode,
            params: CommandParams::ToneMode { mode: 5 },
        })
        .unwrap();
    assert_eq!(frames[0].opcode, 0x0023);
    assert_eq!(frames[0].payload, vec![5, 0]);
    assert_eq!(map.matcher_for(CommandId::SetToneMode), None);
}

#[test]
fn rejects_zero_response_opcode_for_read_commands() {
    let table = r#"
[[commands]]
id = "set_tone_mode"
request_opcode = 0x0023
response_opcode = 0
request = [0, 0]
safety = "state_changing"
idempotent = true
event = "none"

[commands.request_layout]
params = [{ name = "mode", offset = 0, len = 1 }]

[commands.response]
kind = "none"
"#;
    assert!(Nexg2CommandMap::from_toml(table).is_ok());
    assert!(matches!(
        Nexg2CommandMap::from_toml(&table.replace("set_tone_mode", "get_active_state")),
        Err(CommandMapError::ZeroOpcode(CommandId::GetActiveState))
    ));

    let silent_mixer = r#"
[[commands]]
id = "set_sound_console"
request_opcode = 0x0020
response_opcode = 0
request = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
safety = "state_changing"
idempotent = true
event = "none"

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
kind = "none"
"#;
    let silent_map = Nexg2CommandMap::from_toml(silent_mixer).unwrap();
    assert_eq!(silent_map.matcher_for(CommandId::SetSoundConsole), None);
}

#[test]
fn set_active_state_effect_verified_but_frame_unverified() {
    let map = map();
    let spec = map.spec(CommandId::SetActiveState).unwrap();
    assert!(spec.effect_verified);
    assert!(!spec.verified);
}

#[test]
fn synthetic_write_table_encodes_and_matches_fixture() {
    let table = r#"
[[commands]]
id = "set_sound_console"
request_opcode = 0x0019
response_opcode = 0x2020
request = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
verified = true
safety = "state_changing"
idempotent = true
event = "sound_console"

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

[commands.fixture]
request = "010200000032003C00460050005A0028001E"
response = "010201F4"
"#;
    let map = Nexg2CommandMap::from_toml(table).unwrap();
    let command = Command {
        id: CommandId::SetSoundConsole,
        params: CommandParams::SoundConsole {
            switch: 1,
            kind: 2,
            gt_in: 0,
            channels: Some(MixerChannels {
                line_out: 50,
                line_in: 60,
                otg: 70,
                mic: 80,
                hp: 90,
                bt: 40,
                gt: 30,
            }),
        },
    };
    let frames = map.encode(&command).unwrap();
    assert_eq!(
        frames[0].payload,
        vec![1, 2, 0, 0, 0, 50, 0, 60, 0, 70, 0, 80, 0, 90, 0, 40, 0, 30]
    );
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

#[test]
fn decodes_guitar_eq_read() {
    let map = map();
    let frame = raw(
        0x2011,
        hex_payload("01 00 000a 000a 000a 000d 0008 000d 000a 000a 0009 0005 003c"),
    );
    let events = map.decode(CommandId::GetGuitarEq, &frame).unwrap();
    assert!(matches!(&events[0], Event::GuitarEq(eq)
        if eq.switch == 1 && eq.kind == 0
        && eq.bands == [10,10,10,13,8,13,10,10,9,5] && eq.level == 60));
}

#[test]
fn decodes_voice_eq_read() {
    let map = map();
    let frame = raw(
        0x2026,
        hex_payload("01 00 0007 000c 000d 000c 000a 0009 000a 0008 0009 000a 003c"),
    );
    let events = map.decode(CommandId::GetVoiceEq, &frame).unwrap();
    assert!(matches!(&events[0], Event::VoiceEq(eq)
        if eq.switch == 1 && eq.kind == 0
        && eq.bands == [7,12,13,12,10,9,10,8,9,10] && eq.level == 60));
}

#[test]
fn decodes_bt_eq_read() {
    let map = map();
    let frame = raw(
        0x2027,
        hex_payload("01 00 000c 000c 000c 000c 000c 000c 000c 000c 000c 000c 003c"),
    );
    let events = map.decode(CommandId::GetBtEq, &frame).unwrap();
    assert!(matches!(&events[0], Event::BtEq(eq)
        if eq.switch == 1 && eq.kind == 0 && eq.bands == [12; 10] && eq.level == 60));
}

#[test]
fn decodes_voice_reverb_read() {
    let map = map();
    let frame = raw(0x2025, hex_payload("01 00 0032"));
    let events = map.decode(CommandId::GetVoiceReverb, &frame).unwrap();
    assert!(matches!(&events[0], Event::VoiceReverb(reverb)
        if reverb.switch == 1 && reverb.kind == 0 && reverb.level == 50));
}

#[test]
fn decodes_comp_read() {
    let map = map();
    let frame = raw(0x2012, hex_payload("00 00 000a 000a 0032 0005 0032"));
    let events = map.decode(CommandId::GetComp, &frame).unwrap();
    assert!(matches!(&events[0], Event::Comp(comp)
        if comp.switch == 0 && comp.attack == 10 && comp.release == 10
        && comp.level == 50 && comp.ratio == 5 && comp.threshold == 50));
}

#[test]
fn decodes_dist_read() {
    let map = map();
    let frame = raw(0x2013, hex_payload("00 00 000a 001e 0032 0064"));
    let events = map.decode(CommandId::GetDist, &frame).unwrap();
    assert!(matches!(&events[0], Event::Dist(dist)
        if dist.switch == 0 && dist.level == 10 && dist.gain == 30
        && dist.tone == 50 && dist.mix == 100));
}

#[test]
fn decodes_octave_read() {
    let map = map();
    let frame = raw(0x2014, hex_payload("00 00 0064 0032"));
    let events = map.decode(CommandId::GetOctave, &frame).unwrap();
    assert!(matches!(&events[0], Event::Octave(octave)
        if octave.switch == 0 && octave.dry == 100 && octave.wet == 50));
}

#[test]
fn decodes_fx_type_zero_from_the_proof() {
    let map = map();
    let frame = raw(0x2015, hex_payload("00 00 0032 003c 000d 004b"));
    let events = map.decode(CommandId::GetFx, &frame).unwrap();
    assert!(matches!(&events[0], Event::Fx(fx)
        if fx.kind == 0 && fx.pre_delay == 50 && fx.level == 60
        && fx.depth == 13 && fx.rate == 75));
}

// Synthetic frame: the proof only captured FX type 0. The slot layout for
// types 1/2 comes from the decompiled app and Task 15 confirms it on hardware.
#[test]
fn decodes_fx_type_one_from_slots_zero_and_one() {
    let map = map();
    let frame = raw(0x2015, hex_payload("01 01 000d 004b 0000 0000"));
    let events = map.decode(CommandId::GetFx, &frame).unwrap();
    assert!(matches!(&events[0], Event::Fx(fx)
        if fx.kind == 1 && fx.depth == 13 && fx.rate == 75
        && fx.pre_delay == 0 && fx.level == 0));
}

// Synthetic frame, same caveat as the type 1 case above.
#[test]
fn decodes_fx_type_three_in_wire_order() {
    let map = map();
    let frame = raw(0x2015, hex_payload("01 03 003c 004b 000d 0028"));
    let events = map.decode(CommandId::GetFx, &frame).unwrap();
    assert!(matches!(&events[0], Event::Fx(fx)
        if fx.range == 60 && fx.rate == 75 && fx.depth == 13 && fx.mix == 40));
}

#[test]
fn decodes_dry_read() {
    let map = map();
    let frame = raw(0x2016, hex_payload("01 00 0064"));
    let events = map.decode(CommandId::GetDry, &frame).unwrap();
    assert!(matches!(&events[0], Event::Dry(dry)
        if dry.switch == 1 && dry.level == 100));
}

#[test]
fn decodes_delay_read() {
    let map = map();
    let frame = raw(0x2017, hex_payload("00 00 01f4 0028 001e"));
    let events = map.decode(CommandId::GetDelay, &frame).unwrap();
    assert!(matches!(&events[0], Event::Delay(delay)
        if delay.switch == 0 && delay.kind == 0 && delay.time == 500
        && delay.feedback == 40 && delay.level == 30));
}

#[test]
fn decodes_reverb_read() {
    let map = map();
    let frame = raw(0x2018, hex_payload("01 01 003c 0014 005a 001e 003c"));
    let events = map.decode(CommandId::GetReverb, &frame).unwrap();
    assert!(matches!(&events[0], Event::Reverb(reverb)
        if reverb.switch == 1 && reverb.kind == 1 && reverb.decay == 60
        && reverb.pre_delay == 20 && reverb.lp == 90 && reverb.hp == 30
        && reverb.level == 60));
}

#[test]
fn decodes_clone_eq_read() {
    let map = map();
    let frame = raw(
        0x201A,
        hex_payload(
            "00 00 \
             001f 002c 003f 0058 007d 00b4 00fa 0163 01f4 02c6 \
             03e8 0578 07d0 0af0 0fa0 15e0 1f40 2c24 3e80 55f0 \
             000c 000c 000c 000b 000b 000b 000a 000d 000d 000e \
             000d 000c 000c 000a 000d 000b 000a 0009 000b 000b",
        ),
    );
    let events = map.decode(CommandId::GetCloneEq, &frame).unwrap();
    assert!(matches!(&events[0], Event::CloneEq(eq)
        if eq.switch == 0 && eq.kind == 0
        && eq.freqs == [31,44,63,88,125,180,250,355,500,710,
                        1000,1400,2000,2800,4000,5600,8000,11300,16000,22000]
        && eq.gains == [12,12,12,11,11,11,10,13,13,14,
                        13,12,12,10,13,11,10,9,11,11]));
}

#[test]
fn decodes_lamp_read() {
    let map = map();
    let frame = raw(0x2022, hex_payload("00 ff 4c 6c"));
    let events = map.decode(CommandId::GetLamp, &frame).unwrap();
    assert!(matches!(&events[0], Event::Lamp(lamp)
        if lamp.mode == 0 && lamp.red == 255 && lamp.green == 76 && lamp.blue == 108));
}

#[test]
fn decodes_tools_read_as_wire_bpm() {
    let map = map();
    let frame = raw(0x2028, hex_payload("01 01 00 50 0c 0e 00 00"));
    let events = map.decode(CommandId::GetTools, &frame).unwrap();
    assert!(matches!(&events[0], Event::Tools(tools)
        if tools.bpm == 80 && tools.drum_style == 0 && tools.ft_status == 0
        && tools.drum_follow == 1 && tools.drum_switch == 1
        && tools.loop_volume == 12 && tools.drum_volume == 14));
}

#[test]
fn decodes_tools_bpm_at_both_wire_ends() {
    let map = map();
    for wire in [0u8, 220] {
        let frame = raw(0x2028, vec![1, 1, 0, wire, 12, 14, 0, 0]);
        let events = map.decode(CommandId::GetTools, &frame).unwrap();
        assert!(
            matches!(&events[0], Event::Tools(tools) if tools.bpm == wire),
            "wire bpm {wire}"
        );
    }
}

#[test]
fn rejects_truncated_stage3_payloads() {
    let map = map();
    let cases = [
        (CommandId::GetGuitarEq, 0x2011, vec![0u8; 23]),
        (CommandId::GetFx, 0x2015, vec![0u8; 9]),
        (CommandId::GetCloneEq, 0x201A, vec![0u8; 81]),
        (CommandId::GetLamp, 0x2022, vec![0u8; 3]),
        (CommandId::GetTools, 0x2028, vec![0u8; 7]),
    ];
    for (id, opcode, payload) in cases {
        assert!(
            map.decode(id, &raw(opcode, payload)).is_err(),
            "short payload for {id:?}"
        );
    }
}

#[test]
fn rejects_unknown_fx_type() {
    let map = map();
    let frame = raw(0x2015, hex_payload("01 04 000d 004b 0000 0000"));
    assert!(map.decode(CommandId::GetFx, &frame).is_err());
}

#[test]
fn stage3_read_fixtures_match_the_proof_frames() {
    let map = map();
    let expected = [
        (
            CommandId::GetGuitarEq,
            "0100000a000a000a000d0008000d000a000a00090005003c",
        ),
        (CommandId::GetComp, "0000000a000a003200050032"),
        (CommandId::GetDist, "0000000a001e00320064"),
        (CommandId::GetOctave, "000000640032"),
        (CommandId::GetFx, "00000032003c000d004b"),
        (CommandId::GetDry, "01000064"),
        (CommandId::GetDelay, "000001f40028001e"),
        (CommandId::GetReverb, "0101003c0014005a001e003c"),
        (
            CommandId::GetCloneEq,
            "0000001f002c003f0058007d00b400fa016301f402c603e8057807d00af00fa015e01f402c243e8055f0000c000c000c000b000b000b000a000d000d000e000d000c000c000a000d000b000a0009000b000b",
        ),
        (CommandId::GetLamp, "00ff4c6c"),
        (CommandId::GetVoiceReverb, "01000032"),
        (
            CommandId::GetVoiceEq,
            "01000007000c000d000c000a0009000a00080009000a003c",
        ),
        (
            CommandId::GetBtEq,
            "0100000c000c000c000c000c000c000c000c000c000c003c",
        ),
        (CommandId::GetTools, "010100500c0e0000"),
    ];
    for (id, response) in expected {
        let fixture = map
            .fixture(id)
            .unwrap_or_else(|| panic!("missing fixture for {id:?}"));
        assert_eq!(fixture.request, Vec::<u8>::new(), "request for {id:?}");
        assert_eq!(
            hex::encode(&fixture.response),
            response,
            "response for {id:?}"
        );
        assert_eq!(
            map.decode(
                id,
                &raw(
                    map.spec(id).unwrap().response_opcode,
                    fixture.response.clone()
                )
            )
            .unwrap()
            .len(),
            1,
            "fixture decodes for {id:?}"
        );
    }
}

#[test]
fn encodes_guitar_eq_as_exactly_twenty_four_bytes() {
    let frame = encode(
        CommandId::SetGuitarEq,
        CommandParams::Eq {
            switch: 1,
            kind: 0,
            bands: [12; 10],
            level: 60,
        },
    );
    assert_eq!(frame.opcode, 0x0011);
    assert_eq!(frame.payload.len(), 24);
    assert_eq!(&frame.payload[..2], &[1, 0]);
    assert_eq!(&frame.payload[2..4], &[0, 12]);
    assert_eq!(&frame.payload[22..24], &[0, 60]);
}

#[test]
fn encodes_voice_eq_with_the_guitar_layout() {
    let frame = encode(
        CommandId::SetVoiceEq,
        CommandParams::Eq {
            switch: 1,
            kind: 0,
            bands: [7, 12, 13, 12, 10, 9, 10, 8, 9, 10],
            level: 60,
        },
    );
    assert_eq!(frame.opcode, 0x0026);
    assert_eq!(
        frame.payload,
        hex_payload("01 00 0007 000c 000d 000c 000a 0009 000a 0008 0009 000a 003c")
    );
}

#[test]
fn encodes_fx_type_one_as_eight_bytes() {
    let frame = encode(
        CommandId::SetFx,
        CommandParams::Fx {
            switch: 1,
            kind: 1,
            pre_delay: None,
            level: None,
            depth: 20,
            rate: 30,
            range: None,
            mix: None,
        },
    );
    assert_eq!(frame.opcode, 0x0015);
    assert_eq!(frame.payload, vec![1, 1, 0, 20, 0, 30, 0, 0]);
}

#[test]
fn encodes_fx_type_two_without_the_type_zero_fields() {
    // Types 1 and 2 use only depth and rate; any pre_delay/level values must
    // not leak into the 8-byte payload.
    let frame = encode(
        CommandId::SetFx,
        CommandParams::Fx {
            switch: 1,
            kind: 2,
            pre_delay: Some(99),
            level: Some(88),
            depth: 20,
            rate: 30,
            range: None,
            mix: None,
        },
    );
    assert_eq!(frame.payload, vec![1, 2, 0, 20, 0, 30, 0, 0]);
}

#[test]
fn encodes_fx_type_zero_as_ten_bytes() {
    let frame = encode(
        CommandId::SetFx,
        CommandParams::Fx {
            switch: 1,
            kind: 0,
            pre_delay: Some(10),
            level: Some(20),
            depth: 30,
            rate: 40,
            range: None,
            mix: None,
        },
    );
    assert_eq!(frame.payload, vec![1, 0, 0, 10, 0, 20, 0, 30, 0, 40]);
}

#[test]
fn encodes_fx_type_three_in_wire_order() {
    let frame = encode(
        CommandId::SetFx,
        CommandParams::Fx {
            switch: 1,
            kind: 3,
            pre_delay: None,
            level: None,
            depth: 20,
            rate: 30,
            range: Some(40),
            mix: Some(50),
        },
    );
    assert_eq!(frame.payload, vec![1, 3, 0, 40, 0, 30, 0, 20, 0, 50]);
}

#[test]
fn rejects_fx_fields_missing_for_the_selected_type() {
    for (kind, pre_delay, level, range, mix) in [
        (0u8, None, Some(20), None, None),
        (0, Some(10), None, None, None),
        (3, None, None, Some(40), None),
        (3, None, None, None, Some(50)),
        (4, None, None, Some(40), Some(50)),
    ] {
        let result = map().encode(&Command {
            id: CommandId::SetFx,
            params: CommandParams::Fx {
                switch: 1,
                kind,
                pre_delay,
                level,
                depth: 20,
                rate: 30,
                range,
                mix,
            },
        });
        assert!(
            matches!(result, Err(EncodeError::ParamsMismatch)),
            "fx kind {kind}"
        );
    }
}

#[test]
fn encodes_clone_eq_as_82_bytes() {
    let frame = encode(
        CommandId::SetCloneEq,
        CommandParams::CloneEq {
            switch: 0,
            kind: 0,
            freqs: [1000; 20],
            gains: [12; 20],
        },
    );
    assert_eq!(frame.opcode, 0x001A);
    assert_eq!(frame.payload.len(), 82);
    assert_eq!(&frame.payload[..2], &[0, 0]);
    assert_eq!(&frame.payload[2..4], &[0x03, 0xE8]);
    assert_eq!(&frame.payload[42..44], &[0, 12]);
    assert_eq!(&frame.payload[80..82], &[0, 12]);
}

#[test]
fn encodes_bt_eq_with_the_same_layout_as_guitar() {
    let frame = encode(
        CommandId::SetBtEq,
        CommandParams::Eq {
            switch: 1,
            kind: 0,
            bands: [12; 10],
            level: 60,
        },
    );
    assert_eq!(frame.opcode, 0x0027);
    assert_eq!(
        frame.payload,
        encode(
            CommandId::SetGuitarEq,
            CommandParams::Eq {
                switch: 1,
                kind: 0,
                bands: [12; 10],
                level: 60,
            },
        )
        .payload
    );
}

#[test]
fn encodes_voice_reverb_as_four_bytes() {
    let frame = encode(
        CommandId::SetVoiceReverb,
        CommandParams::VoiceReverb {
            switch: 1,
            kind: 0,
            level: 50,
        },
    );
    assert_eq!(frame.opcode, 0x0025);
    assert_eq!(frame.payload, vec![1, 0, 0, 50]);
}

#[test]
fn encodes_comp_with_the_reserved_byte() {
    let frame = encode(
        CommandId::SetComp,
        CommandParams::Comp {
            switch: 1,
            attack: 10,
            release: 20,
            level: 30,
            ratio: 40,
            threshold: 50,
        },
    );
    assert_eq!(frame.opcode, 0x0012);
    assert_eq!(frame.payload, hex_payload("01 00 000a 0014 001e 0028 0032"));
}

#[test]
fn encodes_dist_with_the_proven_frame_shape() {
    let frame = encode(
        CommandId::SetDist,
        CommandParams::Dist {
            switch: 1,
            level: 10,
            gain: 40,
            tone: 50,
            mix: 100,
        },
    );
    assert_eq!(frame.opcode, 0x0013);
    assert_eq!(frame.payload, hex_payload("01 00 000a 0028 0032 0064"));
}

#[test]
fn encodes_octave_with_the_reserved_byte() {
    let frame = encode(
        CommandId::SetOctave,
        CommandParams::Octave {
            switch: 1,
            dry: 100,
            wet: 50,
        },
    );
    assert_eq!(frame.opcode, 0x0014);
    assert_eq!(frame.payload, hex_payload("01 00 0064 0032"));
}

#[test]
fn encodes_dry_with_the_reserved_byte() {
    let frame = encode(
        CommandId::SetDry,
        CommandParams::Dry {
            switch: 1,
            level: 100,
        },
    );
    assert_eq!(frame.opcode, 0x0016);
    assert_eq!(frame.payload, hex_payload("01 00 0064"));
}

#[test]
fn encodes_delay_in_wire_order() {
    let frame = encode(
        CommandId::SetDelay,
        CommandParams::Delay {
            switch: 1,
            kind: 1,
            time: 500,
            feedback: 40,
            level: 30,
        },
    );
    assert_eq!(frame.opcode, 0x0017);
    assert_eq!(frame.payload, hex_payload("01 01 01f4 0028 001e"));
}

#[test]
fn encodes_reverb_in_wire_order() {
    let frame = encode(
        CommandId::SetReverb,
        CommandParams::Reverb {
            switch: 1,
            kind: 1,
            decay: 60,
            pre_delay: 20,
            lp: 90,
            hp: 30,
            level: 60,
        },
    );
    assert_eq!(frame.opcode, 0x0018);
    assert_eq!(frame.payload, hex_payload("01 01 003c 0014 005a 001e 003c"));
}

#[test]
fn global_write_keeps_battery_byte_zero() {
    let frame = encode(
        CommandId::SetGlobalSettings,
        CommandParams::GlobalSettings {
            master_volume: 8,
            screen_light: 60,
            auto_close_time: 30,
            language: 0,
            tuner_sound: 1,
        },
    );
    assert_eq!(frame.opcode, 0x0021);
    assert_eq!(frame.payload, vec![8, 60, 30, 0, 1, 0]);
}

#[test]
fn tools_write_uses_wire_bpm_and_zero_board_key() {
    let frame = encode(
        CommandId::SetTools,
        CommandParams::Tools {
            drum_follow: 1,
            drum_switch: 1,
            drum_style: 0,
            bpm: 80,
            loop_volume: 12,
            drum_volume: 14,
            board_key: 0,
        },
    );
    assert_eq!(frame.opcode, 0x0028);
    assert_eq!(frame.payload, vec![1, 1, 0, 80, 12, 14, 0]);
}

#[test]
fn lamp_write_is_four_bytes() {
    let frame = encode(
        CommandId::SetLamp,
        CommandParams::Lamp {
            mode: 1,
            red: 2,
            green: 3,
            blue: 4,
        },
    );
    assert_eq!(frame.opcode, 0x0022);
    assert_eq!(frame.payload, vec![1, 2, 3, 4]);
}

#[test]
fn wireless_pair_encodes_two_bytes() {
    let frame = encode(
        CommandId::SetWirelessPair,
        CommandParams::WirelessPair {
            part_type: 1,
            mode: 0,
        },
    );
    assert_eq!(frame.opcode, 0x0024);
    assert_eq!(frame.payload, vec![1, 0]);
}

#[test]
fn set_dist_matches_its_proof_fixture() {
    let map = map();
    let spec = map.spec(CommandId::SetDist).unwrap();
    assert!(spec.verified);
    assert!(spec.effect_verified);
    let fixture = map.fixture(CommandId::SetDist).unwrap();
    assert_eq!(fixture.request, hex_payload("0000000a002800320064"));
    assert_eq!(fixture.response, hex_payload("0000000a002800320064"));
    let frame = encode(
        CommandId::SetDist,
        CommandParams::Dist {
            switch: 0,
            level: 10,
            gain: 40,
            tone: 50,
            mix: 100,
        },
    );
    assert_eq!(frame.payload, fixture.request);
}

#[test]
fn other_stage3_writes_wait_for_their_proofs() {
    let map = map();
    for id in [CommandId::SetTools, CommandId::SetWirelessPair] {
        let spec = map
            .spec(id)
            .unwrap_or_else(|| panic!("missing spec for {id:?}"));
        assert!(!spec.verified, "verified frame for {id:?}");
        assert!(!spec.effect_verified, "verified effect for {id:?}");
        assert!(
            map.fixture(id).is_none(),
            "unverified spec for {id:?} has no fixture"
        );
    }
}

#[test]
fn every_verified_command_has_a_fixture_and_a_layout() {
    let map = map();
    let mut count = 0;
    for (id, spec) in map.iter() {
        count += 1;
        assert_eq!(spec.verified, map.fixture(id).is_some(), "{id:?}");
        if let Some(fixture) = map.fixture(id) {
            assert_eq!(fixture.request.len(), spec.request.len(), "{id:?}");
            for slot in &spec.request_layout.params {
                assert!(slot.offset + slot.len <= spec.request.len(), "{id:?}");
            }
            match &spec.response {
                ResponseSpec::Fields { fields } => {
                    for field in fields {
                        assert!(field.offset + field.len <= fixture.response.len(), "{id:?}");
                    }
                    if spec.event != EventMapping::None {
                        let raw = RawFrame {
                            opcode: spec.response_opcode,
                            payload: fixture.response.clone(),
                            bytes: fixture.response.clone(),
                        };
                        let events = map.decode(id, &raw).unwrap();
                        assert_eq!(events.len(), 1, "{id:?}");
                    }
                }
                ResponseSpec::Ack => assert_eq!(fixture.response, fixture.request, "{id:?}"),
                ResponseSpec::None => {}
            }
        }
        if spec.request_opcode == 0 {
            assert_eq!(id, CommandId::GetVersion);
        }
        if spec.response_opcode == 0 {
            assert!(matches!(spec.response, ResponseSpec::None), "{id:?}");
        }
    }
    assert_eq!(count, 45);
    assert!(!map.spec(CommandId::SetActiveState).unwrap().verified);
    assert!(map.fixture(CommandId::SetActiveState).is_none());
}

#[test]
fn reserved_bytes_match_the_proofs() {
    let map = map();
    let global = map.fixture(CommandId::SetGlobalSettings).unwrap();
    assert_eq!(global.request[5], 0);
    let save = map.fixture(CommandId::SaveToneName).unwrap();
    assert_eq!(save.request[0], 0);
    assert_eq!(save.response[0], 0);
    let name = map.fixture(CommandId::GetToneName).unwrap();
    assert_eq!(name.request[0], 1);
    assert_eq!(name.response[0], 0);
}

#[test]
fn dead_override_is_rejected() {
    let overrides = "[[commands]]\nid = \"set_tools\"\neffect_verified = false\n";
    assert!(matches!(
        Nexg2CommandMap::from_toml_with_overrides(COMMANDS, overrides),
        Err(CommandMapError::DeadOverride(
            CommandId::SetTools,
            "effect_verified"
        ))
    ));
}

#[test]
fn without_commands_removes_the_spec_and_fixture() {
    let map = Nexg2CommandMap::from_toml(COMMANDS)
        .unwrap()
        .without_commands(&[CommandId::GetDist]);
    assert!(map.spec(CommandId::GetDist).is_none());
    assert!(map.fixture(CommandId::GetDist).is_none());
}

#[test]
fn unknown_override_is_rejected() {
    // set_tone_mode is a valid CommandId that the production manifest does not
    // declare, so parsing succeeds and the lookup fails with UnknownOverride.
    let overrides = "[[commands]]\nid = \"set_tone_mode\"\neffect_verified = true\n";
    assert!(matches!(
        Nexg2CommandMap::from_toml_with_overrides(COMMANDS, overrides),
        Err(CommandMapError::UnknownOverride(CommandId::SetToneMode))
    ));
}

#[test]
fn verified_override_adds_a_fixture() {
    let overrides = "[[commands]]\nid = \"set_active_state\"\nverified = true\n";
    let map = Nexg2CommandMap::from_toml_with_overrides(COMMANDS, overrides).unwrap();
    assert!(map.spec(CommandId::SetActiveState).unwrap().verified);
    assert!(map.fixture(CommandId::SetActiveState).is_some());
}
