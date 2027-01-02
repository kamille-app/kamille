//! The search for a place.
use kamille_shared::text::js_trim;
use serde::Serialize;
use serde_json::{Value, json};

/// What to search for, or nothing if that is too short.
pub(crate) fn search_text(input: &str) -> Option<String> {
    let text = input.replace('\0', "");
    let text = js_trim(&text);
    let units: Vec<_> = text.encode_utf16().take(100).collect();
    if units.len() < 2 {
        return None;
    }
    // The browser slices in UTF-16 units before encoding the URL.
    let value = String::from_utf16_lossy(&units);
    let value = js_trim(&value);
    (value.encode_utf16().count() >= 2).then(|| value.to_owned())
}

fn coordinate(number: &Value, max: f64) -> Option<f64> {
    let n = number.as_f64()?;
    if n.abs() > max {
        return None;
    }
    // Math.round chooses the higher integer for negative halves too.
    let scaled = n * 10.0;
    let lo = scaled.floor();
    let rounded = if scaled - lo >= 0.5 { lo + 1.0 } else { lo };
    Some(if rounded == 0.0 { 0.0 } else { rounded / 10.0 })
}

/// A place that the search found. It is no closer than a tenth of a degree.
#[derive(Debug, PartialEq, Serialize)]
pub(crate) struct Found {
    name: String,
    region: Option<String>,
    latitude: f64,
    longitude: f64,
}

/// The places in an answer of Open-Meteo. One without a name or a position is left out.
pub(crate) fn found(answer: &Value) -> Vec<Found> {
    let rows = answer["results"].as_array().into_iter().flatten();
    rows.filter_map(|row| {
        let name = js_trim(row["name"].as_str()?);
        if name.is_empty() {
            return None;
        }
        let latitude = coordinate(&row["latitude"], 90.0)?;
        let longitude = coordinate(&row["longitude"], 180.0)?;
        let parts: Vec<_> = ["admin1", "country"]
            .iter()
            .filter_map(|k| row[*k].as_str())
            .map(js_trim)
            .filter(|s| !s.is_empty() && *s != name)
            .collect();
        Some(Found {
            name: name.to_owned(),
            region: (!parts.is_empty()).then(|| parts.join(", ")),
            latitude,
            longitude,
        })
    })
    .collect()
}

pub(crate) fn web_places(found: &[Found]) -> Value {
    json!({"places":found})
}

/// The app calls the list `items`. JavaScript writes a whole coordinate without a fraction,
/// and the contract keeps it that way.
pub(crate) fn app_places(found: &[Found]) -> Value {
    let short = |n: f64| {
        if n.fract() == 0.0 {
            json!(n as i64)
        } else {
            json!(n)
        }
    };
    let items = found.iter().map(|place| {
        json!({
            "name":place.name,"region":place.region,
            "latitude":short(place.latitude),"longitude":short(place.longitude),
        })
    });
    json!({"items":items.collect::<Vec<_>>()})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_and_bounds_input() {
        assert_eq!(search_text("\u{feff} \0A "), None);
        assert_eq!(search_text(" a\0b "), Some("ab".into()));
        assert_eq!(
            search_text(&("a".repeat(99) + "😀")).unwrap(),
            "a".repeat(99) + "�"
        );
        assert_eq!(search_text("😀"), Some("😀".into()));
    }
    #[test]
    fn only_exposes_rounded_locations() {
        let found = found(&json!({"results":[
           {"name":" Town ","admin1":"Town","country":" Canada ","latitude":-1.25,"longitude":12.35,"id":900},
           {"name":"Unknown","latitude":91.0,"longitude":4},
           {"name":"  ","latitude":0,"longitude":0},
           {"name":"City","latitude":-0.01,"longitude":180}
        ]}));
        assert_eq!(
            web_places(&found),
            json!({"places":[
               {"name":"Town","region":"Canada","latitude":-1.2,"longitude":12.4},
               {"name":"City","region":null,"latitude":0.0,"longitude":180.0}
            ]})
        );
        // Whole numbers as JavaScript writes them.
        assert_eq!(
            app_places(&found).to_string(),
            json!({"items":[
                {"name":"Town","region":"Canada","latitude":-1.2,"longitude":12.4},
                {"name":"City","region":null,"latitude":0,"longitude":180}
            ]})
            .to_string()
        );
    }
}
