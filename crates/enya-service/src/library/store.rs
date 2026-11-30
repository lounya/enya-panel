use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use enya_client::{LibraryPreset, LibraryPresetSummary, LibrarySource};
use enya_core::ToneState;
use rusqlite::{Connection, OptionalExtension};
use rusqlite_migration::{M, Migrations};

use super::name::{unique_name, validate_name};
use super::{DbPath, LibraryError, now_timestamp, parse_timestamp};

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

pub(crate) struct NewLibraryPreset {
    pub name: String,
    pub tone: ToneState,
    pub source: Option<LibrarySource>,
    pub captured_at: Option<String>,
}

const SUMMARY_COLUMNS: &str = "id, name, source_device_id, source_device_name, source_bank, source_preset, captured_at, updated_at";
const PRESET_COLUMNS: &str = "id, name, tone_json, tone_version, source_device_id, source_device_name, source_bank, source_preset, captured_at, created_at, updated_at";

pub(crate) fn list(
    conn: &Connection,
    offset: u32,
    limit: u32,
) -> Result<(Vec<LibraryPresetSummary>, u32), LibraryError> {
    let total: u32 = conn
        .query_row("SELECT COUNT(*) FROM library_presets", [], |row| row.get(0))
        .map_err(sqlite)?;
    let mut statement = conn
        .prepare(&format!(
            "SELECT {SUMMARY_COLUMNS} FROM library_presets ORDER BY updated_at DESC, id ASC LIMIT ?1 OFFSET ?2"
        ))
        .map_err(sqlite)?;
    let rows = statement
        .query_map(
            rusqlite::params![i64::from(limit), i64::from(offset)],
            summary_row,
        )
        .map_err(sqlite)?;
    let mut presets = Vec::new();
    for row in rows {
        presets.push(row.map_err(sqlite)?);
    }
    Ok((presets, total))
}

pub(crate) fn get(conn: &Connection, id: &str) -> Result<LibraryPreset, LibraryError> {
    get_with_completeness(conn, id, true)
}

fn get_with_completeness(
    conn: &Connection,
    id: &str,
    require_complete: bool,
) -> Result<LibraryPreset, LibraryError> {
    let row = conn
        .query_row(
            &format!("SELECT {PRESET_COLUMNS} FROM library_presets WHERE id = ?1"),
            [id],
            |row| {
                let tone_json: String = row.get(2)?;
                let tone_version: u32 = row.get(3)?;
                let source = read_source(row, 4)?;
                Ok((
                    LibraryPreset {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        tone: ToneState::default(),
                        source,
                        captured_at: row.get(8)?,
                        created_at: row.get(9)?,
                        updated_at: row.get(10)?,
                    },
                    tone_json,
                    tone_version,
                ))
            },
        )
        .optional()
        .map_err(sqlite)?
        .ok_or(LibraryError::NotFound)?;
    if row.2 != 1 {
        return Err(LibraryError::Unavailable(format!(
            "unsupported tone version {}",
            row.2
        )));
    }
    let tone: ToneState = serde_json::from_str(&row.1)
        .map_err(|error| LibraryError::Serialization(error.to_string()))?;
    if require_complete && !tone_complete(&tone) {
        return Err(LibraryError::IncompleteTone);
    }
    let mut preset = row.0;
    preset.tone = tone;
    Ok(preset)
}

pub(crate) fn insert(
    conn: &Connection,
    preset: NewLibraryPreset,
) -> Result<LibraryPreset, LibraryError> {
    insert_with_completeness(conn, preset, true)
}

#[cfg(any(test, debug_assertions))]
pub(crate) fn insert_unchecked(
    conn: &Connection,
    preset: NewLibraryPreset,
) -> Result<LibraryPreset, LibraryError> {
    insert_with_completeness(conn, preset, false)
}

