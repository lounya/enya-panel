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

use enya_core::{Command, CommandId, Event};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct PlanStep {
    pub command: Command,
    pub timeout: Option<Duration>,
    pub requires_fresh_state: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CommandPlan {
    pub steps: Vec<PlanStep>,
    pub allow_destructive: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryPolicy {
    None,
    Retries(u8),
}

impl RetryPolicy {
    pub fn retries(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Retries(count) => count,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanOutcome {
    Completed { events: Vec<Event> },
}

#[derive(Debug, thiserror::Error)]
pub enum PlanError {
    #[error("plan has no steps")]
    EmptyPlan,
    #[error("command {0:?} has no spec")]
    UnsupportedCommand(CommandId),
    #[error("command {0:?} is destructive; set allow_destructive")]
    UnsafeCommand(CommandId),
    #[error("command {0:?} is not idempotent; retry is not allowed")]
    NonIdempotentRetry(CommandId),
    #[error("encode failed: {0}")]
    Encode(#[from] crate::frame::EncodeError),
    #[error("decode failed: {0}")]
    Decode(#[from] crate::frame::DecodeError),
    #[error("link failed: {0}")]
    Link(#[from] crate::link::LinkError),
}
