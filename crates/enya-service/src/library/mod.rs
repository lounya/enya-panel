mod json;
mod name;
mod path;
mod store;
mod time;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use enya_client::{LibraryImportResult, LibraryPreset, LibraryPresetSummary};
use enya_core::ToneState;
use tokio::sync::{mpsc, oneshot};

pub(crate) use path::{DbPath, resolve_db_path};
pub(crate) use store::NewLibraryPreset;
pub(crate) use time::{now_timestamp, parse_timestamp};

#[derive(Clone)]
pub(crate) struct Library {
    tx: Arc<Mutex<Option<mpsc::Sender<LibraryCommand>>>>,
    thread: Arc<Mutex<Option<std::thread::JoinHandle<()>>>>,
}

// The insert payload carries a full ToneState; boxing it would add an allocation per insert.
#[allow(clippy::large_enum_variant)]
pub(crate) enum LibraryCommand {
    List {
        offset: u32,
        limit: u32,
        reply: oneshot::Sender<Result<(Vec<LibraryPresetSummary>, u32), LibraryError>>,
    },
    Get {
        id: String,
        reply: oneshot::Sender<Result<LibraryPreset, LibraryError>>,
    },
    Insert {
        preset: NewLibraryPreset,
        reply: oneshot::Sender<Result<LibraryPreset, LibraryError>>,
    },
    #[cfg(any(test, debug_assertions))]
    InsertUnchecked {
        preset: NewLibraryPreset,
        reply: oneshot::Sender<Result<LibraryPreset, LibraryError>>,
    },
    UpdateTone {
        id: String,
        tone: ToneState,
        expected_updated_at: Option<String>,
        reply: oneshot::Sender<Result<LibraryPreset, LibraryError>>,
    },
    Rename {
        id: String,
        name: String,
        reply: oneshot::Sender<Result<LibraryPresetSummary, LibraryError>>,
    },
    Copy {
        id: String,
        reply: oneshot::Sender<Result<LibraryPresetSummary, LibraryError>>,
    },
    Delete {
        id: String,
        reply: oneshot::Sender<Result<(), LibraryError>>,
    },
    Import {
        path: PathBuf,
        reply: oneshot::Sender<Result<LibraryImportResult, LibraryError>>,
    },
    Export {
        path: PathBuf,
        ids: Option<Vec<String>>,
        overwrite: bool,
        reply: oneshot::Sender<Result<usize, LibraryError>>,
    },
}

