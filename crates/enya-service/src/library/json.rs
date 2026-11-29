use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use enya_client::{LibraryImportResult, LibrarySource};
use enya_core::ToneState;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::name::{unique_name, validate_name};
use super::store::{self, NewLibraryPreset};
use super::{LibraryError, now_timestamp, parse_timestamp};

pub(crate) const FORMAT: &str = "enya-preset-library";
pub(crate) const VERSION: u32 = 1;
pub(crate) const MAX_FILE_SIZE: u64 = 16 * 1024 * 1024;
pub(crate) const MAX_PRESETS: usize = 2000;

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Envelope {
    pub format: String,
    pub version: u32,
    pub exported_at: String,
    pub presets: Vec<PresetJson>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct PresetJson {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    pub tone: ToneState,
    pub source: Option<LibrarySource>,
    pub captured_at: Option<String>,
}

pub(crate) fn import(
    conn: &mut Connection,
    path: &Path,
) -> Result<LibraryImportResult, LibraryError> {
    validate_import_path(path)?;
    // O_NOFOLLOW closes the race between the symlink check and the open. The
    // read stays bounded so a file that grows cannot exceed the limit.
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .map_err(|error| {
            if error.raw_os_error() == Some(libc::ELOOP) {
                LibraryError::InvalidPath("the import path must not be a symlink".into())
            } else {
                io(error)
            }
        })?;
    let metadata = file.metadata().map_err(io)?;
    if !metadata.is_file() {
        return Err(LibraryError::InvalidPath(
            "the import path must be a regular file".into(),
        ));
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE_SIZE + 1)
        .read_to_end(&mut bytes)
        .map_err(io)?;
    if bytes.len() as u64 > MAX_FILE_SIZE {
        return Err(LibraryError::TooLarge(
            "the import file is larger than 16 MiB".into(),
        ));
    }
    let envelope: Envelope = serde_json::from_slice(&bytes)
        .map_err(|error| LibraryError::InvalidFormat(error.to_string()))?;
    if envelope.format != FORMAT || envelope.version != VERSION {
        return Err(LibraryError::InvalidFormat(
            "unsupported format or version".into(),
        ));
    }
    if envelope.presets.is_empty() {
        return Err(LibraryError::InvalidFormat(
            "the preset list is empty".into(),
        ));
    }
    if envelope.presets.len() > MAX_PRESETS {
        return Err(LibraryError::TooLarge(format!(
            "at most {MAX_PRESETS} presets can be imported"
        )));
    }

    let mut prepared = Vec::with_capacity(envelope.presets.len());
    for preset in envelope.presets {
        validate_name(&preset.name)?;
        if !store::tone_complete(&preset.tone) {
            return Err(LibraryError::IncompleteTone);
        }
        let source = preset.source.filter(valid_source);
        let captured_at = preset
            .captured_at
            .filter(|value| parse_timestamp(value).as_deref() == Some(value.as_str()));
        prepared.push(NewLibraryPreset {
            name: preset.name,
            tone: preset.tone,
            source,
            captured_at,
        });
    }

    let transaction = conn.transaction().map_err(sqlite)?;
    let mut imported = 0;
    let mut renamed = 0;
    for preset in prepared {
        let original = preset.name.clone();
        let name = unique_name(&transaction, &original)?;
        if name != original {
            renamed += 1;
        }
        store::insert(&transaction, NewLibraryPreset { name, ..preset })?;
        imported += 1;
    }
    transaction.commit().map_err(sqlite)?;
    Ok(LibraryImportResult { imported, renamed })
}

pub(crate) fn export(
    conn: &Connection,
    path: &Path,
    ids: Option<Vec<String>>,
    overwrite: bool,
) -> Result<usize, LibraryError> {
    validate_export_path(path, overwrite)?;
    let mut presets = if let Some(ids) = ids {
        if ids.is_empty() {
            return Err(LibraryError::InvalidValue(
                "the id list must not be empty".into(),
            ));
        }
        if ids.len() > MAX_PRESETS {
            return Err(LibraryError::TooLarge(format!(
                "at most {MAX_PRESETS} presets can be exported; select a subset"
            )));
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut selected = Vec::with_capacity(ids.len());
        for id in ids {
            if !seen.insert(id.clone()) {
                return Err(LibraryError::InvalidValue(
                    "the id list contains duplicates".into(),
                ));
            }
            selected.push(store::get(conn, &id)?);
        }
        selected
    } else {
        let total: u32 = conn
            .query_row("SELECT COUNT(*) FROM library_presets", [], |row| row.get(0))
            .map_err(sqlite)?;
        if total as usize > MAX_PRESETS {
            return Err(LibraryError::TooLarge(format!(
                "at most {MAX_PRESETS} presets can be exported; select a subset"
            )));
        }
        let (summaries, _) = store::list(conn, 0, u32::MAX)?;
        let mut selected = Vec::with_capacity(summaries.len());
        for summary in summaries {
            selected.push(store::get(conn, &summary.id)?);
        }
        selected
    };
    presets.sort_by(|left, right| {
        right
            .updated_at
            .cmp(&left.updated_at)
            .then_with(|| left.id.cmp(&right.id))
    });
    if presets.is_empty() {
        return Err(LibraryError::InvalidValue(
            "the library is empty; nothing to export".into(),
        ));
    }
    let envelope = Envelope {
        format: FORMAT.into(),
        version: VERSION,
        exported_at: now_timestamp(),
        presets: presets
            .into_iter()
            .map(|preset| PresetJson {
                id: Some(preset.id),
                name: preset.name,
                tone: preset.tone,
                source: preset.source,
                captured_at: preset.captured_at,
            })
            .collect(),
    };
    let bytes = serde_json::to_vec_pretty(&envelope)
        .map_err(|error| LibraryError::Serialization(error.to_string()))?;
    check_export_size(&bytes)?;
    let parent = path.parent().ok_or_else(|| {
        LibraryError::InvalidPath("the export path has no parent directory".into())
    })?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(io)?;
    temp.write_all(&bytes).map_err(io)?;
    temp.as_file().sync_all().map_err(io)?;
    if overwrite {
        temp.persist(path).map_err(|error| io(error.error))?;
    } else {
        temp.persist_noclobber(path).map_err(|error| {
            if error.error.kind() == std::io::ErrorKind::AlreadyExists {
                LibraryError::FileExists
            } else {
                io(error.error)
            }
        })?;
    }
    Ok(envelope.presets.len())
}

fn check_export_size(bytes: &[u8]) -> Result<(), LibraryError> {
    if bytes.len() as u64 > MAX_FILE_SIZE {
        return Err(LibraryError::TooLarge(
            "the export is larger than 16 MiB; select a subset".into(),
        ));
    }
    Ok(())
}

fn validate_export_path(path: &Path, overwrite: bool) -> Result<(), LibraryError> {
    if !path.is_absolute() {
        return Err(LibraryError::InvalidPath(
            "the export path must be absolute".into(),
        ));
    }
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err(LibraryError::InvalidPath(
                    "the export path must be a regular file, not a symlink or directory".into(),
                ));
            }
            if !overwrite {
                return Err(LibraryError::FileExists);
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(io(error)),
    }
    Ok(())
}

fn validate_import_path(path: &Path) -> Result<(), LibraryError> {
    if !path.is_absolute() {
        return Err(LibraryError::InvalidPath(
            "the import path must be absolute".into(),
        ));
    }
    let metadata = std::fs::symlink_metadata(path).map_err(io)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(LibraryError::InvalidPath(
            "the import path must be a regular file, not a symlink".into(),
        ));
    }
    if metadata.len() > MAX_FILE_SIZE {
        return Err(LibraryError::TooLarge(
            "the import file is larger than 16 MiB".into(),
        ));
    }
    Ok(())
}

