use crate::frame::{DecodeError, EncodeError, Frame, RawFrame};
use crate::plan::ResponseMatcher;
use enya_core::{Command, CommandId, Event, SafetyLevel};
use serde::Deserialize;

pub mod nexg2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldEncoding {
    U8,
    U16Be,
    Utf8,
    Hex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventMapping {
    VersionInfo,
    ActiveState,
    DeviceIdentity,
    GlobalSettings,
    SoundConsole,
    ToneSet,
    ToneName,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FieldSpec {
    pub name: String,
    pub offset: usize,
    pub len: usize,
    pub encoding: FieldEncoding,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldValue {
    U8(u8),
    U16(u16),
    Text(String),
    Bytes(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ParamSlot {
    pub name: String,
    pub offset: usize,
    pub len: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Default)]
pub struct RequestLayout {
    #[serde(default)]
    pub params: Vec<ParamSlot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ResponseSpec {
    Ack,
    Fields { fields: Vec<FieldSpec> },
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FixtureToml {
    pub request: String,
    pub response: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandFixture {
    pub request: Vec<u8>,
    pub response: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CommandSpec {
    pub id: CommandId,
    pub request_opcode: u16,
    pub response_opcode: u16,
    pub request: Vec<u8>,
    #[serde(default)]
    pub request_layout: RequestLayout,
    pub response: ResponseSpec,
    pub event: EventMapping,
    pub safety: SafetyLevel,
    pub idempotent: bool,
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub fixture: Option<FixtureToml>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Correlation {
    Match,
    Event,
    Unknown,
}

#[derive(Debug, thiserror::Error)]
pub enum CommandMapError {
    #[error("invalid command toml: {0}")]
    Toml(#[from] toml::de::Error),
    #[error("invalid hex in fixture for {0:?}: {1}")]
    Hex(CommandId, hex::FromHexError),
    #[error("command {0:?} uses opcode 0")]
    ZeroOpcode(CommandId),
    #[error("verified command {0:?} has no fixture")]
    MissingFixture(CommandId),
    #[error("duplicate command {0:?}")]
    DuplicateCommand(CommandId),
}

pub trait CommandMap: Send + Sync {
    fn spec(&self, id: CommandId) -> Option<&CommandSpec>;
    fn encode(&self, cmd: &Command) -> Result<Vec<Frame>, EncodeError>;
    fn decode(&self, id: CommandId, frame: &RawFrame) -> Result<Vec<Event>, DecodeError>;
    fn correlate(&self, expect: &ResponseMatcher, frame: &RawFrame) -> Correlation;
    fn matcher_for(&self, id: CommandId) -> Option<ResponseMatcher>;
}
