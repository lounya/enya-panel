use enya_ble::chunk::{ChunkError, chunk_frame};

#[test]
fn empty_frame_has_no_chunks() {
    assert!(chunk_frame(&[], 20).unwrap().is_empty());
}

#[test]
fn twenty_byte_frame_is_one_chunk() {
    let frame = vec![0u8; 20];
    let chunks = chunk_frame(&frame, 20).unwrap();
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].len(), 20);
}

#[test]
fn twenty_one_byte_frame_is_twenty_plus_one() {
    let frame = vec![0u8; 21];
    let chunks = chunk_frame(&frame, 20).unwrap();
    assert_eq!(
        chunks.iter().map(|chunk| chunk.len()).collect::<Vec<_>>(),
        vec![20, 1]
    );
}

#[test]
fn chunk_size_zero_is_rejected() {
    assert_eq!(chunk_frame(&[0u8; 1], 0), Err(ChunkError::ZeroChunkSize));
}
