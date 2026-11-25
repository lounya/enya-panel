use crate::frame::{DecodeError, EncodeError, Frame, FrameCodec, RawFrame};

pub const MAX_FRAME_LEN: usize = 512;
const HEADER: [u8; 2] = [0xAA, 0x55];
const MAX_TOTAL_LEN: usize = MAX_FRAME_LEN + 5;

#[derive(Default)]
pub struct Nexg2Codec {
    buffer: Vec<u8>,
}

fn checksum(bytes: &[u8]) -> u8 {
    let sum = bytes.iter().fold(0u32, |acc, b| acc + u32::from(*b));
    0xFF - (sum % 256) as u8
}

impl FrameCodec for Nexg2Codec {
    fn encode(&self, frame: &Frame) -> Result<Vec<u8>, EncodeError> {
        let len = 2 + frame.payload.len();
        if len > MAX_FRAME_LEN {
            return Err(EncodeError::TooLarge(len));
        }
        let mut out = Vec::with_capacity(len + 5);
        out.extend_from_slice(&HEADER);
        out.extend_from_slice(&(len as u16).to_be_bytes());
        out.extend_from_slice(&frame.opcode.to_be_bytes());
        out.extend_from_slice(&frame.payload);
        out.push(checksum(&out[2..]));
        Ok(out)
    }

    fn decode(&mut self, bytes: &[u8]) -> Result<Vec<RawFrame>, DecodeError> {
        if bytes.len() > MAX_TOTAL_LEN {
            self.buffer.clear();
            return Err(DecodeError::TooLarge(bytes.len()));
        }
        self.buffer.extend_from_slice(bytes);
        let mut frames = Vec::new();
        loop {
            let Some(start) = find_header(&self.buffer) else {
                // keep a trailing 0xAA: it may be the first half of a split header
                let keep = usize::from(self.buffer.last() == Some(&0xAA));
                let drain = self.buffer.len() - keep;
                self.buffer.drain(..drain);
                break;
            };
            if start > 0 {
                self.buffer.drain(..start);
            }
            if self.buffer.len() < 4 {
                break;
            }
            let len = u16::from_be_bytes([self.buffer[2], self.buffer[3]]) as usize;
            if !(2..=MAX_FRAME_LEN).contains(&len) {
                self.buffer.clear();
                return Err(DecodeError::TooLarge(len));
            }
            let total = 4 + len + 1;
            if self.buffer.len() < total {
                break;
            }
            let frame_bytes: Vec<u8> = self.buffer[..total].to_vec();
            let expected = checksum(&frame_bytes[2..total - 1]);
            if frame_bytes[total - 1] != expected {
                self.buffer.drain(..total);
                return Err(DecodeError::Checksum);
            }
            let opcode = u16::from_be_bytes([frame_bytes[4], frame_bytes[5]]);
            let payload = frame_bytes[6..total - 1].to_vec();
            frames.push(RawFrame {
                opcode,
                payload,
                bytes: frame_bytes,
            });
            self.buffer.drain(..total);
        }
        let buffered = self.buffer.len();
        if buffered > MAX_TOTAL_LEN {
            self.buffer.clear();
            return Err(DecodeError::TooLarge(buffered));
        }
        Ok(frames)
    }

    fn reset(&mut self) {
        self.buffer.clear();
    }
}

fn find_header(bytes: &[u8]) -> Option<usize> {
    bytes.windows(2).position(|w| w == HEADER)
}
