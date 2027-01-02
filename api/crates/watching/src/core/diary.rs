//! An entry of the diary in the app, and which page of them a request asks for.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::NaiveDate;
use kamille_shared::{
    pagination::{is_timestamp, param},
    text::picture_id,
};
use regex::Regex;
use serde_json::{Value, json};
use std::sync::LazyLock;
use uuid::Uuid;

/// A watch in the diary, with its title.
pub(crate) struct Log {
    pub id: Uuid,
    pub season_number: Option<i32>,
    pub watched_on: Option<NaiveDate>,
    pub logged_at: String,
    pub rating: Option<i16>,
    pub rewatch: bool,
    pub review: Option<String>,
    pub tags: Vec<String>,
    pub version: i32,
    pub liked: bool,
    pub title_id: Uuid,
    pub kind: String,
    pub title: String,
    pub year: Option<i32>,
    pub runtime_minutes: Option<i32>,
    /// The address of the poster.
    pub poster: Option<String>,
    pub credits: Option<Value>,
    /// Where a page that begins after this one goes on. Only a list has them.
    pub keys: Vec<String>,
}

impl Log {
    /// As the app gets it.
    pub(crate) fn present(&self) -> Value {
        let directors: Vec<_> = self
            .credits
            .as_ref()
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|person| person.get("name")?.as_str())
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .collect();
        json!({
            "id": self.id,
            "title": {
                "id": self.title_id, "kind": self.kind, "title": self.title,
                "year": self.year, "directors": directors, "runtimeMinutes": self.runtime_minutes,
                "posterUrl": self.poster, "posterId": self.poster.as_deref().map(picture_id),
                "isFavorite": self.liked
            },
            "seasonNumber": self.season_number, "watchedOn": self.watched_on,
            "loggedAt": self.logged_at, "rating": self.rating.map(|n| f64::from(n) / 2.0),
            "isRewatch": self.rewatch, "review": self.review, "tags": self.tags,
            "version": self.version
        })
    }
}

pub(crate) fn encode(parts: &[String]) -> String {
    URL_SAFE_NO_PAD.encode(serde_json::to_vec(parts).unwrap())
}

fn cursor(raw: &str) -> Option<Vec<String>> {
    static DAY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])$").unwrap()
    });
    let parts: Vec<String> = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(raw).ok()?).ok()?;
    let [list, sort, extra @ .., day, time, id] = parts.as_slice() else {
        return None;
    };
    if list != "diary"
        || !DAY.is_match(day)
        || !is_timestamp(time)
        || Uuid::parse_str(id).ok()?.to_string() != *id
        || encode(&parts) != raw
    {
        return None;
    }
    match (sort.as_str(), extra) {
        ("watched", []) => Some(parts),
        ("rating", [n]) if (1..=9).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()) => {
            Some(parts)
        }
        ("title", [title]) if !title.contains('\0') => Some(parts),
        _ => None,
    }
}

/// What a request for a page of the diary asks for.
pub(crate) struct Page<'a> {
    pub limit: usize,
    pub after: Option<Vec<String>>,
    pub kind: Option<&'a str>,
    pub from: Option<&'a str>,
    pub to: Option<&'a str>,
    pub sort: &'a str,
}

/// The page that the query asks for, or what is wrong with it.
pub(crate) fn page(params: &[(String, String)]) -> Result<Page<'_>, Vec<Value>> {
    let mut issues = Vec::new();
    let raw = param(params, "limit").unwrap_or("20");
    let limit = raw.parse::<usize>().ok().filter(|n| {
        raw.len() <= 3 && raw.bytes().all(|b| b.is_ascii_digit()) && (1..=100).contains(n)
    });
    if limit.is_none() {
        issues.push(json!({"path": "limit", "message": "limit must be from 1 to 100"}));
    }
    let raw_cursor = param(params, "cursor");
    let after = raw_cursor.and_then(cursor);
    if raw_cursor.is_some() && after.is_none() {
        issues.push(
            json!({"path": "cursor", "message": "cursor must be a nextCursor from this list"}),
        );
    }
    let kind = param(params, "kind");
    if !matches!(kind, None | Some("movie" | "tv")) {
        issues.push(json!({"path": "kind", "message": "kind must be one of movie, tv"}));
    }
    let from = param(params, "from");
    let to = param(params, "to");
    for (name, value) in [("from", from), ("to", to)] {
        if let Some(day) = value
            && (day.len() != 10
                || !("1900-01-01"..="2100-12-31").contains(&day)
                || !NaiveDate::parse_from_str(day, "%Y-%m-%d").is_ok_and(|d| d.to_string() == day))
        {
            issues.push(json!({"path": name, "message": format!("{name} must be a day such as 2026-12-01, from 1900-01-01 to 2100-12-31")}));
        }
    }
    let sort = param(params, "sort").unwrap_or("watched");
    if !matches!(sort, "watched" | "rating" | "title") {
        issues
            .push(json!({"path": "sort", "message": "sort must be one of watched, rating, title"}));
    }
    let Some(limit) = limit.filter(|_| issues.is_empty()) else {
        return Err(issues);
    };
    if let (Some(start), Some(end)) = (from, to)
        && start > end
    {
        return Err(vec![
            json!({"path":"from", "message":"from must not be after to"}),
        ]);
    }
    if after.as_ref().is_some_and(|parts| parts[1] != sort) {
        return Err(vec![
            json!({"path":"cursor", "message":"cursor must be a nextCursor from this list and sort"}),
        ]);
    }
    Ok(Page {
        limit,
        after,
        kind,
        from,
        to,
        sort,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diary_date_filters_require_real_iso_calendar_days() {
        for day in ["2026-02-29", "2026- 1-01", "1899-12-31", "2101-01-01"] {
            let input = [("from".into(), day.into())];
            assert!(page(&input).is_err(), "{day}");
        }
        assert!(page(&[("to".into(), "2024-02-29".into())]).is_ok());
    }

    #[test]
    fn diary_cursors_are_bound_to_sort_and_preserve_microseconds() {
        let mut keys = vec![
            "diary".into(),
            "rating".into(),
            "9".into(),
            "0001-01-01".into(),
            "2026-05-08 07:02:01.123456".into(),
            Uuid::nil().to_string(),
        ];
        let raw = encode(&keys);
        assert_eq!(cursor(&raw).unwrap(), keys);
        assert!(page(&[("cursor".into(), raw)]).is_err());
        keys[2] = "-1".into();
        assert!(cursor(&encode(&keys)).is_none());
    }
}
