//! Every answer of the music routes, whole, for an account with a library, one
//! whose connection ended, one that never connected, and without a sign-in.
use super::{super::ORIGIN, Answers, Setup, Write};
use crate::direct_sharing::{Person, Way};
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use reqwest::Method;
use serde_json::{Value, json};

const WEB: &str = "integrations/spotify/feed";
const APP: &str = "music/feed-sharing";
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

/// The time of the newest play, from which the fixture counts every other.
async fn newest(library: &Person<'_>) -> DateTime<Utc> {
    let response = library.get(Way::App, "music/plays?limit=1").send().await;
    let plays: Value = response.unwrap().json().await.unwrap();
    let play = plays["items"][0]["playedAt"].as_str().unwrap();
    play.parse().unwrap()
}

fn prepare(body: &mut Value) {
    // The other shelves of the dashboard are not music.
    if let Some(music) = body.get_mut("music").map(Value::take) {
        *body = music;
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
}

/// The switches. A repeated request answers with what is stored by then.
fn writes() -> Vec<Write> {
    let web = |sent| (Way::Web, Method::POST, WEB, None, sent);
    let app = |key, sent| (Way::App, Method::PATCH, APP, key, sent);
    let (first, second) = (Some(KEYS[0]), Some(KEYS[1]));
    vec![
        app(None, json!({"sharesPlaylists":true})),
        app(first, json!({"sharesPlaylists":"no","sharesLikedSongs":1})),
        app(first, json!({})),
        app(
            first,
            json!({"sharesPlaylists":false,"sharesLikedSongs":true}),
        ),
        web(json!({"enabled":true,"likedSongsEnabled":false})),
        app(
            first,
            json!({"sharesPlaylists":false,"sharesLikedSongs":true}),
        ),
        app(first, json!({"sharesPlaylists":true})),
        app(second, json!({"sharesPlaylists":false})),
        web(json!({"enabled":"no"})),
        web(json!({})),
        web(json!({"likedSongsEnabled":true})),
    ]
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn answers_stay_the_same() {
    let setup = Setup::new().await;
    let client = &setup.client;
    let library = Person::sign_in(client, &setup.auth, "music-library", 1).await;
    let ended = Person::sign_in(client, &setup.auth, "music-ended", 2).await;
    let none = Person::sign_in(client, &setup.auth, "music-none", 3).await;
    let people = [&library, &ended, &none];
    let newest = newest(&library).await;
    // Three plays have this time, so a cursor has to name one of them.
    let tie = (newest - Duration::minutes(3)).to_rfc3339_opts(SecondsFormat::Millis, true);

    let fixture = include_str!("music_answers.sql");
    let mut answers = Answers::new(client, &people, newest, fixture, prepare);
    answers
        .reads(&READS, |path| path.replace("PLAY", &tie))
        .await;
    answers.writes(&writes()).await;
    for (method, url) in [
        (Method::POST, "/api/integrations/spotify/feed"),
        (Method::PATCH, "/api/v1/music/feed-sharing"),
        (Method::POST, "/api/v1/music/sync"),
    ] {
        let name = format!("nobody {method} {url}");
        let request = client.request(method, format!("{}{url}", super::URL));
        let request = request.header("origin", ORIGIN).json(&json!({}));
        answers.add(name, request).await;
    }
    for person in [&ended, &none] {
        let request = person.send(Way::App, Method::POST, "music/sync", Value::Null);
        let name = format!("{} POST /api/v1/music/sync", person.id);
        answers.add(name, request).await;
    }
    answers.compare("music", include_str!("music_answers.json"));
}
