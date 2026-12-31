//! The writer locks one live workout, never a finished activity. Only an
//! explicit pre-mutation handoff may run a second writer in Bun.
use crate::{live_workout::canonical_document, nutrition::js_trim};
use serde_json::Value;

fn text(s: &str, max: usize) -> bool {
    !s.is_empty() && !s.contains('\0') && s == js_trim(s) && s.encode_utf16().count() <= max
}

/// A complete, normalized save. The app's writer checks the same.
pub(crate) fn valid_draft(value: &Value) -> Option<()> {
    let fields = value.as_object()?;
    let client = fields.get("clientId")?.as_str()?;
    (fields.len() == 5
        && (1..=i32::MAX as u64).contains(&fields.get("version")?.as_u64()?)
        && text(fields.get("title")?.as_str()?, 200)
        && match fields.get("notes")? {
            Value::Null => true,
            Value::String(notes) => text(notes, 4000),
            _ => false,
        }
        && (8..=80).contains(&client.encode_utf16().count())
        && !client.contains('\0')
        && canonical_document(fields.get("document")?))
    .then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const ID: &str = "e52166cd-2ed3-44d7-bbe6-a5bf4f238bf7";
    fn input() -> Value {
        json!({"clientId":"from-web","version":1,"title":"Day","notes":null,
               "document":{"exercises":[],"rest":null,"notice":null,"defaultRestSec":null}})
    }
    #[test]
    fn save_requires_a_full_normalized_document_for_the_path() {
        assert!(valid_draft(&input()).is_some());
        for (field, bad) in [
            ("title", json!(" A")),
            ("version", json!(0)),
            ("clientId", json!("short")),
            ("notes", json!("😀".repeat(2001))),
            ("document", json!({"exercises":[]})),
            ("activityId", json!(ID)),
        ] {
            let mut raw = input();
            raw[field] = bad;
            assert!(valid_draft(&raw).is_none());
        }
        let mut raw = input();
        raw["document"]["defaultRestSec"] = json!(14);
        assert!(valid_draft(&raw).is_none());
    }
}
