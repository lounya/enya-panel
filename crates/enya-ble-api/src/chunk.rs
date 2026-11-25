#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChunkError {
    #[error("chunk size must be greater than zero")]
    ZeroChunkSize,
}

pub fn chunk_frame(frame: &[u8], chunk_size: usize) -> Result<Vec<&[u8]>, ChunkError> {
    if chunk_size == 0 {
        return Err(ChunkError::ZeroChunkSize);
    }
    Ok(frame.chunks(chunk_size).collect())
}
