//! Open-Meteo's public geocoder. The caller authenticates and charges the
//! shared search limit first. Never forward a user's headers or raw URL.
use crate::{js_trim, pagination::param};
use axum::{
    Json,
    extract::Query,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use reqwest::{Client, redirect::Policy};
use serde_json::{Value, json};
use std::{sync::LazyLock, time::Duration};

const ENDPOINT: &str = "https://geocoding-api.open-meteo.com/v1/search";
static CLIENT: LazyLock<Result<Client, reqwest::Error>> = LazyLock::new(|| {
    Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(Policy::none())
        .user_agent("Kamille/1.0 (weather)")
        .timeout(Duration::from_secs(5))
        .build()
});

fn normalize(input: &str) -> Option<String> {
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

/// Travel also needs to know which country and state to fill in. The names
/// alone don't say: `admin1` is a name in English, and its id is GeoNames'.
fn result(body: &Value, travel: bool) -> Value {
    let places: Vec<_> = body["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let name = js_trim(row["name"].as_str()?);
            if name.is_empty() {
                return None;
            }
            let lat = coordinate(&row["latitude"], 90.0)?;
            let lon = coordinate(&row["longitude"], 180.0)?;
            let parts: Vec<_> = ["admin1", "country"]
                .iter()
                .filter_map(|k| row[*k].as_str())
                .map(js_trim)
                .filter(|s| !s.is_empty() && *s != name)
                .collect();
            let region = (!parts.is_empty()).then(|| parts.join(", "));
            let mut place = json!({"name":name,"region":region,"latitude":lat,"longitude":lon});
            if travel {
                place["country"] = json!(row["country_code"].as_str().filter(|code| {
                    code.len() == 2 && code.bytes().all(|b| b.is_ascii_uppercase())
                }));
                place["stateGeonamesId"] = json!(row["admin1_id"].as_u64());
            }
            Some(place)
        })
        .collect();
    json!({"places":places})
}

async fn search(client: &Client, endpoint: &str, name: &str, travel: bool) -> Option<Value> {
    let mut response = client
        .get(endpoint)
        .query(&[
            ("name", name),
            ("count", "6"),
            ("language", "en"),
            ("format", "json"),
        ])
        .header("accept", "application/json")
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if data.len() + chunk.len() > 262144 {
            return None;
        }
        data.extend_from_slice(&chunk);
    }
    Some(result(&serde_json::from_slice(&data).ok()?, travel))
}

pub(crate) async fn places(Query(query): Query<Vec<(String, String)>>) -> Response {
    web(&query, false).await
}

pub(crate) async fn travel_places(Query(query): Query<Vec<(String, String)>>) -> Response {
    web(&query, true).await
}

async fn web(query: &[(String, String)], travel: bool) -> Response {
    let Some(name) = normalize(param(query, "q").unwrap_or("")) else {
        return Json(json!({"places":[]})).into_response();
    };
    if let Ok(client) = &*CLIENT
        && let Some(body) = search(client, ENDPOINT, &name, travel).await
    {
        return Json(body).into_response();
    }
    (
        StatusCode::BAD_GATEWAY,
        Json(json!({"error":"Place search is unavailable right now"})),
    )
        .into_response()
}

// The app calls the list `items`. JavaScript writes a whole coordinate
// without a fraction, and the contract keeps it that way.
fn mobile_list(mut body: Value) -> Value {
    let mut items = body["places"].take();
    for place in items.as_array_mut().into_iter().flatten() {
        for key in ["latitude", "longitude"] {
            if let Some(n) = place[key].as_f64()
                && n.fract() == 0.0
            {
                place[key] = json!(n as i64);
            }
        }
    }
    json!({"items": items})
}

