//! Every answer of the music routes, whole, for an account with a library, one
//! whose connection ended, one that never connected, and without a sign-in.
//! `music_answers.json` holds them, so a move of the code shows any difference.
use super::{
    ORIGIN, URL,
    direct_sharing::{Person, Way},
};
use chrono::{DateTime, Utc};
use regex::{Captures, Regex};
use reqwest::{Client, Method, RequestBuilder};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::BTreeMap;

const WEB: &str = "integrations/spotify";
const KEYS: [&str; 2] = [
    "a1440000-0000-4000-8000-000000000001",
    "a1440000-0000-4000-8000-000000000002",
];

/// The reads of the website, then those of the app.
const READS: [(Way, &str); 39] = [
    (Way::Web, "dashboard/media"),
    (Way::Web, "integrations/spotify/data"),
    (Way::Web, "integrations/spotify/data?before=PLAY_Song2"),
    (Way::Web, "integrations/spotify/data?before=PLAY"),
    (Way::Web, "integrations/spotify/data?before=yesterday"),
    (Way::Web, "integrations/spotify/insights"),
    (Way::Web, "integrations/spotify/feed"),
    (Way::Web, "integrations/spotify/playlists/ListA"),
    (Way::Web, "integrations/spotify/playlists/ListA?offset=4"),
    (Way::Web, "integrations/spotify/playlists/ListA?q=elodie"),
    (Way::Web, "integrations/spotify/playlists/ListA?offset=1.5"),
    (Way::Web, "integrations/spotify/playlists/ListC"),
    (Way::Web, "integrations/spotify/playlists/liked-songs"),
    (Way::Web, "integrations/spotify/playlists/unlisted"),
    (Way::Web, "integrations/spotify/playlist-search?q=ELODIE"),
    (Way::Web, "integrations/spotify/playlist-search?q=podcast"),
    (Way::Web, "integrations/spotify/playlist-search"),
    (Way::App, "music/connection"),
    (Way::App, "music/summary"),
    (Way::App, "music/top"),
    (Way::App, "music/top?period=six_months"),
    (Way::App, "music/top?period=one_year"),
    (Way::App, "music/top?period=ever"),
    (Way::App, "music/plays?limit=4"),
    (Way::App, "music/plays?cursor=PLAY_Song2"),
    (Way::App, "music/plays?cursor=PLAY"),
    (Way::App, "music/plays?limit=0&cursor=yesterday"),
    (Way::App, "music/playlists"),
    (Way::App, "music/playlists?limit=2"),
    (Way::App, "music/playlists?q=elodie"),
    (Way::App, "music/playlists?q=alpha"),
    (Way::App, "music/playlists?limit=x&cursor=y"),
    (Way::App, "music/playlists/ListA"),
    (
        Way::App,
        "music/playlists/ListA?sort=recently_added&limit=3",
    ),
    (Way::App, "music/playlists/ListA?q=computer"),
    (Way::App, "music/playlists/ListC"),
    (Way::App, "music/playlists/liked-songs"),
    (Way::App, "music/playlists/unlisted?sort=name"),
    (Way::App, "music/feed-sharing"),
];

/// Headers that every answer has.
const EVERYWHERE: [(&str, &str); 3] = [
    ("cache-control", "private, no-store"),
    ("referrer-policy", "no-referrer"),
    ("x-content-type-options", "nosniff"),
];

/// The time of the newest play, from which the fixture counts every other.
async fn newest(library: &Person<'_>) -> DateTime<Utc> {
    let response = library.get(Way::App, "music/plays?limit=1").send().await;
    let plays: Value = response.unwrap().json().await.unwrap();
    let play = plays["items"][0]["playedAt"].as_str().unwrap();
    play.parse().unwrap()
}

/// Times differ from run to run, so each becomes its distance to the newest play.
struct Times {
    newest: DateTime<Utc>,
    text: Regex,
}
impl Times {
    /// Only the fixture has times whole minutes apart. It also has fixed dates.
    fn name(&self, at: i64) -> Option<String> {
        let distance = at - self.newest.timestamp_millis();
        let minutes = distance / 60_000;
        (distance % 60_000 == 0 && minutes.abs() < 90 * 24 * 60)
            .then(|| format!("<newest {minutes:+} min>"))
    }
    fn replace(&self, value: &mut Value) {
        match value {
            Value::String(text) => {
                let named = self.text.replace_all(text, |found: &Captures| {
                    let at: DateTime<Utc> = found[0].parse().unwrap();
                    self.name(at.timestamp_millis())
                        .unwrap_or_else(|| found[0].to_owned())
                });
                *text = named.into_owned();
            }
            Value::Number(number) => {
                // A number stays apart from a text with the same time.
                if let Some(name) = number.as_i64().and_then(|at| self.name(at)) {
                    *value = json!({"milliseconds":name});
                }
            }
            Value::Array(items) => items.iter_mut().for_each(|item| self.replace(item)),
            Value::Object(fields) => fields.values_mut().for_each(|item| self.replace(item)),
            _ => {}
        }
    }
}

