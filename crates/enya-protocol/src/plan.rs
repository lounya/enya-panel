#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResponseMatcher {
    Opcode(u16),
    Echo { opcode: u16, field: EchoField },
    ResponseKey(String),
    SingleInFlight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EchoField {
    FullFrame,
    Opcode,
    PayloadField(u16),
    HighBit,
}

impl ResponseMatcher {
    pub fn opcode(&self) -> u16 {
        match self {
            Self::Opcode(op) | Self::Echo { opcode: op, .. } => *op,
            Self::ResponseKey(_) | Self::SingleInFlight => 0,
        }
    }
}
