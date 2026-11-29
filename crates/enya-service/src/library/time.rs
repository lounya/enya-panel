use time::macros::format_description;

const TIMESTAMP: &[time::format_description::FormatItem<'static>] =
    format_description!("[year]-[month]-[day]T[hour]:[minute]:[second]Z");

pub(crate) fn now_timestamp() -> String {
    time::OffsetDateTime::now_utc()
        .format(TIMESTAMP)
        .expect("the fixed timestamp format is valid")
}

pub(crate) fn parse_timestamp(value: &str) -> Option<String> {
    if value.len() != 20 {
        return None;
    }
    let parsed = time::PrimitiveDateTime::parse(value, TIMESTAMP).ok()?;
    parsed.format(TIMESTAMP).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamp_is_fixed_width_utc() {
        let now = now_timestamp();
        assert_eq!(now.len(), 20);
        assert!(now.ends_with('Z'));
        assert_eq!(parse_timestamp(&now), Some(now));
    }

    #[test]
    fn timestamp_rejects_offsets_and_bad_dates() {
        assert_eq!(parse_timestamp("2026-11-29T12:00:00+00:00"), None);
        assert_eq!(parse_timestamp("2026-13-01T00:00:00Z"), None);
        assert_eq!(parse_timestamp("2026-11-29T12:00:00"), None);
    }
}
