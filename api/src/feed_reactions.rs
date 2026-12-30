//! Web feed reactions. Bind the signed path to a single command before
//! claiming it. Validate the entire result before committing or notifying.
use chrono::{Datelike, NaiveDate, Weekday};
use uuid::Uuid;

// The public key parser accepts lowercase, hyphenated UUIDs regardless
// of version. Decode only colons, never arbitrary or double escapes.
pub(crate) fn update_key(raw: &str) -> Option<String> {
    let key = raw.replace("%3A", ":").replace("%3a", ":");
    let parts: Vec<_> = key.split(':').collect();
    let id = match parts.as_slice() {
        ["book", id, "started" | "finished"] | ["watch-log" | "spotify-playlist", id] => *id,
        [kind @ ("watch-episodes" | "github-week"), id, day] => {
            let date = day.parse::<NaiveDate>().ok()?;
            if !(0..=9999).contains(&date.year())
                || date.to_string() != *day
                || (*kind == "github-week" && date.weekday() != Weekday::Mon)
            {
                return None;
            }
            *id
        }
        _ => return None,
    };
    (Uuid::parse_str(id).ok()?.to_string() == id).then_some(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "6b5bcb49-25da-495c-85ca-b3249b866139";
    #[test]
    fn only_canonical_update_keys() {
        for good in [
            format!("book%3A{ID}%3astarted"),
            format!("watch-log:{ID}"),
            format!("watch-episodes:{ID}:2024-02-29"),
            format!("github-week:{ID}:2026-01-05"),
            format!("spotify-playlist:{ID}"),
        ] {
            assert!(update_key(&good).is_some())
        }
        for bad in [
            format!("book%253A{ID}:started"),
            format!("book:{ID}:stopped"),
            format!("watch-log:{}", ID.to_uppercase()),
            format!("watch-episodes:{ID}:2025-02-29"),
            format!("github-week:{ID}:2026-01-06"),
        ] {
            assert!(update_key(&bad).is_none())
        }
    }
}
