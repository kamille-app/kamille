//! Songs and artists as the app and the dashboard show them.
use kamille_shared::json::{iso_millis, rows};
use serde_json::{Value, json};

pub(crate) fn link(item: &Value) -> Value {
    json!({"name":item["name"],"spotifyUrl":item["url"]})
}

// Build an allowlist. Cache rows also contain internal artist and album ids.
pub(crate) fn song(item: &Value, until: i64) -> Value {
    json!({
        "title":item["name"],"spotifyUrl":item["url"],"imageUrl":item["album"]["image"],
        "album":link(&item["album"]), "artists":rows(&item["artists"]).iter().map(link).collect::<Vec<_>>(),
        "expiresAt":iso_millis(until),
    })
}

pub(crate) fn range(period: &str) -> Option<&'static str> {
    match period {
        "four_weeks" => Some("short_term"),
        "six_months" => Some("medium_term"),
        "one_year" => Some("long_term"),
        _ => None,
    }
}

pub(crate) fn ranked(kind: &str, item: &Value, position: i64, until: i64) -> Value {
    let mut value = if kind == "track" {
        song(item, until)
    } else {
        json!({"name":item["name"],"spotifyUrl":item["url"],"imageUrl":item["image"],"expiresAt":iso_millis(until)})
    };
    value["rank"] = json!(position + 1);
    value
}

pub(crate) fn image(value: &Value) -> Option<String> {
    let url = url::Url::parse(value.as_str()?).ok()?;
    (url.scheme() == "https").then(|| url.into())
}
pub(crate) fn dashboard_track(song: Value) -> Value {
    let artists = rows(&song["artists"])
        .iter()
        .filter_map(|a| a["name"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    json!({"id":song["id"],"name":song["name"],"url":song["url"],"imageUrl":image(&song["album"]["image"]),"artists":artists})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn app_periods_and_rank_are_independent_of_cache_labels_and_expiry_gaps() {
        assert_eq!(range("one_year"), Some("long_term"));
        assert_eq!(range("six_months"), Some("medium_term"));
        assert_eq!(range("four_weeks"), Some("short_term"));
        assert_eq!(range("short_term"), None);
        let song = json!({"id":"hidden","name":"Title","url":"song","album":{"name":"Album","url":"album","image":"art","id":"hidden"},
            "artists":[{"id":"hidden","url":"artist","name":"Name"}]});
        assert_eq!(
            ranked("track", &song, 4, 1000),
            json!({
                "rank":5,"title":"Title","spotifyUrl":"song","imageUrl":"art",
                "album":{"name":"Album","spotifyUrl":"album"},"artists":[{"name":"Name","spotifyUrl":"artist"}],
                "expiresAt":"1970-01-01T00:00:01.000Z",
            })
        );
    }
}