fn insert_with_completeness(
    conn: &Connection,
    preset: NewLibraryPreset,
    require_complete: bool,
) -> Result<LibraryPreset, LibraryError> {
    validate_name(&preset.name)?;
    validate_source(preset.source.as_ref())?;
    validate_captured_at(preset.captured_at.as_deref())?;
    if require_complete && !tone_complete(&preset.tone) {
        return Err(LibraryError::IncompleteTone);
    }
    let name = unique_name(conn, &preset.name)?;
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_timestamp();
    let tone_json = serde_json::to_string(&preset.tone)
        .map_err(|error| LibraryError::Serialization(error.to_string()))?;
    let (device_id, device_name, bank, preset_index) = source_columns(preset.source.as_ref());
    conn.execute(
        "INSERT INTO library_presets
         (id, name, tone_json, tone_version, source_device_id, source_device_name, source_bank, source_preset, captured_at, created_at, updated_at)
         VALUES (?1, ?2, ?3, 1, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
        rusqlite::params![
            id,
            name,
            tone_json,
            device_id,
            device_name,
            bank,
            preset_index,
            preset.captured_at,
            now
        ],
    )
    .map_err(sqlite)?;
    get_with_completeness(conn, &id, require_complete)
}

pub(crate) fn update_tone(
    conn: &mut Connection,
    id: &str,
    tone: &ToneState,
    expected_updated_at: Option<&str>,
) -> Result<LibraryPreset, LibraryError> {
    if !tone_complete(tone) {
        return Err(LibraryError::IncompleteTone);
    }
    let tone_json = serde_json::to_string(tone)
        .map_err(|error| LibraryError::Serialization(error.to_string()))?;
    let now = now_timestamp();
    let tx = conn.transaction().map_err(sqlite)?;
    let changed = match expected_updated_at {
        Some(expected) => tx.execute(
            "UPDATE library_presets SET tone_json = ?2, updated_at = ?3
             WHERE id = ?1 AND updated_at = ?4",
            rusqlite::params![id, tone_json, now, expected],
        ),
        None => tx.execute(
            "UPDATE library_presets SET tone_json = ?2, updated_at = ?3 WHERE id = ?1",
            rusqlite::params![id, tone_json, now],
        ),
    }
    .map_err(sqlite)?;
    if changed == 0 {
        let exists: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM library_presets WHERE id = ?1)",
                [id],
                |row| row.get(0),
            )
            .map_err(sqlite)?;
        return Err(if exists {
            LibraryError::Conflict
        } else {
            LibraryError::NotFound
        });
    }
    let preset = get(&tx, id)?;
    tx.commit().map_err(sqlite)?;
    Ok(preset)
}

pub(crate) fn rename(
    conn: &mut Connection,
    id: &str,
    name: &str,
) -> Result<LibraryPresetSummary, LibraryError> {
    validate_name(name)?;
    let taken: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM library_presets WHERE name = ?1 AND id <> ?2)",
            rusqlite::params![name, id],
            |row| row.get(0),
        )
        .map_err(sqlite)?;
    if taken {
        return Err(LibraryError::NameTaken);
    }
    let changed = conn
        .execute(
            "UPDATE library_presets SET name = ?2, updated_at = ?3 WHERE id = ?1",
            rusqlite::params![id, name, now_timestamp()],
        )
        .map_err(sqlite)?;
    if changed == 0 {
        return Err(LibraryError::NotFound);
    }
    summary_by_id(conn, id)
}

