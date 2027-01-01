//! The fields of a diary entry as the app sends them, and as they are stored.
use super::*;
use crate::{js_trim, parse_uuid};
use chrono::NaiveDate;
use serde_json::{Map, Value};

type Fields = Map<String, Value>;

fn normalized(value: &Value, limit: usize) -> bool {
    value.as_str().is_some_and(|s| {
        !s.contains('\0') && js_trim(s) == s && (1..=limit).contains(&s.encode_utf16().count())
    })
}

pub(super) fn valid_field(name: &str, value: &Value) -> bool {
    match name {
        "watchedOn" => {
            value.is_null()
                || value.as_str().is_some_and(|s| {
                    ("1900-01-01"..="2100-12-31").contains(&s)
                        && s.parse::<NaiveDate>()
                            .is_ok_and(|date| date.to_string() == s)
                })
        }
        "rating" => value.is_null() || matches!(value.as_u64(), Some(1..=10)),
        "rewatch" => value.is_boolean(),
        "review" => value.is_null() || normalized(value, 20_000),
        "tags" => value
            .as_array()
            .is_some_and(|tags| tags.len() <= 20 && tags.iter().all(|tag| normalized(tag, 40))),
        _ => false,
    }
}

pub(super) fn log_fields(fields: &Fields, create: bool) -> Option<Value> {
    let mut data = json!({});
    if let Some(day) = fields.get("watchedOn") {
        data["watchedOn"] = day.clone();
    } else if create {
        // The phone must explicitly send null for an unknown day.
        return None;
    }
    if let Some(stars) = fields.get("rating") {
        if !stars.is_null() {
            let halves = stars.as_f64()? * 2.0;
            if halves.fract() != 0.0 || !(1.0..=10.0).contains(&halves) {
                return None;
            }
            data["rating"] = json!(halves as u8);
        } else if !create {
            data["rating"] = Value::Null;
        }
    }
    if let Some(flag) = fields.get("isRewatch").filter(|v| !create || !v.is_null()) {
        data["rewatch"] = json!(flag.as_bool()?);
    }
    if create || fields.contains_key("review") {
        data["review"] = match fields.get("review") {
            Some(v) if !v.is_null() => {
                let text = js_trim(v.as_str()?);
                json!((!text.is_empty()).then_some(text))
            }
            _ => Value::Null,
        };
    }
    if create || fields.contains_key("tags") {
        data["tags"] = match fields.get("tags") {
            None | Some(Value::Null) if create => json!([]),
            Some(Value::Array(tags)) if tags.len() <= 20 => Value::Array(
                tags.iter()
                    .map(|v| Some(json!(js_trim(v.as_str()?))))
                    .collect::<Option<_>>()?,
            ),
            _ => return None,
        };
    }
    let patch = data.as_object()?;
    if patch.is_empty() || !patch.iter().all(|(k, v)| valid_field(k, v)) {
        return None;
    }
    Some(data)
}

pub(super) fn delete_version(query: &str) -> Option<Value> {
    let Some((_, value)) =
        url::form_urlencoded::parse(query.as_bytes()).find(|(key, _)| key == "version")
    else {
        return Some(json!({}));
    };
    if value.len() > 9 || value.starts_with('0') || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(json!({"expectedVersion":value.parse::<i32>().ok()?}))
}

