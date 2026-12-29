use super::{URL, check};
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
}
