use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use rusqlite_migration::{M, Migrations};

use super::{DbPath, LibraryError};

pub(crate) const SCHEMA_V1: &str = r#"
CREATE TABLE library_presets (
    id                 TEXT PRIMARY KEY NOT NULL,
    name               TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 16),
    tone_json          TEXT NOT NULL,
    tone_version       INTEGER NOT NULL DEFAULT 1,
    source_device_id   TEXT CHECK(source_device_id IS NULL OR length(source_device_id) BETWEEN 1 AND 64),
    source_device_name TEXT CHECK(source_device_name IS NULL OR length(source_device_name) <= 64),
    source_bank        INTEGER CHECK(source_bank IS NULL OR source_bank BETWEEN 0 AND 3),
    source_preset      INTEGER CHECK(source_preset IS NULL OR source_preset BETWEEN 0 AND 4),
    captured_at        TEXT CHECK(captured_at IS NULL OR length(captured_at) = 20),
    created_at         TEXT NOT NULL CHECK(length(created_at) = 20),
    updated_at         TEXT NOT NULL CHECK(length(updated_at) = 20)
);

CREATE UNIQUE INDEX library_presets_name ON library_presets(name);
CREATE INDEX library_presets_updated ON library_presets(updated_at DESC, id ASC);
"#;

fn migrations() -> Migrations<'static> {
    Migrations::new(vec![M::up(SCHEMA_V1)])
}

pub(crate) fn open(path: &DbPath) -> Result<(Connection, Option<File>), LibraryError> {
    match path {
        DbPath::Memory => {
            let mut conn = Connection::open_in_memory().map_err(sqlite)?;
            migrate(&mut conn)?;
            configure(&conn)?;
            Ok((conn, None))
        }
        DbPath::File(path) => {
            prepare_parent(path)?;
            let lock = acquire_lock(path)?;
            prepare_db_file(path)?;
            let mut conn = Connection::open(path).map_err(open_error)?;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
                .map_err(db_io)?;
            migrate(&mut conn)?;
            configure(&conn)?;
            Ok((conn, Some(lock)))
        }
    }
}

#[cfg(test)]
pub(crate) fn user_version(conn: &Connection) -> Result<u32, LibraryError> {
    conn.query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(sqlite)
}

fn configure(conn: &Connection) -> Result<(), LibraryError> {
    conn.execute_batch(
        "PRAGMA journal_mode=WAL;
         PRAGMA busy_timeout=5000;
         PRAGMA foreign_keys=ON;",
    )
    .map_err(sqlite)
}

fn migrate(conn: &mut Connection) -> Result<(), LibraryError> {
    migrations().to_latest(conn).map_err(|error| match error {
        rusqlite_migration::Error::MigrationDefinition(
            rusqlite_migration::MigrationDefinitionError::DatabaseTooFarAhead,
        ) => LibraryError::NewerSchema,
        other => LibraryError::Sqlite(other.to_string()),
    })
}

fn prepare_db_file(path: &Path) -> Result<(), LibraryError> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .append(true)
        .mode(0o600)
        .open(path)
        .map_err(db_io)?;
    file.set_permissions(std::fs::Permissions::from_mode(0o600))
        .map_err(db_io)
}

fn prepare_parent(path: &Path) -> Result<(), LibraryError> {
    let parent = path.parent().ok_or_else(|| {
        LibraryError::InvalidPath("the database path has no parent directory".into())
    })?;
    if parent.exists() {
        if !parent.is_dir() {
            return Err(LibraryError::InvalidPath(
                "the database parent is not a directory".into(),
            ));
        }
        return Ok(());
    }
    std::fs::create_dir_all(parent).map_err(db_io)?;
    std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700)).map_err(db_io)
}

fn acquire_lock(path: &Path) -> Result<File, LibraryError> {
    let lock_path = lock_path(path);
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .mode(0o600)
        .open(&lock_path)
        .map_err(db_io)?;
    std::fs::set_permissions(&lock_path, std::fs::Permissions::from_mode(0o600)).map_err(db_io)?;
    let result = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if result != 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::EWOULDBLOCK) {
            return Err(LibraryError::Locked);
        }
        return Err(db_io(error));
    }
    Ok(file)
}

pub(crate) fn lock_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".lock");
    path.with_file_name(name)
}

fn db_io(error: std::io::Error) -> LibraryError {
    LibraryError::Unavailable(error.to_string())
}

fn open_error(error: rusqlite::Error) -> LibraryError {
    LibraryError::Unavailable(error.to_string())
}

fn sqlite(error: rusqlite::Error) -> LibraryError {
    LibraryError::Sqlite(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn memory_database_has_schema_v1() {
        let (conn, lock) = open(&DbPath::Memory).unwrap();
        assert!(lock.is_none());
        assert_eq!(user_version(&conn).unwrap(), 1);
        let table: String = conn
            .query_row(
                "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'library_presets'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(table, "library_presets");
    }

    #[test]
    fn file_database_creates_private_directory_and_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("enya-panel").join("enya.sqlite3");
        let (_conn, lock) = open(&DbPath::File(path.clone())).unwrap();
        assert!(lock.is_some());
        assert_eq!(
            std::fs::metadata(path.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let lock = path.with_file_name("enya.sqlite3.lock");
        assert!(lock.exists());
        assert_eq!(
            std::fs::metadata(&lock).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn second_open_on_the_same_file_is_locked() {
        let dir = tempfile::tempdir().unwrap();
        let path = DbPath::File(dir.path().join("enya.sqlite3"));
        let (_first, _lock) = open(&path).unwrap();
        let error = open(&path).unwrap_err();
        assert!(matches!(error, LibraryError::Locked));
    }

    #[test]
    fn migration_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let path = DbPath::File(dir.path().join("enya.sqlite3"));
        drop(open(&path).unwrap());
        assert!(open(&path).is_ok());
    }

    #[test]
    fn newer_user_version_is_newer_schema() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("enya.sqlite3");
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.pragma_update(None, "user_version", 2).unwrap();
        drop(conn);
        let error = open(&DbPath::File(path)).unwrap_err();
        assert!(matches!(error, LibraryError::NewerSchema));
    }
}
