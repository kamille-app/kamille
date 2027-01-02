//! Convert Hardcover's snapshots to the same representation used by existing
//! reading_links. Sync timestamps alone don't identify a changed read.
use super::super::{number, text};
use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use serde_json::{Value, json};

const STATUS: [&str; 6] = [
    "want_to_read",
    "currently_reading",
    "read",
    "paused",
    "did_not_finish",
    "ignored",
];
const PRIVACY: [&str; 3] = ["public", "followers", "private"];
const ENTRY: [(&str, &str); 7] = [
    ("status", "status_id"),
    ("rating", "rating"),
    ("review", "review_markdown"),
    ("reviewHasSpoilers", "review_has_spoilers"),
    ("privateNotes", "private_notes"),
    ("visibility", "privacy_setting_id"),
    ("addedOn", "date_added"),
];
const SESSION: [(&str, &str); 7] = [
    ("startedOn", "started_at"),
    ("finishedOn", "finished_at"),
    ("finishPrecision", "finished_at_precision"),
    ("progressPages", "progress_pages"),
    ("progressSeconds", "progress_seconds"),
    ("progressPercent", "progress"),
    ("editionId", "edition_id"),
];

pub(super) fn id(v: &Value) -> Option<i32> {
    i32::try_from(number(v)?).ok().filter(|n| *n > 0)
}
fn day(v: &Value) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text(v)?.get(..10)?, "%Y-%m-%d").ok()
}
fn num(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| text(v)?.parse().ok())
        .filter(|x| x.is_finite())
}
fn int(v: &Value) -> Option<i32> {
    i32::try_from(v.as_i64().or_else(|| text(v)?.parse().ok())?)
        .ok()
        .filter(|n| *n >= 0)
}
fn words(v: &Value) -> Option<String> {
    Some(text(v)?.chars().take(20_000).collect())
}
fn index(list: &[&str], v: &Value) -> Option<usize> {
    list.iter().position(|&k| v == k).map(|n| n + 1)
}
pub(super) fn entry(v: &Value) -> Option<Value> {
    let status = STATUS.get(id(&v["status_id"])? as usize - 1)?;
    let visibility = match v["privacy_setting_id"].as_i64() {
        Some(1) => "public",
        Some(2) => "followers",
        _ => "private",
    };
    let rating = num(&v["rating"])
        .filter(|x| (0.5..=5.0).contains(x) && ((x * 2.).round() / 2. - x).abs() <= 1e-6)
        .map(|x| (x * 2.).round() / 2.);
    let review = if v["review_markdown"].is_null() {
        &v["review"]
    } else {
        &v["review_markdown"]
    };
    Some(
        json!({"status":status,"rating":rating,"review":words(review),"reviewHasSpoilers":v["review_has_spoilers"]==true,
 "privateNotes":words(&v["private_notes"]),"owned":v["owned"]==true,"visibility":visibility,
 "addedOn":day(&v["date_added"]).unwrap_or(DateTime::<Utc>::UNIX_EPOCH.date_naive())}),
    )
}
pub(super) fn session(v: &Value, edition: Option<i32>) -> Value {
    let pct = num(&v["progress"]).map(|n| (n.clamp(0., 100.) * 100.).round() / 100.);
    json!({"startedOn":day(&v["started_at"]),"finishedOn":day(&v["finished_at"]),
 "finishPrecision":int(&v["finished_at_precision"]).filter(|n|*n<=3),
 "pausedOn":day(&v["paused_at"]),"progressPages":int(&v["progress_pages"]),"progressSeconds":int(&v["progress_seconds"]),
 "progressPercent":pct,"editionId":id(&v["edition_id"]).or(edition)})
}
pub(super) fn equal(a: &Value, b: &Value) -> bool {
    if a.is_number() && b.is_number() {
        return a.as_f64() == b.as_f64();
    }
    if let (Some(x), Some(y)) = (a.as_object(), b.as_object()) {
        return x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| equal(v, w)));
    }
    a == b
}
pub(super) fn write(
    v: &Value,
    prior: &Value,
    is_entry: bool,
    create: bool,
    review_scope: bool,
) -> Value {
    let mut obj = json!({});
    for (key, field) in if is_entry { ENTRY } else { SESSION } {
        if (!create && equal(&v[key], &prior[key])) || (create && v[key].is_null()) {
            continue;
        }
        if matches!(key, "review" | "reviewHasSpoilers") && (create || !review_scope) {
            continue;
        }
        obj[field] = match key {
            "status" => json!(index(&STATUS, &v[key])),
            "visibility" => json!(index(&PRIVACY, &v[key]).unwrap_or(3)),
            _ => v[key].clone(),
        };
    }
    obj
}
pub(super) fn within_a_day(at: &Value, now: &Value) -> bool {
    let time = |s: &Value| text(s).and_then(|x| x.parse::<DateTime<Utc>>().ok());
    time(at)
        .zip(time(now))
        .is_some_and(|(at, now)| now - at < TimeDelta::days(1))
}
pub(super) fn later(remote: &Value, local: &Value) -> bool {
    let time = |s: &Value| text(s).and_then(|x| x.parse::<DateTime<Utc>>().ok());
    time(remote).is_some_and(|r| time(local).is_none_or(|l| r >= l))
}
fn has(v: &Value) -> bool {
    !v.is_null() && v.as_str().is_none_or(|s| !s.trim().is_empty())
}
pub(super) fn first(
    local: &Value,
    remote: &Value,
    remote_newer: bool,
    protect_open: bool,
) -> Value {
    let take = |k: &str| {
        let filled = |v: &Value| has(v) && (!k.starts_with("progress") || v.as_f64() != Some(0.));
        match (filled(&local[k]), filled(&remote[k])) {
            (false, true) => true,
            (true, false) => false,
            _ => remote_newer,
        }
    };
    let later = if remote_newer { remote } else { local };
    let mut out = later.clone();
    if local.get("status").is_some() {
        for k in ["review", "rating", "privateNotes"] {
            let from = if take(k) { remote } else { local };
            out[k] = from[k].clone();
            if k == "review" {
                out["reviewHasSpoilers"] = from["reviewHasSpoilers"].clone()
            }
        }
        out["owned"] = json!(local["owned"] == true || remote["owned"] == true);
        out["addedOn"] = json!(text(&remote["addedOn"]).min(text(&local["addedOn"])));
        if local["status"] == "want_to_read" {
            out["status"] = remote["status"].clone()
        }
        if remote["status"] == "want_to_read"
            || protect_open && matches!(text(&out["status"]), Some("read" | "did_not_finish"))
        {
            out["status"] = local["status"].clone()
        }
        let protect = ["review", "privateNotes", "rating"]
            .iter()
            .any(|k| has(&local[k]));
        out["visibility"] = if protect
            && index(&PRIVACY, &local["visibility"]) > index(&PRIVACY, &remote["visibility"])
        {
            local
        } else {
            remote
        }["visibility"]
            .clone();
    } else {
        if local["finishedOn"].is_null() != remote["finishedOn"].is_null() {
            return out;
        }
        for k in [
            "startedOn",
            "pausedOn",
            "progressPercent",
            "progressSeconds",
            "progressPages",
            "editionId",
        ] {
            out[k] = if take(k) { remote } else { local }[k].clone();
        }
        if ["finishedOn", "pausedOn"]
            .iter()
            .any(|k| day(&out[k]).is_some_and(|d| Some(d) < day(&out["startedOn"])))
            || (out["finishedOn"].is_null() && !out["finishPrecision"].is_null())
        {
            return later.clone();
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn does_not_publish_local_notes_on_first_link() {
        let mut local=entry(&json!({"status_id":2,"review_markdown":"no spoilers","review_has_spoilers":true,"rating":"4.5","owned":true,"privacy_setting_id":3,"date_added":"2025-03-15"})).unwrap();
        let remote =
            entry(&json!({"status_id":3,"privacy_setting_id":1,"date_added":"2026-04-01"}))
                .unwrap();
        let merged = first(&local, &remote, true, true);
        assert_eq!(local, merged);
        local["rating"] = json!(4);
        let update = write(&local, &remote, true, false, false);
        assert_eq!(update["privacy_setting_id"], 3);
        assert!(update.get("owned").is_none() && update.get("review_markdown").is_none());
        assert!(
            write(&local, &Value::Null, true, true, true)
                .get("review_markdown")
                .is_none()
        );
    }
    #[test]
    fn never_invent_a_closed_read() {
        let a = session(&json!({"started_at":"2026-12-10","progress":33.333}), None);
        let b = session(&json!({"finished_at":"2026-01-01"}), None);
        assert_eq!(first(&a, &b, false, false), a);
        assert_eq!(first(&a, &b, true, false), b);
        assert_eq!(a["progressPercent"], 33.33);
        assert!(equal(&json!({"rating":4}), &json!({"rating":4.0})));
    }
}
