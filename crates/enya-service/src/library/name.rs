use rusqlite::Connection;

use super::LibraryError;

pub(crate) fn validate_name(name: &str) -> Result<(), LibraryError> {
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > 16 {
        return Err(LibraryError::InvalidName(
            "name must be 1 to 16 bytes".into(),
        ));
    }
    if !bytes.iter().all(|byte| (0x20..=0x7E).contains(byte)) {
        return Err(LibraryError::InvalidName(
            "name must be printable ASCII".into(),
        ));
    }
    if name.starts_with(' ') || name.ends_with(' ') {
        return Err(LibraryError::InvalidName(
            "name must not have leading or trailing spaces".into(),
        ));
    }
    Ok(())
}

pub(crate) fn unique_name(conn: &Connection, base: &str) -> Result<String, LibraryError> {
    if !name_taken(conn, base)? {
        return Ok(base.to_string());
    }
    for suffix in 2..=999 {
        let suffix = format!(" {suffix}");
        let max_base = 16 - suffix.len();
        let truncated: String = base.chars().take(max_base).collect();
        let candidate = format!("{}{}", truncated.trim_end(), suffix);
        if !name_taken(conn, &candidate)? {
            return Ok(candidate);
        }
    }
    Err(LibraryError::TooManyNames)
}

fn name_taken(conn: &Connection, name: &str) -> Result<bool, LibraryError> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM library_presets WHERE name = ?1)",
        [name],
        |row| row.get(0),
    )
    .map_err(|error| LibraryError::Sqlite(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::DbPath;
    use crate::library::store;

    #[test]
    fn name_rules_match_a_guitar_slot() {
        assert!(validate_name("Solo").is_ok());
        assert!(validate_name("1234567890abcdef").is_ok());
        assert!(matches!(
            validate_name(""),
            Err(LibraryError::InvalidName(_))
        ));
        assert!(matches!(
            validate_name("1234567890abcdefg"),
            Err(LibraryError::InvalidName(_))
        ));
        assert!(matches!(
            validate_name(" Solo"),
            Err(LibraryError::InvalidName(_))
        ));
        assert!(matches!(
            validate_name("Solo "),
            Err(LibraryError::InvalidName(_))
        ));
        assert!(matches!(
            validate_name("Solo\n"),
            Err(LibraryError::InvalidName(_))
        ));
    }

    #[test]
    fn unique_name_uses_the_first_free_suffix() {
        let (conn, _lock) = store::open(&DbPath::Memory).unwrap();
        assert_eq!(unique_name(&conn, "Solo").unwrap(), "Solo");
        insert_name(&conn, "Solo");
        assert_eq!(unique_name(&conn, "Solo").unwrap(), "Solo 2");
        insert_name(&conn, "Solo 2");
        assert_eq!(unique_name(&conn, "Solo").unwrap(), "Solo 3");
    }

    #[test]
    fn unique_name_truncates_a_sixteen_character_base() {
        let (conn, _lock) = store::open(&DbPath::Memory).unwrap();
        insert_name(&conn, "1234567890abcdef");
        assert_eq!(
            unique_name(&conn, "1234567890abcdef").unwrap(),
            "1234567890abcd 2"
        );
    }

    #[test]
    fn unique_name_reports_too_many_names() {
        let (conn, _lock) = store::open(&DbPath::Memory).unwrap();
        insert_name(&conn, "Base");
        for suffix in 2..=999 {
            insert_name(&conn, &format!("Base {suffix}"));
        }
        assert!(matches!(
            unique_name(&conn, "Base"),
            Err(LibraryError::TooManyNames)
        ));
    }

    fn insert_name(conn: &rusqlite::Connection, name: &str) {
        conn.execute(
            "INSERT INTO library_presets (id, name, tone_json, created_at, updated_at)
             VALUES (?1, ?2, '{}', '2026-11-29T12:00:00Z', '2026-11-29T12:00:00Z')",
            rusqlite::params![uuid::Uuid::new_v4().to_string(), name],
        )
        .unwrap();
    }
}
