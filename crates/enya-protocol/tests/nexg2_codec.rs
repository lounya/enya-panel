use enya_protocol::codec::nexg2::{MAX_FRAME_LEN, Nexg2Codec};
use enya_protocol::frame::{DecodeError, Frame, FrameCodec};
use proptest::prelude::*;

fn one_frame() -> Vec<u8> {
    vec![0xAA, 0x55, 0x00, 0x03, 0x00, 0x01, 0x02, 0xF9]
}

#[test]
fn encodes_one_frame_with_checksum() {
    let codec = Nexg2Codec::default();
    let frame = Frame {
        opcode: 0x0001,
        payload: vec![0x02],
    };
    let bytes = codec.encode(&frame).unwrap();
    assert_eq!(bytes, one_frame());
}

#[test]
fn decodes_frame_split_across_two_notifications() {
    let mut codec = Nexg2Codec::default();
    let bytes = one_frame();
    assert!(codec.decode(&bytes[..3]).unwrap().is_empty());
    let frames = codec.decode(&bytes[3..]).unwrap();
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].opcode, 0x0001);
    assert_eq!(frames[0].payload, vec![0x02]);
    assert_eq!(frames[0].bytes, bytes);
}

#[test]
fn decodes_two_frames_in_one_notification() {
    let mut codec = Nexg2Codec::default();
    let mut bytes = one_frame();
    bytes.extend_from_slice(&one_frame());
    let frames = codec.decode(&bytes).unwrap();
    assert_eq!(frames.len(), 2);
    assert_eq!(frames[0].bytes, one_frame());
    assert_eq!(frames[1].bytes, one_frame());
}

#[test]
fn rejects_bad_checksum_and_keeps_buffer_usable() {
    let mut codec = Nexg2Codec::default();
    let bad = [0xAA, 0x55, 0x00, 0x03, 0x00, 0x01, 0x02, 0x00];
    assert!(matches!(codec.decode(&bad), Err(DecodeError::Checksum)));
    assert_eq!(codec.decode(&one_frame()).unwrap().len(), 1);
}

#[test]
fn rejects_oversized_length_and_resets() {
    let mut codec = Nexg2Codec::default();
    let oversized = [0xAA, 0x55, 0xFF, 0xFF];
    assert!(matches!(
        codec.decode(&oversized),
        Err(DecodeError::TooLarge(_))
    ));
    assert!(codec.decode(&[]).unwrap().is_empty());
}

#[test]
fn rejects_oversized_input_before_buffering() {
    let mut codec = Nexg2Codec::default();
    let oversized = vec![0u8; 1_048_576];
    assert!(matches!(
        codec.decode(&oversized),
        Err(DecodeError::TooLarge(_))
    ));
    assert!(codec.decode(&[]).unwrap().is_empty());
}

#[test]
fn reset_drops_partial_frame() {
    let mut codec = Nexg2Codec::default();
    let bytes = one_frame();
    assert!(codec.decode(&bytes[..4]).unwrap().is_empty());
    codec.reset();
    assert_eq!(codec.decode(&bytes).unwrap().len(), 1);
}

#[test]
fn encode_rejects_payload_above_max() {
    let codec = Nexg2Codec::default();
    let frame = Frame {
        opcode: 0x0001,
        payload: vec![0u8; MAX_FRAME_LEN],
    };
    assert!(codec.encode(&frame).is_err());
}

proptest! {
    #[test]
    fn round_trips(
        opcode in any::<u16>(),
        payload in prop::collection::vec(any::<u8>(), 0..=64)
    ) {
        let encoder = Nexg2Codec::default();
        let frame = Frame { opcode, payload };
        let bytes = encoder.encode(&frame).unwrap();
        let mut decoder = Nexg2Codec::default();
        let frames = decoder.decode(&bytes).unwrap();
        prop_assert_eq!(frames.len(), 1);
        prop_assert_eq!(frames[0].opcode, frame.opcode);
        prop_assert_eq!(&frames[0].payload, &frame.payload);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn arbitrary_bytes_do_not_panic(bytes in prop::collection::vec(any::<u8>(), 0..1024)) {
        let mut codec = Nexg2Codec::default();
        if let Ok(frames) = codec.decode(&bytes) {
            for frame in frames {
                prop_assert!(frame.bytes.len() <= 5 + MAX_FRAME_LEN);
            }
        }
    }

    #[test]
    fn arbitrary_chunking_keeps_one_frame(
        chunks in prop::collection::vec(1usize..8, 1..64),
    ) {
        let bytes = one_frame();
        let mut codec = Nexg2Codec::default();
        let mut offset = 0;
        let mut frames = Vec::new();
        for size in chunks {
            if offset >= bytes.len() {
                break;
            }
            let end = (offset + size).min(bytes.len());
            frames.extend(codec.decode(&bytes[offset..end]).unwrap());
            offset = end;
        }
        frames.extend(codec.decode(&bytes[offset..]).unwrap());
        prop_assert_eq!(frames.len(), 1);
        prop_assert_eq!(frames[0].opcode, 0x0001);
    }

    #[test]
    fn oversized_payload_is_rejected(payload in prop::collection::vec(any::<u8>(), MAX_FRAME_LEN - 1..MAX_FRAME_LEN + 8)) {
        let codec = Nexg2Codec::default();
        let frame = Frame { opcode: 0x0001, payload };
        prop_assert!(codec.encode(&frame).is_err());
    }
}
