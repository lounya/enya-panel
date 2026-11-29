// Staged: the store and service tasks consume these before the branch merges.
#![allow(dead_code, unused_imports)]

mod path;

pub(crate) use path::{DbPath, resolve_db_path};

#[derive(Debug, thiserror::Error)]
pub(crate) enum LibraryError {
    #[error("io error: {0}")]
    Io(String),
    #[error("sqlite error: {0}")]
    Sqlite(String),
    #[error("preset not found")]
    NotFound,
    #[error("invalid name: {0}")]
    InvalidName(String),
    #[error("invalid value: {0}")]
    InvalidValue(String),
    #[error("name already taken")]
    NameTaken,
    #[error("invalid format: {0}")]
    InvalidFormat(String),
    #[error("incomplete tone snapshot")]
    IncompleteTone,
    #[error("too large: {0}")]
    TooLarge(String),
    #[error("too many names")]
    TooManyNames,
    #[error("invalid path: {0}")]
    InvalidPath(String),
    #[error("file already exists")]
    FileExists,
    #[error("serialization error: {0}")]
    Serialization(String),
    #[error("database schema is newer than this daemon")]
    NewerSchema,
    #[error("database is locked by another daemon")]
    Locked,
    #[error("library unavailable: {0}")]
    Unavailable(String),
}

impl LibraryError {
    pub(crate) fn reason(&self) -> &'static str {
        match self {
            Self::Io(_) => "library.io",
            Self::Sqlite(_) | Self::Serialization(_) | Self::Unavailable(_) => {
                "library.unavailable"
            }
            Self::NotFound => "library.not_found",
            Self::InvalidName(_) => "library.invalid_name",
            Self::InvalidValue(_) => "library.invalid_value",
            Self::NameTaken => "library.name_taken",
            Self::InvalidFormat(_) => "library.invalid_format",
            Self::IncompleteTone => "library.incomplete_tone",
            Self::TooLarge(_) => "library.too_large",
            Self::TooManyNames => "library.too_many_names",
            Self::InvalidPath(_) => "library.invalid_path",
            Self::FileExists => "library.file_exists",
            Self::NewerSchema => "library.newer_schema",
            Self::Locked => "library.locked",
        }
    }
}
