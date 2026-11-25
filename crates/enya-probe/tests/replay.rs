use enya_core::{
    DeviceIdentity, DeviceState, Event, GlobalSettings, SoundConsoleState, ToneNameState,
    ToneSetState, VersionInfo,
};
use enya_probe::run_replay;
use enya_protocol::codec::nexg2::Nexg2Codec;
use enya_protocol::frame::{Frame, FrameCodec};
use std::io::Write;

#[test]
fn replay_decodes_inbound_and_skips_outbound() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("session.jsonl");
    let inbound = Nexg2Codec::default()
        .encode(&Frame {
            opcode: 0x2004,
            payload: vec![1],
        })
        .unwrap();
    let outbound = Nexg2Codec::default()
        .encode(&Frame {
            opcode: 0x1004,
            payload: vec![],
        })
        .unwrap();
    let mut file = std::fs::File::create(&path).unwrap();
    writeln!(
        file,
        "{{\"ts\":\"t0\",\"direction\":\"in\",\"bytes\":\"{}\"}}",
        hex::encode(inbound)
    )
    .unwrap();
    writeln!(
        file,
        "{{\"ts\":\"t1\",\"direction\":\"out\",\"bytes\":\"{}\"}}",
        hex::encode(outbound)
    )
    .unwrap();

    let output = run_replay(&path).unwrap();
    assert_eq!(output.events, vec![Event::ActiveState(1)]);
}

#[test]
fn replay_rejects_unknown_response_opcode() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("session.jsonl");
    let frame = Nexg2Codec::default()
        .encode(&Frame {
            opcode: 0x2999,
            payload: vec![1],
        })
        .unwrap();
    let mut file = std::fs::File::create(&path).unwrap();
    writeln!(
        file,
        "{{\"ts\":\"t0\",\"direction\":\"in\",\"bytes\":\"{}\"}}",
        hex::encode(frame)
    )
    .unwrap();

    assert!(matches!(
        run_replay(&path),
        Err(enya_probe::ProbeError::UnknownResponse(0x2999))
    ));
}

#[test]
fn state_applies_typed_events() {
    let mut state = DeviceState::default();
    state.apply(&Event::VersionInfo(VersionInfo {
        device_name: "NEXG SE".into(),
        boot_version: "1.0.0".into(),
        app_version: "2.0.0".into(),
        device_version: "3.0.0".into(),
        run_mode: "00".into(),
    }));
    state.apply(&Event::ActiveState(1));
    state.apply(&Event::DeviceIdentity(DeviceIdentity {
        device_level: 2,
        device_id: "A1B2C3D4".into(),
    }));
    state.apply(&Event::GlobalSettings(GlobalSettings {
        master_volume: 70,
        screen_light: 60,
        auto_close_time: 30,
        language: 1,
        tuner_sound: 1,
        battery: 87,
    }));
    state.apply(&Event::SoundConsole(SoundConsoleState {
        switch: 1,
        kind: 0,
        gt_in: 500,
    }));
    state.apply(&Event::ToneSet(ToneSetState {
        bank: 3,
        presets: [1, 2, 3, 4],
    }));
    state.apply(&Event::ToneName(ToneNameState {
        bank: 3,
        preset: 0,
        name: "Clean".into(),
    }));

    assert_eq!(state.version.as_ref().unwrap().device_version, "3.0.0");
    assert_eq!(state.active_state, Some(1));
    assert_eq!(state.identity.as_ref().unwrap().device_id, "A1B2C3D4");
    assert_eq!(state.global.as_ref().unwrap().master_volume, 70);
    assert_eq!(state.battery, Some(87));
    assert_eq!(state.sound_console.as_ref().unwrap().gt_in, 500);
    assert_eq!(state.tone_set.as_ref().unwrap().presets, [1, 2, 3, 4]);
    assert_eq!(state.tone_name.as_ref().unwrap().name, "Clean");
}

#[test]
fn replay_updates_battery_from_response_payload() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("session.jsonl");
    let payload = vec![70, 60, 30, 1, 1, 87];
    let bytes = Nexg2Codec::default()
        .encode(&Frame {
            opcode: 0x2021,
            payload,
        })
        .unwrap();
    let mut file = std::fs::File::create(&path).unwrap();
    writeln!(
        file,
        "{{\"ts\":0,\"direction\":\"in\",\"bytes\":\"{}\"}}",
        hex::encode(bytes)
    )
    .unwrap();

    let output = run_replay(&path).unwrap();
    let state = output.into_state();
    assert_eq!(state.battery, Some(87));
    assert_eq!(state.global.as_ref().unwrap().master_volume, 70);
    assert_eq!(state.global.as_ref().unwrap().tuner_sound, 1);
}
