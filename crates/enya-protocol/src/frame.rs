#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub opcode: u16,
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawFrame {
    pub opcode: u16,
    pub payload: Vec<u8>,
    pub bytes: Vec<u8>,
}

pub trait FrameCodec: Send {
    fn encode(&self, frame: &Frame) -> Result<Vec<u8>, EncodeError>;
    fn decode(&mut self, bytes: &[u8]) -> Result<Vec<RawFrame>, DecodeError>;
    fn reset(&mut self);
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EncodeError {
    #[error("payload is too large: {0} bytes")]
    TooLarge(usize),
    #[error("command parameters do not match the request layout")]
    ParamsMismatch,
    #[error("command is not in this map")]
    UnsupportedCommand,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    #[error("checksum mismatch")]
    Checksum,
    #[error("frame length {0} exceeds limit")]
    TooLarge(usize),
    #[error("payload does not match the response layout")]
    Malformed,
}
