//! Create or replace an owned web routine. The gateway normalizes the editor
//! fields; the signed command never supplies exercise names or tracking rules.
use crate::{nutrition::js_trim, parse_uuid};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Routine {
    id: String,
    name: String,
    notes: Option<String>,
    exercises: Vec<Exercise>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Exercise {
    exercise_id: String,
    rest_seconds: Option<u32>,
    notes: Option<String>,
    superset_id: Option<u32>,
    sets: Vec<Set>,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Set {
    set_type: Option<String>,
    reps: Option<u32>,
    rep_range_start: Option<u32>,
    rep_range_end: Option<u32>,
    weight_kg: Option<String>,
    duration_sec: Option<u32>,
    distance_m: Option<u32>,
}

fn valid_text(s: &str, max: usize) -> bool {
    !s.is_empty() && !s.contains('\0') && js_trim(s) == s && s.encode_utf16().count() <= max
}
pub(crate) fn weight(s: &str) -> bool {
    let Some((whole, frac)) = s.split_once('.') else {
        return false;
    };
    frac.len() == 2
        && frac.bytes().all(|b| b.is_ascii_digit())
        && whole
            .parse::<u32>()
            .is_ok_and(|n| n.to_string() == whole && (n < 1000 || (n == 1000 && frac == "00")))
}
impl Set {
    fn valid(&self) -> bool {
        matches!(
            self.set_type.as_deref(),
            None | Some("warmup" | "dropset" | "failure")
        ) && self.reps.is_none_or(|v| v <= 1000)
            && match (self.rep_range_start, self.rep_range_end) {
                (None, None) => true,
                (Some(a), Some(b)) => a <= b && b <= 1000,
                _ => false,
            }
            && self.weight_kg.as_deref().is_none_or(weight)
            && self.duration_sec.is_none_or(|v| v <= 86400)
            && self.distance_m.is_none_or(|v| v <= 200_000)
    }
}

/// A complete routine and its ID.
pub(crate) fn draft(bytes: &[u8]) -> Option<(Uuid, Value)> {
    if !bytes.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let input: Routine = serde_json::from_slice(bytes).ok()?;
    let id = parse_uuid(&input.id)?;
    if id.to_string() != input.id
        || !valid_text(&input.name, 200)
        || !input.notes.as_deref().is_none_or(|n| valid_text(n, 4000))
        || input.exercises.len() > 40
        || input.exercises.iter().map(|e| e.sets.len()).sum::<usize>() > 200
    {
        return None;
    }
    for e in &input.exercises {
        if parse_uuid(&e.exercise_id)?.to_string() != e.exercise_id
            || e.sets.len() > 30
            || !e.sets.iter().all(Set::valid)
            || e.rest_seconds.is_some_and(|v| v > 86400)
            || e.superset_id.is_some_and(|v| v > 999)
            || !e.notes.as_deref().is_none_or(|n| valid_text(n, 4000))
        {
            return None;
        }
    }
    // Reject positional arrays and omitted nullable fields before a replacement
    // could erase saved notes or sets.
    let mut draft = serde_json::to_value(input).ok()?;
    if draft != serde_json::from_slice::<Value>(bytes).ok()? {
        return None;
    }
    draft.as_object_mut()?.remove("id");
    Some((id, draft))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const ID: &str = "69c6d042-c2b4-402a-b183-8c6ef7628918";
    fn set() -> Value {
        json!({"setType":null,"reps":10,"repRangeStart":null,"repRangeEnd":null,"weightKg":"12.00","durationSec":null,"distanceM":0})
    }
    fn draft() -> Value {
        json!({"id":ID,"name":"A","notes":null,"exercises":[{"exerciseId":ID,"sets":[set()],"notes":null,"supersetId":null,"restSeconds":90}]})
    }
    fn valid(d: Value) -> bool {
        super::draft(d.to_string().as_bytes()).is_some()
    }
    #[test]
    fn requires_complete_normalized_input() {
        assert!(valid(draft()));
        let mut v = draft();
        v["exercises"][0].as_object_mut().unwrap().remove("notes");
        assert!(!valid(v));
        for (field, value) in [
            ("repRangeEnd", json!(8)),
            ("setType", json!("normal")),
            ("weightKg", json!("1000.01")),
            ("weightKg", json!("1e2")),
            ("weightKg", json!(25)),
            ("reps", json!(-1)),
            ("distanceM", json!(200001)),
        ] {
            let mut v = draft();
            v["exercises"][0]["sets"][0][field] = value;
            assert!(!valid(v));
        }
    }
    #[test]
    fn bounds_full_document() {
        let mut v = draft();
        v["notes"] = json!("😀".repeat(2000));
        assert!(valid(v.clone()));
        v["notes"] = json!("😀".repeat(2001));
        assert!(!valid(v));
        let mut v = draft();
        v["exercises"][0]["sets"] = json!(vec![set(); 30]);
        let exercise = v["exercises"][0].clone();
        v["exercises"] = json!(vec![exercise; 7]);
        assert!(!valid(v));
    }
}
