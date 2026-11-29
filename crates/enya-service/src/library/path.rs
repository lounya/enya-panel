use std::path::{Path, PathBuf};

use super::LibraryError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DbPath {
    File(PathBuf),
    Memory,
}

pub(crate) fn resolve_db_path(explicit: Option<PathBuf>) -> Result<DbPath, LibraryError> {
    resolve_db_path_with(explicit, |name| {
        std::env::var(name).ok().filter(|value| !value.is_empty())
    })
}

pub(crate) fn resolve_db_path_with(
    explicit: Option<PathBuf>,
    env: impl Fn(&str) -> Option<String>,
) -> Result<DbPath, LibraryError> {
    if let Some(path) = explicit {
        if path == Path::new(":memory:") {
            return Ok(DbPath::Memory);
        }
        if !path.is_absolute() {
            return Err(LibraryError::InvalidPath(
                "--db-path must be absolute".into(),
            ));
        }
        return Ok(DbPath::File(path));
    }
    if let Some(path) = env("ENYA_DB_PATH")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
    {
        return Ok(DbPath::File(path));
    }
    if let Some(dir) = env("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
    {
        return Ok(DbPath::File(dir.join("enya-panel").join("enya.sqlite3")));
    }
    if let Some(home) = env("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
    {
        return Ok(DbPath::File(
            home.join(".local")
                .join("share")
                .join("enya-panel")
                .join("enya.sqlite3"),
        ));
    }
    Err(LibraryError::Unavailable(
        "no absolute database path could be resolved".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + 'static {
        let map: BTreeMap<String, String> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        move |name| map.get(name).cloned()
    }

    #[test]
    fn explicit_absolute_file_wins() {
        let path = PathBuf::from("/tmp/enya.sqlite3");
        assert_eq!(
            resolve_db_path_with(Some(path.clone()), env(&[])).unwrap(),
            DbPath::File(path)
        );
    }

    #[test]
    fn explicit_memory_is_memory() {
        assert_eq!(
            resolve_db_path_with(Some(PathBuf::from(":memory:")), env(&[])).unwrap(),
            DbPath::Memory
        );
    }

    #[test]
    fn explicit_relative_is_invalid_path() {
        let error =
            resolve_db_path_with(Some(PathBuf::from("enya.sqlite3")), env(&[])).unwrap_err();
        assert!(matches!(error, LibraryError::InvalidPath(_)));
    }

    #[test]
    fn env_absolute_wins_over_xdg() {
        let resolved = resolve_db_path_with(
            None,
            env(&[
                ("ENYA_DB_PATH", "/tmp/env.sqlite3"),
                ("XDG_DATA_HOME", "/tmp/xdg"),
            ]),
        )
        .unwrap();
        assert_eq!(resolved, DbPath::File(PathBuf::from("/tmp/env.sqlite3")));
    }

    #[test]
    fn relative_env_is_ignored() {
        let resolved = resolve_db_path_with(
            None,
            env(&[
                ("ENYA_DB_PATH", "env.sqlite3"),
                ("XDG_DATA_HOME", "/tmp/xdg"),
            ]),
        )
        .unwrap();
        assert_eq!(
            resolved,
            DbPath::File(PathBuf::from("/tmp/xdg/enya-panel/enya.sqlite3"))
        );
    }

    #[test]
    fn relative_xdg_is_ignored() {
        let resolved = resolve_db_path_with(
            None,
            env(&[("XDG_DATA_HOME", "xdg"), ("HOME", "/home/test")]),
        )
        .unwrap();
        assert_eq!(
            resolved,
            DbPath::File(PathBuf::from(
                "/home/test/.local/share/enya-panel/enya.sqlite3"
            ))
        );
    }

    #[test]
    fn home_fallback_is_used() {
        let resolved = resolve_db_path_with(None, env(&[("HOME", "/home/test")])).unwrap();
        assert_eq!(
            resolved,
            DbPath::File(PathBuf::from(
                "/home/test/.local/share/enya-panel/enya.sqlite3"
            ))
        );
    }

    #[test]
    fn no_source_is_unavailable() {
        let error = resolve_db_path_with(None, env(&[])).unwrap_err();
        assert!(matches!(error, LibraryError::Unavailable(_)));
    }

    #[test]
    fn relative_home_is_ignored() {
        let error = resolve_db_path_with(None, env(&[("HOME", "home/test")])).unwrap_err();
        assert!(matches!(error, LibraryError::Unavailable(_)));
    }

    #[test]
    fn library_error_reasons_are_stable() {
        assert_eq!(LibraryError::NotFound.reason(), "library.not_found");
        assert_eq!(LibraryError::NameTaken.reason(), "library.name_taken");
        assert_eq!(
            LibraryError::IncompleteTone.reason(),
            "library.incomplete_tone"
        );
        assert_eq!(LibraryError::NewerSchema.reason(), "library.newer_schema");
        assert_eq!(LibraryError::Locked.reason(), "library.locked");
        assert_eq!(LibraryError::Io("x".into()).reason(), "library.io");
        assert_eq!(
            LibraryError::Sqlite("x".into()).reason(),
            "library.unavailable"
        );
    }
}