/// A new entry, with the title it is about.
pub(super) fn new_log(fields: &Fields) -> Option<Value> {
    let log = parse_uuid(fields.get("id")?.as_str()?).filter(|id| id.get_version_num() == 4)?;
    let title = parse_uuid(fields.get("titleId")?.as_str()?)?;
    let mut data = log_fields(fields, true)?;
    data["id"] = json!(log);
    data["titleId"] = json!(title);
    if let Some(v) = fields.get("seasonNumber").filter(|v| !v.is_null()) {
        data["seasonNumber"] = json!(v.as_u64().filter(|n| *n <= 1000)?);
    }
    if let Some(v) = fields.get("isFavorite").filter(|v| !v.is_null()) {
        data["liked"] = json!(v.as_bool()?);
    }
    Some(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn diary_uses_only_public_fields_and_preserves_explicit_clears() {
        let id = Uuid::new_v4();
        let title = Uuid::new_v4();
        let fields = json!({
            "id":id.to_string().to_uppercase(), "titleId": title, "watchedOn":null,
            "rating":3.5, "isFavorite":false, "review":"  ", "tags":[" a ", "a"],
            "expectedVersion":3, "userId":"another", "rewatch":true, "target":"show"
        });
        assert_eq!(
            new_log(fields.as_object().unwrap()),
            Some(
                json!({"id":id,"titleId":title,"watchedOn":null,"rating":7,"liked":false,"review":null,"tags":["a","a"]})
            )
        );
        let patch = json!({"rating":null,"isRewatch":false,"version":2,"liked":true});
        assert_eq!(
            log_fields(patch.as_object().unwrap(), false),
            Some(json!({"rating":null,"rewatch":false}))
        );
    }

    #[test]
    fn incomplete_or_invalid_fields_are_refused() {
        for patch in [
            json!({"rating":3.25}),
            json!({"rating":0}),
            json!({"rating":5.5}),
            json!({"version":1}),
            json!({"tags":[" "]}),
            json!({"tags":null}),
            json!({"tags":["🦀".repeat(21)]}),
            json!({"watchedOn":"2026-02-29"}),
            json!({"rewatch":true}),
        ] {
            assert!(
                log_fields(patch.as_object().unwrap(), false).is_none(),
                "{patch}"
            );
        }
        let missing_day = json!({"id":Uuid::new_v4(),"titleId":Uuid::new_v4()});
        assert!(new_log(missing_day.as_object().unwrap()).is_none());
        for version in ["", "0", "01", "1000000000", "+1", "-1"] {
            assert!(delete_version(&format!("version={version}")).is_none());
        }
        assert_eq!(
            delete_version("version=%32&version=4"),
            Some(json!({"expectedVersion":2}))
        );
    }

    #[test]
    fn requires_canonical_dates_stored_ratings_and_trimmed_utf16_text() {
        let reject = |field: &str, value: Value| {
            assert!(!valid_field(field, &value), "{field} {value}");
        };
        for day in [
            "",
            "1899-12-31",
            "2101-01-01",
            "1900-02-29",
            "2100-02-29",
            "2026-04-31",
            "2026-1-01",
            "2026-01-01T00:00:00Z",
        ] {
            reject("watchedOn", json!(day));
        }
        reject("watchedOn", json!(123));
        for rating in [
            json!(0),
            json!(-1),
            json!(11),
            json!("1"),
            json!(1.5),
            json!(true),
        ] {
            reject("rating", rating);
        }
        for bad in [Value::Null, json!(0), json!("false")] {
            reject("rewatch", bad);
        }
        for bad in [
            Value::Null,
            json!("tag"),
            json!([null]),
            json!(vec!["x"; 21]),
            json!(["💡".repeat(20) + "x"]),
        ] {
            reject("tags", bad);
        }
        for bad in [
            json!(""),
            json!(" x"),
            json!("x\u{a0}"),
            json!("\u{feff}x"),
            json!("a\0b"),
            json!(false),
            json!(["a"]),
        ] {
            reject("review", bad.clone());
            reject("tags", json!(["first", bad]));
        }
        let accept = |field: &str, value: Value| {
            assert!(valid_field(field, &value), "{field} {value}");
        };
        for day in ["1900-01-01", "2000-02-29", "2100-12-31"] {
            accept("watchedOn", json!(day));
        }
        for rating in [1, 10] {
            accept("rating", json!(rating));
        }
        for field in ["watchedOn", "rating", "review"] {
            accept(field, Value::Null);
        }
        for flag in [true, false] {
            accept("rewatch", json!(flag));
        }
        for tags in [
            vec!["💡".repeat(20); 20],
            vec!["b".into(), "a".into()],
            vec![],
        ] {
            accept("tags", json!(tags));
        }
        accept("review", json!("one\ntwo"));
        let max = "💡".repeat(10_000);
        assert!(valid_field("review", &json!(max)));
        assert!(!valid_field("review", &json!(max + "x")));
    }
}
