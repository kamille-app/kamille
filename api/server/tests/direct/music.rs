use super::{URL, check};
use chrono::{DateTime, Utc};
use reqwest::Client;
use serde_json::{Value, json};

pub async fn run(client: &Client, cookie: &str, token: &str) {
    let base = format!("{URL}/api/integrations/spotify");
    let get = |route: &str| {
        client
            .get(format!("{base}/{route}"))
            .header("cookie", cookie)
    };
    check(client.get(format!("{base}/data")).bearer_auth(token), 401).await;
    check(get("data?before=2025-02-29T00:00:00Z"), 400).await;
    check(get("data?before=2024-02-29T00:00:00Z_abc123"), 200).await;
    check(get("playlists/invalid-id"), 404).await;
    check(get("playlists/liked-songs?offset=-1"), 404).await;
    check(get("playlists/unlisted"), 404).await;
    let empty = check(get("playlist-search?q=%00%20"), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(empty, json!({"matches":[]}));
    let dashboard = check(
        client
            .get(format!("{URL}/api/dashboard/media"))
            .header("cookie", cookie),
        200,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(dashboard["music"]["recent"][0]["artists"], "Élodie");
    let data = check(get("data"), 200).await.json::<Value>().await.unwrap();
    assert_eq!(data["plays"][0]["name"], "Synthetic");
    assert_eq!(data["plays"][0]["artists"][0]["name"], "Élodie");
    assert!(!data.to_string().contains("never-return"));
    assert!(data.get("binding").is_none());
    assert_eq!(data["likedSongs"]["needsLibraryAccess"], false);
    let liked = check(get("playlists/liked-songs"), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(liked["stored"], 0);
    let list = check(get("playlists/List1"), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(list["tracks"][1]["kind"], "missing");
    assert_eq!(list["stored"], 2);
    let found = check(get("playlists/List1?q=elodie+album"), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(found["total"], 1);
    let search = check(get("playlist-search?q=elodie"), 200).await;
    assert!(search.headers().contains_key("server-timing"));
    let hits = search.json::<Value>().await.unwrap();
    assert_eq!(hits["matches"].as_array().unwrap().len(), 2);
    assert_eq!(hits["matches"][0]["count"], 1);
    let insights = check(get("insights"), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    let song = &insights["mostPlaylists"]["songs"][0];
    assert_eq!(song["playlistCount"], 2);
    assert_eq!(song["playlists"][0]["name"], "Alpha");
    assert_eq!(
        insights["othersPlaylists"]["playlists"][0]["owner"]["url"],
        "https://open.spotify.com/user/a%2Bb"
    );
    playlists(client, token).await;
}

// The phone app's playlists. `reads.sql` gives another account a playlist with
// the id ReadsList, and reads.rs checks that its owner can open it.
async fn playlists(client: &Client, token: &str) {
    let read = |path: String, status: u16| {
        let url = format!("{URL}/api/v1/music/playlists{path}");
        let request = client.get(url).bearer_auth(token);
        async move {
            let response = check(request, status).await;
            response.json::<Value>().await.unwrap()
        }
    };
    let ids = |page: &Value| -> Vec<String> {
        let items = page["items"].as_array().unwrap().iter();
        items.map(|i| i["id"].as_str().unwrap().into()).collect()
    };
    let expires = |item: &Value| item["expiresAt"].as_str().unwrap().parse::<DateTime<Utc>>();

    let all = read(String::new(), 200).await;
    assert_eq!(ids(&all), ["liked-songs", "List1", "List2"]);
    assert_eq!(all["nextCursor"], Value::Null);
    assert!(!all.to_string().contains("never-return"));
    let mut zulu = all["items"][1].clone();
    assert!(expires(&zulu).unwrap() > Utc::now());
    let expiry = zulu["expiresAt"].take();
    assert_eq!(
        zulu,
        json!({
            "id":"List1","kind":"playlist","name":"Zulu","imageUrl":null,
            "spotifyUrl":"https://open.spotify.com/playlist/List1",
            "trackCount":2,"tracksState":"ready","match":null,"expiresAt":null
        })
    );
    let liked = &all["items"][0];
    assert_eq!(liked["kind"], "liked_songs");
    assert_eq!(liked["tracksState"], "not_read_yet");
    assert_eq!(liked["trackCount"], Value::Null);

    // One at a time, each cursor leads to the next and the last page has none.
    // Liked Songs that were never read get a new time on every request.
    let mut paged = vec![];
    let mut cursor = String::new();
    loop {
        let mut page = read(format!("?limit=1{cursor}"), 200).await;
        assert_eq!(page["items"].as_array().unwrap().len(), 1);
        paged.push(page["items"][0].take());
        assert!(paged.len() <= 3);
        let Some(next) = page["nextCursor"].as_str() else {
            break;
        };
        cursor = format!("&cursor={next}");
    }
    assert_eq!(paged[1..], all["items"].as_array().unwrap()[1..]);
    assert_eq!(paged[0]["id"], "liked-songs");
    assert_eq!(paged.len(), 3);

    let song = json!({
        "position":0,"kind":"song","title":"Synthetic","podcast":null,"addedAt":null,
        "spotifyUrl":"https://open.spotify.com/track/Song1",
        "imageUrl":"https://example.test/cover",
        "album":{"name":"Album","spotifyUrl":"https://open.spotify.com/album/Album1"},
        "artists":[{"name":"Élodie","spotifyUrl":"https://open.spotify.com/artist/Artist1"}],
        "expiresAt":expiry
    });
    // Its details expired and are read again.
    let pending = json!({
        "position":1,"kind":"pending","title":null,"podcast":null,
        "addedAt":"2026-01-02T03:04:05.000Z","spotifyUrl":null,"imageUrl":null,
        "album":null,"artists":[],"expiresAt":expiry
    });
    let found = read("?q=elodie".into(), 200).await;
    assert_eq!(ids(&found), ["List1", "List2"]);
    assert_eq!(found["items"][0]["match"], json!({"count":1,"track":song}));

    let list = read("/List1".into(), 200).await;
    let mut head = all["items"][1].clone();
    head.as_object_mut().unwrap().remove("match");
    assert_eq!(
        list,
        json!({"playlist":head,"isUpdating":false,"total":2,"items":[song,pending],"nextCursor":null})
    );
    let first = read("/List1?limit=1".into(), 200).await;
    assert_eq!(first["items"], json!([song]));
    assert_eq!(first["total"], 2);
    let next = first["nextCursor"].as_str().unwrap();
    let last = read(format!("/List1?limit=1&cursor={next}"), 200).await;
    assert_eq!(last["items"], json!([pending]));
    assert_eq!(last["playlist"], head);
    assert_eq!(last["nextCursor"], Value::Null);
    let recent = read("/List1?sort=recently_added".into(), 200).await;
    assert_eq!(recent["items"], json!([pending, song]));
    let matching = read("/List1?q=elodie".into(), 200).await;
    assert_eq!(matching["items"], json!([song]));
    assert_eq!(matching["total"], 1);
    let liked = read("/liked-songs".into(), 200).await;
    assert_eq!(liked["items"], json!([]));

    // Unknown, not in the library, in another form, and another account's.
    for id in ["Unknown", "unlisted", "not-an-id!", "ReadsList"] {
        let missing = read(format!("/{id}"), 404).await;
        assert_eq!(missing["error"]["code"], "not_found", "{id}");
    }
    for (query, field) in [
        ("?limit=0", "limit"),
        ("?cursor=bad", "cursor"),
        ("/List1?sort=name", "sort"),
    ] {
        let invalid = read(query.into(), 422).await;
        assert_eq!(invalid["error"]["issues"][0]["path"], field);
    }
}
