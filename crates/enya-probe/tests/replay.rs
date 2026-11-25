use enya_core::Event;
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