pub(crate) async fn mobile_places(Query(query): Query<Vec<(String, String)>>) -> Response {
    // The caller requires q and charges the shared limit before this. A zero
    // byte is not sent to the provider.
    let text = match param(&query, "q") {
        Some(text) if !text.contains('\0') => text,
        _ => return StatusCode::NO_CONTENT.into_response(),
    };
    let Some(name) = normalize(text) else {
        return Json(json!({"items":[]})).into_response();
    };
    if let Ok(client) = &*CLIENT
        && let Some(body) = search(client, ENDPOINT, &name, false).await
    {
        return Json(mobile_list(body)).into_response();
    }
    // A second try would wait for the same provider past the time that the
    // public connection stays open.
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({"error":{
            "code":"unavailable","message":"The place search did not answer."
        }})),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    #[test]
    fn checks_and_bounds_input() {
        assert_eq!(normalize("\u{feff} \0A "), None);
        assert_eq!(normalize(" a\0b "), Some("ab".into()));
        assert_eq!(
            normalize(&("a".repeat(99) + "😀")).unwrap(),
            "a".repeat(99) + "�"
        );
        assert_eq!(normalize("😀"), Some("😀".into()));
    }
    #[test]
    fn only_exposes_rounded_locations() {
        let raw = json!({"results":[
           {"name":" Town ","admin1":"Town","country":" Canada ","latitude":-1.25,"longitude":12.35,"id":900},
           {"name":"Unknown","latitude":91.0,"longitude":4},
           {"name":"  ","latitude":0,"longitude":0},
           {"name":"City","latitude":-0.01,"longitude":180}
        ]});
        assert_eq!(
            result(&raw, false),
            json!({"places":[
               {"name":"Town","region":"Canada","latitude":-1.2,"longitude":12.4},
               {"name":"City","region":null,"latitude":0.0,"longitude":180.0}
            ]})
        );
    }
    #[test]
    fn travel_also_learns_the_country_and_the_state() {
        let raw = json!({"results":[
           {"name":"Town","admin1":"Vermont","admin1_id":5242283,"country":"United States",
            "country_code":"US","latitude":44.26,"longitude":-72.58},
           {"name":"Islet","country_code":"us","latitude":1,"longitude":2}
        ]});
        assert_eq!(
            result(&raw, true),
            json!({"places":[
               {"name":"Town","region":"Vermont, United States","latitude":44.3,"longitude":-72.6,
                "country":"US","stateGeonamesId":5242283},
               {"name":"Islet","region":null,"latitude":1.0,"longitude":2.0,
                "country":null,"stateGeonamesId":null}
            ]})
        );
    }
    #[test]
    fn the_app_gets_items_and_whole_numbers_as_javascript_writes_them() {
        let list = mobile_list(json!({"places":[
            {"name":"City","region":null,"latitude":0.0,"longitude":-180.0},
            {"name":"Town","region":"Canada","latitude":-1.2,"longitude":12.4}
        ]}));
        assert_eq!(
            list.to_string(),
            json!({"items":[
                {"name":"City","region":null,"latitude":0,"longitude":-180},
                {"name":"Town","region":"Canada","latitude":-1.2,"longitude":12.4}
            ]})
            .to_string()
        );
    }
    #[tokio::test]
    async fn the_app_search_answers_or_defers_without_the_provider() {
        for (query, status) in [
            ("", 204),
            ("?q=a%00b", 204),
            ("?q=", 200),
            ("?q=%20A%20&q=London", 200),
        ] {
            let query = Query::try_from_uri(
                &format!("/api/v1/settings/weather/places{query}")
                    .parse()
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(mobile_places(query).await.status(), status);
        }
    }
    #[tokio::test]
    async fn provider_request_uses_only_the_expected_parameters() {
        use axum::{
            http::{HeaderMap, Uri},
            routing::get,
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = Router::new()
            .route(
                "/search",
                get(|uri: Uri, headers: HeaderMap| async move {
                    assert_eq!(
                        uri.query(),
                        Some("name=A%26B+City&count=6&language=en&format=json")
                    );
                    assert!(
                        !headers.contains_key("authorization") && !headers.contains_key("cookie")
                    );
                    Json(json!({"results":[{"name":"City","latitude":4.89,"longitude":0.04}]}))
                }),
            )
            .route(
                "/redirect",
                get(|| async { axum::response::Redirect::temporary("/search") }),
            );
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .build()
            .unwrap();
        let found = search(&client, &format!("http://{addr}/search"), "A&B City", false)
            .await
            .unwrap();
        assert_eq!(found["places"][0]["latitude"], 4.9);
        assert!(
            search(
                &client,
                &format!("http://{addr}/redirect"),
                "A&B City",
                false
            )
            .await
            .is_none()
        );
        server.abort();
    }
}