impl Library {
    pub(crate) fn open(explicit: Option<PathBuf>) -> Result<Self, LibraryError> {
        let db_path = resolve_db_path(explicit)?;
        let (tx, mut rx) = mpsc::channel::<LibraryCommand>(32);
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("enya-library".into())
            .spawn(move || match store::open(&db_path) {
                Ok((mut conn, _lock)) => {
                    let _ = ready_tx.send(Ok(()));
                    while let Some(command) = rx.blocking_recv() {
                        match command {
                            LibraryCommand::List {
                                offset,
                                limit,
                                reply,
                            } => {
                                let _ = reply.send(store::list(&conn, offset, limit));
                            }
                            LibraryCommand::Get { id, reply } => {
                                let _ = reply.send(store::get(&conn, &id));
                            }
                            LibraryCommand::Insert { preset, reply } => {
                                let _ = reply.send(store::insert(&conn, preset));
                            }
                            #[cfg(any(test, debug_assertions))]
                            LibraryCommand::InsertUnchecked { preset, reply } => {
                                let _ = reply.send(store::insert_unchecked(&conn, preset));
                            }
                            LibraryCommand::UpdateTone {
                                id,
                                tone,
                                expected_updated_at,
                                reply,
                            } => {
                                let _ = reply.send(store::update_tone(
                                    &mut conn,
                                    &id,
                                    &tone,
                                    expected_updated_at.as_deref(),
                                ));
                            }
                            LibraryCommand::Rename { id, name, reply } => {
                                let _ = reply.send(store::rename(&mut conn, &id, &name));
                            }
                            LibraryCommand::Copy { id, reply } => {
                                let _ = reply.send(store::copy(&mut conn, &id));
                            }
                            LibraryCommand::Delete { id, reply } => {
                                let _ = reply.send(store::delete(&mut conn, &id));
                            }
                            LibraryCommand::Import { path, reply } => {
                                let _ = reply.send(json::import(&mut conn, &path));
                            }
                            LibraryCommand::Export {
                                path,
                                ids,
                                overwrite,
                                reply,
                            } => {
                                let _ = reply.send(json::export(&conn, &path, ids, overwrite));
                            }
                        }
                    }
                }
                Err(error) => {
                    let _ = ready_tx.send(Err(error));
                }
            })
            .map_err(|error| LibraryError::Unavailable(error.to_string()))?;
        match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => Ok(Self {
                tx: Arc::new(Mutex::new(Some(tx))),
                thread: Arc::new(Mutex::new(Some(thread))),
            }),
            Ok(Err(error)) => {
                let _ = thread.join();
                Err(error)
            }
            Err(_) => {
                // Drop the sender so a late actor exits; joining could block past the 5s budget.
                drop(tx);
                Err(LibraryError::Unavailable(
                    "the library thread did not start".into(),
                ))
            }
        }
    }

    pub(crate) fn shutdown(&self) {
        let tx = self.tx.lock().unwrap().take();
        drop(tx);
        let handle = self.thread.lock().unwrap().take();
        let Some(handle) = handle else {
            return;
        };
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !handle.is_finished() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        if handle.is_finished() {
            let _ = handle.join();
        }
    }

    async fn call<T>(
        &self,
        make: impl FnOnce(oneshot::Sender<Result<T, LibraryError>>) -> LibraryCommand,
    ) -> Result<T, LibraryError> {
        let tx = self
            .tx
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| LibraryError::Unavailable("library stopped".into()))?;
        let (reply_tx, reply_rx) = oneshot::channel();
        tx.send(make(reply_tx))
            .await
            .map_err(|_| LibraryError::Unavailable("library stopped".into()))?;
        reply_rx
            .await
            .map_err(|_| LibraryError::Unavailable("library stopped".into()))?
    }

    pub(crate) async fn list(
        &self,
        offset: u32,
        limit: u32,
    ) -> Result<(Vec<LibraryPresetSummary>, u32), LibraryError> {
        self.call(|reply| LibraryCommand::List {
            offset,
            limit,
            reply,
        })
        .await
    }

    pub(crate) async fn get(&self, id: &str) -> Result<LibraryPreset, LibraryError> {
        self.call(|reply| LibraryCommand::Get {
            id: id.into(),
            reply,
        })
        .await
    }

    pub(crate) async fn insert(
        &self,
        preset: NewLibraryPreset,
    ) -> Result<LibraryPreset, LibraryError> {
        self.call(|reply| LibraryCommand::Insert { preset, reply })
            .await
    }

    #[cfg(any(test, debug_assertions))]
    pub(crate) async fn insert_unchecked(
        &self,
        preset: NewLibraryPreset,
    ) -> Result<LibraryPreset, LibraryError> {
        self.call(|reply| LibraryCommand::InsertUnchecked { preset, reply })
            .await
    }

    pub(crate) async fn update_tone(
        &self,
        id: &str,
        tone: ToneState,
        expected_updated_at: Option<&str>,
    ) -> Result<LibraryPreset, LibraryError> {
        self.call(|reply| LibraryCommand::UpdateTone {
            id: id.into(),
            tone,
            expected_updated_at: expected_updated_at.map(str::to_owned),
            reply,
        })
        .await
    }

    pub(crate) async fn rename(
        &self,
        id: &str,
        name: &str,
    ) -> Result<LibraryPresetSummary, LibraryError> {
        self.call(|reply| LibraryCommand::Rename {
            id: id.into(),
            name: name.into(),
            reply,
        })
        .await
    }

    pub(crate) async fn copy(&self, id: &str) -> Result<LibraryPresetSummary, LibraryError> {
        self.call(|reply| LibraryCommand::Copy {
            id: id.into(),
            reply,
        })
        .await
    }

    pub(crate) async fn delete(&self, id: &str) -> Result<(), LibraryError> {
        self.call(|reply| LibraryCommand::Delete {
            id: id.into(),
            reply,
        })
        .await
    }

    pub(crate) async fn import(&self, path: &Path) -> Result<LibraryImportResult, LibraryError> {
        self.call(|reply| LibraryCommand::Import {
            path: path.to_path_buf(),
            reply,
        })
        .await
    }

    pub(crate) async fn export(
        &self,
        path: &Path,
        ids: Option<Vec<String>>,
        overwrite: bool,
    ) -> Result<usize, LibraryError> {
        self.call(|reply| LibraryCommand::Export {
            path: path.to_path_buf(),
            ids,
            overwrite,
            reply,
        })
        .await
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum LibraryError {
    #[error("io error: {0}")]
    Io(String),
    #[error("sqlite error: {0}")]
    Sqlite(String),
    #[error("preset not found")]
    NotFound,
    #[error("preset changed")]
    Conflict,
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
            Self::Conflict => "library.conflict",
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn open_error(path: &Path) -> LibraryError {
        match Library::open(Some(path.to_path_buf())) {
            Ok(library) => {
                library.shutdown();
                panic!("opening {path:?} should fail");
            }
            Err(error) => error,
        }
    }

    #[test]
    fn second_open_is_locked() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("enya.sqlite3");
        let first = Library::open(Some(path.clone())).unwrap();
        let error = open_error(&path);
        assert!(matches!(error, LibraryError::Locked));
        first.shutdown();
    }

    #[test]
    fn newer_schema_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("enya.sqlite3");
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.pragma_update(None, "user_version", 2).unwrap();
        drop(conn);
        let error = open_error(&path);
        assert!(matches!(error, LibraryError::NewerSchema));
    }
}
