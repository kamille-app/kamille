use chrono::{DateTime, NaiveDate, Utc};
use regex::Regex;
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::LazyLock};
use url::Url;

fn text(v: &Value) -> Option<String> {
    let mut left = 1024usize;
    let clean: String = v
        .as_str()?
        .chars()
        .take_while(|c| {
            if let Some(rest) = left.checked_sub(c.len_utf16()) {
                left = rest;
                true
            } else {
                false
            }
        })
        .filter(|c| *c != '\0')
        .collect();
    let clean = clean.trim();
    (!clean.is_empty()).then(|| clean.to_owned())
}

fn location(v: &Value) -> Option<String> {
    static LINK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\b(?:https?://|www\.)\S+").unwrap());
    let content = LINK
        .replace_all(v.as_str()?, " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    text(&json!(
        content.trim_matches(|c: char| " ;,|()<>-".contains(c))
    ))
}
fn link(v: &Value) -> Option<&str> {
    let raw = v.as_str()?;
    if raw.len() > 4096 || raw.contains('\0') {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    let host = url.host_str()?;
    (url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && (host == "google.com" || host.ends_with(".google.com")))
    .then_some(raw)
}
fn date(v: &Value) -> Option<NaiveDate> {
    let raw = v.as_str()?;
    if raw.len() != 10 {
        return None;
    }
    NaiveDate::parse_from_str(raw, "%Y-%m-%d").ok()
}
fn instant(v: &Value) -> Option<DateTime<Utc>> {
    let stamp = DateTime::parse_from_rfc3339(v.as_str()?).ok()?;
    DateTime::from_timestamp_millis(stamp.timestamp_millis())
}
fn event(row: &Value, id: &str) -> Option<Value> {
    let response = row["attendees"]
        .as_array()
        .and_then(|a| a.iter().find(|v| v["self"] == true))
        .and_then(|v| text(&v["responseStatus"]));
    let status = text(&row["status"]).unwrap_or_else(|| "confirmed".into());
    if status == "cancelled"
        || response.as_deref() == Some("declined")
        || row["eventType"] == "workingLocation"
    {
        return None;
    }
    let mut result = json!({"google_event_id":id,"title":text(&row["summary"]),"status":status,
  "response_status":response,"busy":row["transparency"]!="transparent","location":location(&row["location"]),
  "html_link":link(&row["htmlLink"])});
    if let Some(start) = date(&row["start"]["date"]) {
        let end = date(&row["end"]["date"])
            .filter(|d| *d > start)
            .or_else(|| start.succ_opt())?;
        result["all_day"] = json!(true);
        result["start_date"] = json!(start);
        result["end_date"] = json!(end);
    } else {
        let start = instant(&row["start"]["dateTime"])?;
        let end = instant(&row["end"]["dateTime"]).unwrap_or(start).max(start);
        result["all_day"] = json!(false);
        result["starts_at"] = json!(start);
        result["ends_at"] = json!(end);
    }
    Some(result)
}
fn source(row: &Value, id: &str) -> Option<Value> {
    if row["deleted"] == true {
        return None;
    }
    let color = text(&row["backgroundColor"])
        .filter(|s| {
            s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
        })
        .map(|s| s.to_ascii_lowercase());
    let name = text(&row["summaryOverride"])
        .or_else(|| text(&row["summary"]))
        .unwrap_or_else(|| id.into());
    Some(
        json!({"google_calendar_id":id,"name":name,"color":color,"access_role":text(&row["accessRole"])?,
   "is_primary":row["primary"]==true,"time_zone":text(&row["timeZone"])}),
    )
}

pub(super) fn collect(out: &mut BTreeMap<String, Value>, rows: &[Value], events: bool) {
    for row in rows {
        let Some(id) = row["id"]
            .as_str()
            .filter(|id| !id.is_empty() && !id.contains('\0'))
        else {
            continue;
        };
        if let Some(v) = if events {
            event(row, id)
        } else {
            source(row, id)
        } {
            out.insert(id.into(), v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_fields_are_dropped() {
        let v = json!({"location":"Office | https://example.org/sensitive", "htmlLink":"https://google.com.evil.test/", "start":{"date":"2028-02-29"},"description":"secret","attendees":[{"self":true,"responseStatus":"accepted","email":"secret"}],"summary":" hello\u{0000} "});
        let parsed = event(&v, "a").unwrap();
        assert_eq!(parsed["location"], "Office");
        assert_eq!(parsed["end_date"], "2028-03-01");
        assert_eq!(parsed["title"], "hello");
        assert!(parsed["html_link"].is_null());
        assert!(!parsed.to_string().contains("secret"));
    }
    #[test]
    fn skips_exclusions_and_clamps_times() {
        let mut v = json!({"start":{"dateTime":"2026-12-31T10:00:00-05:00"},"end":{"dateTime":"2026-12-31T08:00:00Z"}});
        let parsed = event(&v, "a").unwrap();
        assert_eq!(parsed["starts_at"], "2026-12-31T15:00:00Z");
        assert_eq!(parsed["ends_at"], parsed["starts_at"]);
        for (k, value) in [
            ("status", json!("cancelled")),
            (
                "attendees",
                json!([{"self":true,"responseStatus":"declined"}]),
            ),
            ("eventType", json!("workingLocation")),
        ] {
            v[k] = value;
            assert!(event(&v, "a").is_none());
            v[k] = Value::Null;
        }
    }
    #[test]
    fn latest_duplicate_wins_with_user_label_and_normalized_color() {
        let mut out = BTreeMap::new();
        collect(
            &mut out,
            &[
                json!({"id":"id","accessRole":"owner"}),
                json!({"id":"id","summaryOverride":"Mine","accessRole":"reader","backgroundColor":"#ABC123","primary":true}),
                json!({"id":"gone","accessRole":"owner","deleted":true}),
            ],
            false,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out["id"]["name"], "Mine");
        assert_eq!(out["id"]["color"], "#abc123");
        assert_eq!(text(&json!("x".repeat(1023) + "💚")).unwrap().len(), 1023);
    }
}