pub(crate) fn copy(conn: &mut Connection, id: &str) -> Result<LibraryPresetSummary, LibraryError> {
    let original = get(conn, id)?;
    let name = unique_name(conn, &original.name)?;
    let new_id = uuid::Uuid::new_v4().to_string();
    let now = now_timestamp();
    let tone_json = serde_json::to_string(&original.tone)
        .map_err(|error| LibraryError::Serialization(error.to_string()))?;
    let (device_id, device_name, bank, preset_index) = source_columns(original.source.as_ref());
    conn.execute(
        "INSERT INTO library_presets
         (id, name, tone_json, tone_version, source_device_id, source_device_name, source_bank, source_preset, captured_at, created_at, updated_at)
         VALUES (?1, ?2, ?3, 1, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
        rusqlite::params![
            new_id,
            name,
            tone_json,
            device_id,
            device_name,
            bank,
            preset_index,
            original.captured_at,
            now
        ],
    )
    .map_err(sqlite)?;
    summary_by_id(conn, &new_id)
}

pub(crate) fn delete(conn: &mut Connection, id: &str) -> Result<(), LibraryError> {
    let changed = conn
        .execute("DELETE FROM library_presets WHERE id = ?1", [id])
        .map_err(sqlite)?;
    if changed == 0 {
        return Err(LibraryError::NotFound);
    }
    Ok(())
}

fn summary_by_id(conn: &Connection, id: &str) -> Result<LibraryPresetSummary, LibraryError> {
    conn.query_row(
        &format!("SELECT {SUMMARY_COLUMNS} FROM library_presets WHERE id = ?1"),
        [id],
        summary_row,
    )
    .map_err(sqlite)
}

fn summary_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<LibraryPresetSummary> {
    Ok(LibraryPresetSummary {
        id: row.get(0)?,
        name: row.get(1)?,
        source: read_source(row, 2)?,
        captured_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

fn read_source(row: &rusqlite::Row<'_>, offset: usize) -> rusqlite::Result<Option<LibrarySource>> {
    let device_id: Option<String> = row.get(offset)?;
    let device_name: Option<String> = row.get(offset + 1)?;
    let bank: Option<u8> = row.get(offset + 2)?;
    let preset: Option<u8> = row.get(offset + 3)?;
    Ok(match (device_id, bank, preset) {
        (Some(device_id), Some(bank), Some(preset)) => Some(LibrarySource {
            device_id,
            device_name,
            bank,
            preset,
        }),
        _ => None,
    })
}

fn source_columns(
    source: Option<&LibrarySource>,
) -> (Option<&str>, Option<&str>, Option<u8>, Option<u8>) {
    match source {
        Some(source) => (
            Some(source.device_id.as_str()),
            source.device_name.as_deref(),
            Some(source.bank),
            Some(source.preset),
        ),
        None => (None, None, None, None),
    }
}

fn validate_source(source: Option<&LibrarySource>) -> Result<(), LibraryError> {
    let Some(source) = source else {
        return Ok(());
    };
    if !(1..=64).contains(&source.device_id.chars().count()) {
        return Err(LibraryError::InvalidValue(
            "source device id must be 1 to 64 characters".into(),
        ));
    }
    if source
        .device_name
        .as_ref()
        .is_some_and(|name| name.chars().count() > 64)
    {
        return Err(LibraryError::InvalidValue(
            "source device name is longer than 64 characters".into(),
        ));
    }
    if source.bank > 3 || source.preset > 4 {
        return Err(LibraryError::InvalidValue(
            "source bank or preset is out of range".into(),
        ));
    }
    Ok(())
}

fn validate_captured_at(value: Option<&str>) -> Result<(), LibraryError> {
    if let Some(value) = value
        && parse_timestamp(value).as_deref() != Some(value)
    {
        return Err(LibraryError::InvalidValue(
            "captured_at must be YYYY-MM-DDTHH:MM:SSZ".into(),
        ));
    }
    Ok(())
}

pub(crate) fn tone_complete(tone: &ToneState) -> bool {
    tone.guitar_eq.is_some()
        && tone.voice_eq.is_some()
        && tone.bt_eq.is_some()
        && tone.voice_reverb.is_some()
        && tone.comp.is_some()
        && tone.dist.is_some()
        && tone.octave.is_some()
        && tone.fx.is_some()
        && tone.dry.is_some()
        && tone.delay.is_some()
        && tone.reverb.is_some()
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

    fn tone() -> enya_core::ToneState {
        enya_core::ToneState {
            guitar_eq: Some(Default::default()),
            voice_eq: Some(Default::default()),
            bt_eq: Some(Default::default()),
            voice_reverb: Some(Default::default()),
            comp: Some(Default::default()),
            dist: Some(Default::default()),
            octave: Some(Default::default()),
            fx: Some(Default::default()),
            dry: Some(Default::default()),
            delay: Some(Default::default()),
            reverb: Some(Default::default()),
        }
    }

    fn new_preset(name: &str) -> NewLibraryPreset {
        NewLibraryPreset {
            name: name.into(),
            tone: tone(),
            source: Some(enya_client::LibrarySource {
                device_id: "dev".into(),
                device_name: Some("ENYA_NEXG_SE".into()),
                bank: 1,
                preset: 0,
            }),
            captured_at: Some("2026-11-29T12:00:00Z".into()),
        }
    }

    #[test]
    fn insert_and_get_round_trip() {
        let (conn, _lock) = open(&DbPath::Memory).unwrap();
        let inserted = insert(&conn, new_preset("Solo")).unwrap();
        assert_eq!(inserted.name, "Solo");
        assert_eq!(inserted.tone, tone());
        assert_eq!(inserted.source.as_ref().unwrap().bank, 1);
        assert_eq!(inserted.created_at.len(), 20);
        assert!(uuid::Uuid::parse_str(&inserted.id).is_ok());
        assert_eq!(get(&conn, &inserted.id).unwrap(), inserted);
    }

    #[test]
    fn insert_duplicate_name_gets_a_suffix() {
        let (conn, _lock) = open(&DbPath::Memory).unwrap();
        let first = insert(&conn, new_preset("Solo")).unwrap();
        let second = insert(&conn, new_preset("Solo")).unwrap();
        assert_eq!(first.name, "Solo");
        assert_eq!(second.name, "Solo 2");
    }

    #[test]
    fn update_tone_preserves_identity_and_changes_the_tone() {
        let (mut conn, _lock) = open(&DbPath::Memory).unwrap();
        let inserted = insert(&conn, new_preset("Solo")).unwrap();
        let mut edited = tone();
        edited.dist.as_mut().unwrap().gain = 77;
        let updated =
            update_tone(&mut conn, &inserted.id, &edited, Some(&inserted.updated_at)).unwrap();
        assert_eq!(updated.id, inserted.id);
        assert_eq!(updated.name, inserted.name);
        assert_eq!(updated.source, inserted.source);
        assert_eq!(updated.captured_at, inserted.captured_at);
        assert_eq!(updated.created_at, inserted.created_at);
        assert_eq!(updated.tone.dist.unwrap().gain, 77);
    }

    #[test]
    fn update_tone_with_a_stale_timestamp_is_conflict() {
        let (mut conn, _lock) = open(&DbPath::Memory).unwrap();
        let inserted = insert(&conn, new_preset("Solo")).unwrap();
        let mut edited = tone();
        edited.dist.as_mut().unwrap().gain = 77;
        // now_timestamp has second precision, so cross a second boundary.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let updated =
            update_tone(&mut conn, &inserted.id, &edited, Some(&inserted.updated_at)).unwrap();
        assert_ne!(updated.updated_at, inserted.updated_at);
        let error =
            update_tone(&mut conn, &inserted.id, &edited, Some(&inserted.updated_at)).unwrap_err();
        assert!(matches!(error, LibraryError::Conflict));
    }

    #[test]
    fn update_tone_on_a_missing_record_is_not_found() {
        let (mut conn, _lock) = open(&DbPath::Memory).unwrap();
        let error = update_tone(&mut conn, "missing", &tone(), None).unwrap_err();
        assert!(matches!(error, LibraryError::NotFound));
    }

    #[test]
    fn update_tone_rejects_an_incomplete_tone() {
        let (mut conn, _lock) = open(&DbPath::Memory).unwrap();
        let inserted = insert(&conn, new_preset("Solo")).unwrap();
        let mut incomplete = tone();
        incomplete.comp = None;
        let error = update_tone(&mut conn, &inserted.id, &incomplete, None).unwrap_err();
        assert!(matches!(error, LibraryError::IncompleteTone));
    }

    #[test]
    fn list_orders_by_updated_at_desc_then_id_asc() {
        let (conn, _lock) = open(&DbPath::Memory).unwrap();
        for (id, updated) in [
            ("b", "2026-11-29T12:00:00Z"),
            ("a", "2026-11-29T12:00:00Z"),
            ("c", "2026-11-29T11:00:00Z"),
        ] {
            conn.execute(
                "INSERT INTO library_presets (id, name, tone_json, created_at, updated_at)
                 VALUES (?1, ?2, '{}', ?3, ?3)",
                rusqlite::params![id, format!("Preset {id}"), updated],
            )
            .unwrap();
        }
        let (presets, total) = list(&conn, 0, 10).unwrap();
        assert_eq!(total, 3);
        assert_eq!(
            presets
                .iter()
                .map(|preset| preset.id.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b", "c"]
        );
    }

    #[test]
    fn list_paginates() {
        let (conn, _lock) = open(&DbPath::Memory).unwrap();
        for name in ["One", "Two", "Three"] {
            insert(&conn, new_preset(name)).unwrap();
        }
        let (first, total) = list(&conn, 0, 2).unwrap();
        assert_eq!(total, 3);
        assert_eq!(first.len(), 2);
        let (second, _) = list(&conn, 2, 2).unwrap();
        assert_eq!(second.len(), 1);
    }

    #[test]
    fn rename_rejects_a_taken_name_and_updates_the_timestamp() {
        let (mut conn, _lock) = open(&DbPath::Memory).unwrap();
        let first = insert(&conn, new_preset("Solo")).unwrap();
        let second = insert(&conn, new_preset("Other")).unwrap();
        assert!(matches!(
            rename(&mut conn, &first.id, "Other"),
            Err(LibraryError::NameTaken)
        ));
        // now_timestamp has second precision, so cross a second boundary.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let renamed = rename(&mut conn, &first.id, "Lead").unwrap();
        assert_eq!(renamed.name, "Lead");
        assert_eq!(renamed.id, first.id);
        assert_ne!(renamed.updated_at, second.updated_at);
    }

    #[test]
    fn copy_suffixes_and_preserves_source() {
        let (mut conn, _lock) = open(&DbPath::Memory).unwrap();
        let original = insert(&conn, new_preset("Solo")).unwrap();
        let copy = copy(&mut conn, &original.id).unwrap();
        assert_eq!(copy.name, "Solo 2");
        assert_eq!(copy.source, original.source);
        assert_eq!(copy.captured_at, original.captured_at);
        assert_ne!(copy.id, original.id);
    }

    #[test]
    fn copy_rejects_an_incomplete_tone() {
        let (mut conn, _lock) = open(&DbPath::Memory).unwrap();
        conn.execute(
            "INSERT INTO library_presets (id, name, tone_json, created_at, updated_at)
             VALUES ('id', 'Solo', '{}', '2026-11-29T12:00:00Z', '2026-11-29T12:00:00Z')",
            [],
        )
        .unwrap();
        assert!(matches!(
            copy(&mut conn, "id"),
            Err(LibraryError::IncompleteTone)
        ));
    }

    #[test]
    fn delete_missing_is_not_found() {
        let (mut conn, _lock) = open(&DbPath::Memory).unwrap();
        assert!(matches!(
            delete(&mut conn, "missing"),
            Err(LibraryError::NotFound)
        ));
    }

    #[test]
    fn get_rejects_an_incomplete_tone() {
        let (conn, _lock) = open(&DbPath::Memory).unwrap();
        conn.execute(
            "INSERT INTO library_presets (id, name, tone_json, created_at, updated_at)
             VALUES ('id', 'Solo', '{}', '2026-11-29T12:00:00Z', '2026-11-29T12:00:00Z')",
            [],
        )
        .unwrap();
        assert!(matches!(
            get(&conn, "id"),
            Err(LibraryError::IncompleteTone)
        ));
    }

    #[test]
    fn get_rejects_an_unknown_tone_version() {
        let (conn, _lock) = open(&DbPath::Memory).unwrap();
        conn.execute(
            "INSERT INTO library_presets (id, name, tone_json, tone_version, created_at, updated_at)
             VALUES ('id', 'Solo', ?1, 2, '2026-11-29T12:00:00Z', '2026-11-29T12:00:00Z')",
            rusqlite::params![serde_json::to_string(&tone()).unwrap()],
        )
        .unwrap();
        assert!(matches!(
            get(&conn, "id"),
            Err(LibraryError::Unavailable(_))
        ));
    }

    #[test]
    fn insert_rejects_an_invalid_source() {
        let (conn, _lock) = open(&DbPath::Memory).unwrap();
        let mut preset = new_preset("Solo");
        preset.source = Some(enya_client::LibrarySource {
            device_id: String::new(),
            device_name: None,
            bank: 1,
            preset: 0,
        });
        assert!(matches!(
            insert(&conn, preset),
            Err(LibraryError::InvalidValue(_))
        ));
    }
}
