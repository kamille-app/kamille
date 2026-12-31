//! Feed workout selection for the website and the app. The caller reads only these IDs (after another
//! access check), resolves avatars and merges provider-specific updates.
use crate::{pagination::is_timestamp, parse_uuid};
use uuid::Uuid;

pub(crate) struct Position {
    pub(crate) start: Option<String>,
    pub(crate) created: String,
    pub(crate) id: Uuid,
}
impl Position {
    // Accept the microsecond wall times emitted by the website. Bun retains
    // compatibility with alternate legacy encodings and media-only pages.
    pub(crate) fn canonical(start: Option<String>, created: String, id: &str) -> Option<Self> {
        let canonical = |s: &str| {
            s.len() == 26
                && s.as_bytes()[10] == b' '
                && s.as_bytes()[19] == b'.'
                && is_timestamp(s)
                && s.as_bytes()[20..].iter().all(u8::is_ascii_digit)
        };
        (canonical(&created) && start.as_deref().is_none_or(canonical)).then_some(())?;
        Some(Self {
            start,
            created,
            id: parse_uuid(id)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "ae2166cd-2ed3-44d7-bbe6-a5bf4f238bf7";
    #[test]
    fn preserves_null_start_times_and_microsecond_ties() {
        let stamp = "2026-12-27 13:14:15.123456";
        let position =
            |s: Option<&str>, c: &str| Position::canonical(s.map(str::to_owned), c.to_owned(), ID);
        let first = position(None, stamp).unwrap();
        assert_eq!(first.start, None);
        assert_eq!(first.created, stamp);
        let second = position(Some(stamp), stamp).unwrap();
        assert_eq!(second.start.as_deref(), Some(stamp));
        assert!(position(None, "2026-02-29 12:10:00.123456").is_none());
        assert!(position(None, "2026-12-27T13:14:15.123Z").is_none());
    }
}