fn valid_source(source: &LibrarySource) -> bool {
    (1..=64).contains(&source.device_id.chars().count())
        && source
            .device_name
            .as_ref()
            .is_none_or(|name| name.chars().count() <= 64)
        && source.bank <= 3
        && source.preset <= 4
}

fn io(error: std::io::Error) -> LibraryError {
    LibraryError::Io(error.to_string())
}

fn sqlite(error: rusqlite::Error) -> LibraryError {
    LibraryError::Sqlite(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::DbPath;
    use crate::library::store;
    use enya_client::LibrarySource;
    use enya_core::ToneState;
    use std::os::unix::fs::symlink;

    fn tone() -> ToneState {
        ToneState {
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

    fn envelope(presets: Vec<PresetJson>) -> Envelope {
        Envelope {
            format: "enya-preset-library".into(),
            version: 1,
            exported_at: "2026-11-29T12:00:00Z".into(),
            presets,
        }
    }

    fn preset(name: &str) -> PresetJson {
        PresetJson {
            id: Some("ignored".into()),
            name: name.into(),
            tone: tone(),
            source: Some(LibrarySource {
                device_id: "dev".into(),
                device_name: Some("ENYA_NEXG_SE".into()),
                bank: 1,
                preset: 0,
            }),
            captured_at: Some("2026-11-29T12:00:00Z".into()),
        }
    }

    fn write_json(dir: &std::path::Path, value: &Envelope) -> std::path::PathBuf {
        let path = dir.join("library.json");
        std::fs::write(&path, serde_json::to_vec(value).unwrap()).unwrap();
        path
    }

    #[test]
    fn import_round_trips_names_tones_and_source() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_json(dir.path(), &envelope(vec![preset("Solo"), preset("Lead")]));
        let (mut conn, _lock) = store::open(&DbPath::Memory).unwrap();
        let result = import(&mut conn, &path).unwrap();
        assert_eq!(result.imported, 2);
        assert_eq!(result.renamed, 0);
        let (presets, total) = store::list(&conn, 0, 10).unwrap();
        assert_eq!(total, 2);
        assert!(presets.iter().any(|preset| preset.name == "Lead"));
        let solo = presets
            .iter()
            .find(|preset| preset.name == "Solo")
            .expect("Solo in the list");
        let loaded = store::get(&conn, &solo.id).unwrap();
        assert_eq!(loaded.tone, tone());
        assert_eq!(loaded.source.unwrap().bank, 1);
        assert_eq!(loaded.captured_at.as_deref(), Some("2026-11-29T12:00:00Z"));
    }

    #[test]
    fn import_renames_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_json(dir.path(), &envelope(vec![preset("Solo"), preset("Solo")]));
        let (mut conn, _lock) = store::open(&DbPath::Memory).unwrap();
        let result = import(&mut conn, &path).unwrap();
        assert_eq!(result.imported, 2);
        assert_eq!(result.renamed, 1);
        let (presets, _) = store::list(&conn, 0, 10).unwrap();
        assert!(presets.iter().any(|preset| preset.name == "Solo 2"));
    }

    #[test]
    fn import_rejects_an_empty_preset_list() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_json(dir.path(), &envelope(Vec::new()));
        let (mut conn, _lock) = store::open(&DbPath::Memory).unwrap();
        assert!(matches!(
            import(&mut conn, &path),
            Err(LibraryError::InvalidFormat(_))
        ));
    }

    #[test]
    fn import_rejects_malformed_json() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broken.json");
        std::fs::write(&path, b"{\"format\": ").unwrap();
        let (mut conn, _lock) = store::open(&DbPath::Memory).unwrap();
        assert!(matches!(
            import(&mut conn, &path),
            Err(LibraryError::InvalidFormat(_))
        ));
    }

    #[test]
    fn import_rejects_a_bad_format_or_version() {
        let dir = tempfile::tempdir().unwrap();
        let mut value = envelope(vec![preset("Solo")]);
        value.format = "other".into();
        let path = write_json(dir.path(), &value);
        let (mut conn, _lock) = store::open(&DbPath::Memory).unwrap();
        assert!(matches!(
            import(&mut conn, &path),
            Err(LibraryError::InvalidFormat(_))
        ));

        let mut value = envelope(vec![preset("Solo")]);
        value.version = 2;
        let path = write_json(dir.path(), &value);
        assert!(matches!(
            import(&mut conn, &path),
            Err(LibraryError::InvalidFormat(_))
        ));
    }

    #[test]
    fn import_rejects_an_incomplete_tone_and_rolls_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut second = preset("Lead");
        second.tone.comp = None;
        let path = write_json(dir.path(), &envelope(vec![preset("Solo"), second]));
        let (mut conn, _lock) = store::open(&DbPath::Memory).unwrap();
        assert!(matches!(
            import(&mut conn, &path),
            Err(LibraryError::IncompleteTone)
        ));
        let (_, total) = store::list(&conn, 0, 10).unwrap();
        assert_eq!(total, 0);
    }

    #[test]
    fn import_rolls_back_when_a_later_name_cannot_be_allocated() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_json(dir.path(), &envelope(vec![preset("Solo"), preset("Solo")]));
        let (mut conn, _lock) = store::open(&DbPath::Memory).unwrap();
        for index in 1..=998u32 {
            let name = if index == 1 {
                "Solo".to_string()
            } else {
                format!("Solo {index}")
            };
            conn.execute(
                "INSERT INTO library_presets (id, name, tone_json, created_at, updated_at)
                 VALUES (?1, ?2, '{}', '2026-11-29T12:00:00Z', '2026-11-29T12:00:00Z')",
                rusqlite::params![uuid::Uuid::new_v4().to_string(), name],
            )
            .unwrap();
        }
        assert!(matches!(
            import(&mut conn, &path),
            Err(LibraryError::TooManyNames)
        ));
        let (_, total) = store::list(&conn, 0, 10).unwrap();
        assert_eq!(total, 998, "the first insert must be rolled back");
    }

    #[test]
    fn import_rejects_an_invalid_name() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_json(dir.path(), &envelope(vec![preset("")]));
        let (mut conn, _lock) = store::open(&DbPath::Memory).unwrap();
        assert!(matches!(
            import(&mut conn, &path),
            Err(LibraryError::InvalidName(_))
        ));
    }

    #[test]
    fn import_drops_invalid_source_and_captured_at() {
        let dir = tempfile::tempdir().unwrap();
        let mut value = preset("Solo");
        value.source = Some(LibrarySource {
            device_id: String::new(),
            device_name: None,
            bank: 9,
            preset: 9,
        });
        value.captured_at = Some("yesterday".into());
        let path = write_json(dir.path(), &envelope(vec![value]));
        let (mut conn, _lock) = store::open(&DbPath::Memory).unwrap();
        import(&mut conn, &path).unwrap();
        let (presets, _) = store::list(&conn, 0, 10).unwrap();
        assert!(presets[0].source.is_none());
        assert!(presets[0].captured_at.is_none());
    }

    #[test]
    fn import_rejects_a_relative_path() {
        let (mut conn, _lock) = store::open(&DbPath::Memory).unwrap();
        assert!(matches!(
            import(&mut conn, std::path::Path::new("library.json")),
            Err(LibraryError::InvalidPath(_))
        ));
    }

    #[test]
    fn import_rejects_a_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let target = write_json(dir.path(), &envelope(vec![preset("Solo")]));
        let link = dir.path().join("link.json");
        symlink(&target, &link).unwrap();
        let (mut conn, _lock) = store::open(&DbPath::Memory).unwrap();
        assert!(matches!(
            import(&mut conn, &link),
            Err(LibraryError::InvalidPath(_))
        ));
    }

    #[test]
    fn import_rejects_a_file_over_sixteen_mib() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.json");
        std::fs::File::create(&path)
            .unwrap()
            .set_len(16 * 1024 * 1024 + 1)
            .unwrap();
        let (mut conn, _lock) = store::open(&DbPath::Memory).unwrap();
        assert!(matches!(
            import(&mut conn, &path),
            Err(LibraryError::TooLarge(_))
        ));
    }

    #[test]
    fn import_rejects_more_than_two_thousand_presets() {
        let dir = tempfile::tempdir().unwrap();
        let presets = (0..2001)
            .map(|index| preset(&format!("P{index}")))
            .collect();
        let path = write_json(dir.path(), &envelope(presets));
        let (mut conn, _lock) = store::open(&DbPath::Memory).unwrap();
        assert!(matches!(
            import(&mut conn, &path),
            Err(LibraryError::TooLarge(_))
        ));
    }

    fn insert_preset(conn: &mut rusqlite::Connection, name: &str) -> enya_client::LibraryPreset {
        store::insert(
            conn,
            NewLibraryPreset {
                name: name.into(),
                tone: tone(),
                source: None,
                captured_at: Some("2026-11-29T12:00:00Z".into()),
            },
        )
        .unwrap()
    }

    #[test]
    fn export_all_round_trips_through_import() {
        let dir = tempfile::tempdir().unwrap();
        let (mut conn, _lock) = store::open(&DbPath::Memory).unwrap();
        insert_preset(&mut conn, "Solo");
        let source = LibrarySource {
            device_id: "dev".into(),
            device_name: Some("ENYA_NEXG_SE".into()),
            bank: 2,
            preset: 3,
        };
        store::insert(
            &conn,
            NewLibraryPreset {
                name: "Lead".into(),
                tone: tone(),
                source: Some(source.clone()),
                captured_at: Some("2026-11-29T12:00:00Z".into()),
            },
        )
        .unwrap();
        let path = dir.path().join("all.json");
        assert_eq!(export(&conn, &path, None, false).unwrap(), 2);

        let (mut second, _lock) = store::open(&DbPath::Memory).unwrap();
        let result = import(&mut second, &path).unwrap();
        assert_eq!(result.imported, 2);
        assert_eq!(result.renamed, 0);
        let (presets, _) = store::list(&second, 0, 10).unwrap();
        let lead = presets
            .iter()
            .find(|preset| preset.name == "Lead")
            .expect("Lead after import");
        let loaded = store::get(&second, &lead.id).unwrap();
        assert_eq!(loaded.name, "Lead");
        assert_eq!(loaded.tone, tone());
        assert_eq!(loaded.source, Some(source));
        assert_eq!(loaded.captured_at.as_deref(), Some("2026-11-29T12:00:00Z"));
    }

    #[test]
    fn export_selected_ids_only() {
        let dir = tempfile::tempdir().unwrap();
        let (mut conn, _lock) = store::open(&DbPath::Memory).unwrap();
        let solo = insert_preset(&mut conn, "Solo");
        insert_preset(&mut conn, "Lead");
        let path = dir.path().join("one.json");
        assert_eq!(
            export(&conn, &path, Some(vec![solo.id.clone()]), false).unwrap(),
            1
        );
        let value: Envelope = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(value.presets.len(), 1);
        assert_eq!(value.presets[0].name, "Solo");
    }

    #[test]
    fn export_rejects_a_bundle_over_sixteen_mib() {
        let bytes = vec![0u8; MAX_FILE_SIZE as usize + 1];
        assert!(matches!(
            check_export_size(&bytes),
            Err(LibraryError::TooLarge(_))
        ));
    }

    #[test]
    fn export_reports_io_errors() {
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("blocker");
        std::fs::write(&blocker, b"x").unwrap();
        let (mut conn, _lock) = store::open(&DbPath::Memory).unwrap();
        insert_preset(&mut conn, "Solo");
        let error = export(&conn, &blocker.join("out.json"), None, false).unwrap_err();
        assert!(matches!(error, LibraryError::Io(_)));
    }

    #[test]
    fn export_orders_by_updated_at_desc_then_id_asc() {
        let dir = tempfile::tempdir().unwrap();
        let (conn, _lock) = store::open(&DbPath::Memory).unwrap();
        let tone_json = serde_json::to_string(&tone()).unwrap();
        for (id, updated) in [
            ("b", "2026-11-29T12:00:00Z"),
            ("a", "2026-11-29T12:00:00Z"),
            ("c", "2026-11-29T11:00:00Z"),
        ] {
            conn.execute(
                "INSERT INTO library_presets (id, name, tone_json, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?4)",
                rusqlite::params![id, format!("Preset {id}"), &tone_json, updated],
            )
            .unwrap();
        }
        let path = dir.path().join("ordered.json");
        export(&conn, &path, None, false).unwrap();
        let value: Envelope = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            value
                .presets
                .iter()
                .map(|preset| preset.id.as_deref().unwrap_or_default())
                .collect::<Vec<_>>(),
            vec!["a", "b", "c"]
        );
    }

    #[test]
    fn export_rejects_empty_and_duplicate_ids() {
        let dir = tempfile::tempdir().unwrap();
        let (mut conn, _lock) = store::open(&DbPath::Memory).unwrap();
        let solo = insert_preset(&mut conn, "Solo");
        let path = dir.path().join("out.json");
        assert!(matches!(
            export(&conn, &path, Some(Vec::new()), false),
            Err(LibraryError::InvalidValue(_))
        ));
        assert!(matches!(
            export(&conn, &path, Some(vec![solo.id.clone(), solo.id]), false),
            Err(LibraryError::InvalidValue(_))
        ));
    }

    #[test]
    fn export_rejects_an_unknown_id() {
        let dir = tempfile::tempdir().unwrap();
        let (conn, _lock) = store::open(&DbPath::Memory).unwrap();
        let path = dir.path().join("out.json");
        assert!(matches!(
            export(&conn, &path, Some(vec!["missing".into()]), false),
            Err(LibraryError::NotFound)
        ));
    }

    #[test]
    fn export_refuses_to_replace_an_existing_file_without_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let (mut conn, _lock) = store::open(&DbPath::Memory).unwrap();
        insert_preset(&mut conn, "Solo");
        let path = dir.path().join("out.json");
        std::fs::write(&path, b"old").unwrap();
        assert!(matches!(
            export(&conn, &path, None, false),
            Err(LibraryError::FileExists)
        ));
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
    }

    #[test]
    fn export_replaces_an_existing_file_with_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let (mut conn, _lock) = store::open(&DbPath::Memory).unwrap();
        insert_preset(&mut conn, "Solo");
        let path = dir.path().join("out.json");
        std::fs::write(&path, b"old").unwrap();
        assert_eq!(export(&conn, &path, None, true).unwrap(), 1);
        let value: Envelope = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(value.presets.len(), 1);
    }

    #[test]
    fn export_rejects_a_symlink_or_a_directory() {
        let dir = tempfile::tempdir().unwrap();
        let (mut conn, _lock) = store::open(&DbPath::Memory).unwrap();
        insert_preset(&mut conn, "Solo");
        let target = dir.path().join("target.json");
        std::fs::write(&target, b"old").unwrap();
        let link = dir.path().join("link.json");
        symlink(&target, &link).unwrap();
        assert!(matches!(
            export(&conn, &link, None, true),
            Err(LibraryError::InvalidPath(_))
        ));
        assert!(matches!(
            export(&conn, dir.path(), None, true),
            Err(LibraryError::InvalidPath(_))
        ));
    }

    #[test]
    fn export_rejects_a_relative_path() {
        let (conn, _lock) = store::open(&DbPath::Memory).unwrap();
        assert!(matches!(
            export(&conn, std::path::Path::new("out.json"), None, false),
            Err(LibraryError::InvalidPath(_))
        ));
    }

    #[test]
    fn export_rejects_more_than_two_thousand_presets() {
        let dir = tempfile::tempdir().unwrap();
        let (mut conn, _lock) = store::open(&DbPath::Memory).unwrap();
        let transaction = conn.transaction().unwrap();
        for index in 0..2001 {
            transaction
                .execute(
                    "INSERT INTO library_presets (id, name, tone_json, created_at, updated_at)
                     VALUES (?1, ?2, ?3, '2026-11-29T12:00:00Z', '2026-11-29T12:00:00Z')",
                    rusqlite::params![
                        format!("id-{index}"),
                        format!("P{index}"),
                        serde_json::to_string(&tone()).unwrap()
                    ],
                )
                .unwrap();
        }
        transaction.commit().unwrap();
        let path = dir.path().join("out.json");
        assert!(matches!(
            export(&conn, &path, None, false),
            Err(LibraryError::TooLarge(_))
        ));
    }

    #[test]
    fn export_rejects_an_empty_library() {
        let dir = tempfile::tempdir().unwrap();
        let (conn, _lock) = store::open(&DbPath::Memory).unwrap();
        let path = dir.path().join("out.json");
        assert!(matches!(
            export(&conn, &path, None, false),
            Err(LibraryError::InvalidValue(_))
        ));
        assert!(!path.exists());
    }

    #[test]
    fn export_rejects_an_incomplete_stored_tone() {
        let dir = tempfile::tempdir().unwrap();
        let (conn, _lock) = store::open(&DbPath::Memory).unwrap();
        conn.execute(
            "INSERT INTO library_presets (id, name, tone_json, created_at, updated_at)
             VALUES ('id', 'Solo', '{}', '2026-11-29T12:00:00Z', '2026-11-29T12:00:00Z')",
            [],
        )
        .unwrap();
        let path = dir.path().join("out.json");
        assert!(matches!(
            export(&conn, &path, None, false),
            Err(LibraryError::IncompleteTone)
        ));
        assert!(!path.exists());
    }
}