async fn answer(times: &Times, name: String, request: RequestBuilder) -> Value {
    let response = request.send().await.unwrap();
    let status = response.status().as_u16();
    let mut headers = BTreeMap::new();
    for (name, value) in response.headers() {
        headers.insert(name.as_str().to_owned(), value.to_str().unwrap().to_owned());
    }
    for unimportant in ["date", "content-length"] {
        headers.remove(unimportant);
    }
    for (name, value) in EVERYWHERE {
        assert_eq!(headers.remove(name).as_deref(), Some(value), "{name}");
    }
    if let Some(timing) = headers.get_mut("server-timing") {
        *timing = timing.trim_end_matches(|c: char| !c.is_alphabetic()).into();
    }
    let text = response.text().await.unwrap();
    assert!(!text.contains("never-return"), "{name}");
    let mut body = serde_json::from_str(&text).unwrap_or(json!(text));
    // The other shelves of the dashboard are not music.
    if let Some(music) = body.get_mut("music").map(Value::take) {
        body = music;
    }
    // The database sorts these by position alone, and every list starts at 0. Inside
    // one list the positions differ, except for two playlists.
    if let Some(lists) = body.get_mut("lists").and_then(Value::as_array_mut) {
        lists.sort_by_key(|row| {
            let field = |name: &str| row[name].as_str().unwrap().to_owned();
            let list = field("list");
            let id = if list == "playlist" {
                field("id")
            } else {
                String::new()
            };
            (list, field("range"), id)
        });
    }
    times.replace(&mut body);
    json!({"request":name,"status":status,"headers":headers,"body":body})
}

pub async fn run(client: &Client, auth: &PgPool) {
    let library = Person::sign_in(client, auth, "music-library", 1).await;
    let ended = Person::sign_in(client, auth, "music-ended", 2).await;
    let none = Person::sign_in(client, auth, "music-none", 3).await;
    let times = Times {
        newest: newest(&library).await,
        text: Regex::new(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z").unwrap(),
    };
    // Three plays have this time, so a cursor has to name one of them.
    let tie = times.newest - chrono::Duration::minutes(3);
    let tie = tie.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let base = |way| if way == Way::Web { "/api" } else { "/api/v1" };

    let mut answers = vec![];
    for (way, path) in READS {
        // Without a sign-in only the route matters.
        if !path.contains('?') {
            let url = format!("{}/{path}", base(way));
            let request = client.get(format!("{URL}{url}"));
            answers.push(answer(&times, format!("nobody GET {url}"), request).await);
        }
        for person in [&library, &ended, &none] {
            let request = person.get(way, &path.replace("PLAY", &tie));
            let name = format!("{} GET {}/{path}", person.id, base(way));
            answers.push(answer(&times, name, request).await);
        }
    }

    // The switches. A repeated request answers with what is stored by then.
    let web = format!("{WEB}/feed");
    let writes = [
        (Way::App, None, json!({"sharesPlaylists":true})),
        (
            Way::App,
            Some(KEYS[0]),
            json!({"sharesPlaylists":"no","sharesLikedSongs":1}),
        ),
        (Way::App, Some(KEYS[0]), json!({})),
        (
            Way::App,
            Some(KEYS[0]),
            json!({"sharesPlaylists":false,"sharesLikedSongs":true}),
        ),
        (
            Way::Web,
            None,
            json!({"enabled":true,"likedSongsEnabled":false}),
        ),
        (
            Way::App,
            Some(KEYS[0]),
            json!({"sharesPlaylists":false,"sharesLikedSongs":true}),
        ),
        (Way::App, Some(KEYS[0]), json!({"sharesPlaylists":true})),
        (Way::App, Some(KEYS[1]), json!({"sharesPlaylists":false})),
        (Way::Web, None, json!({"enabled":"no"})),
        (Way::Web, None, json!({})),
        (Way::Web, None, json!({"likedSongsEnabled":true})),
    ];
    for (way, key, sent) in writes {
        let (method, path) = match way {
            Way::Web => (Method::POST, web.as_str()),
            Way::App => (Method::PATCH, "music/feed-sharing"),
        };
        let url = format!("{}/{path}", base(way));
        for person in [&library, &ended, &none] {
            // `send` adds a key of its own, and this needs these or none.
            let mut request = person
                .send(way, method.clone(), path, sent.clone())
                .build()
                .unwrap();
            request.headers_mut().remove("idempotency-key");
            if let Some(key) = key {
                request
                    .headers_mut()
                    .insert("idempotency-key", key.parse().unwrap());
            }
            let request = RequestBuilder::from_parts(client.clone(), request);
            let key = key.map_or("no key".into(), |key| format!("key {}", &key[35..]));
            let name = format!("{} {method} {url} {sent} ({key})", person.id);
            answers.push(answer(&times, name, request).await);
        }
    }
    for (method, url) in [
        (Method::POST, "/api/integrations/spotify/feed"),
        (Method::PATCH, "/api/v1/music/feed-sharing"),
        (Method::POST, "/api/v1/music/sync"),
    ] {
        let name = format!("nobody {method} {url}");
        let request = client.request(method, format!("{URL}{url}"));
        let request = request.header("origin", ORIGIN).json(&json!({}));
        answers.push(answer(&times, name, request).await);
    }
    for person in [&ended, &none] {
        let request = person.send(Way::App, Method::POST, "music/sync", Value::Null);
        let name = format!("{} POST /api/v1/music/sync", person.id);
        answers.push(answer(&times, name, request).await);
    }

    let found = format!("{}\n", serde_json::to_string_pretty(&answers).unwrap());
    if found != include_str!("music_answers.json") {
        let file = concat!(env!("CARGO_TARGET_TMPDIR"), "/music_answers.json");
        std::fs::write(file, found).unwrap();
        panic!("The music routes answer differently. Compare {file} with music_answers.json.");
    }
}
