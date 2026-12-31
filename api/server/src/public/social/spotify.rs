// Only decrypt songs already admitted by the feed's access rules. Cache
// metadata and ciphertext never become part of a client response.
use super::*;
use crate::public::crypto::Key;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Details {
    name: String,
    image: Option<String>,
    album_id: Option<String>,
    artist_ids: Option<Vec<String>>,
}
fn decrypt(key: &Key, row: &Value) -> Result<Details, ApiError> {
    let bytes = key
        .open(
            row["enc"].as_str().ok_or_else(unavailable)?,
            row["iv"].as_str().ok_or_else(unavailable)?,
        )
        .ok_or_else(unavailable)?;
    serde_json::from_str(&bytes).map_err(|_| unavailable())
}
fn expiry(row: &Value) -> Result<i64, ApiError> {
    row["expiresAt"].as_i64().ok_or_else(unavailable)
}
fn link(kind: &str, id: &str, name: &str) -> Value {
    json!({"id":id,"name":name,"url":format!("https://open.spotify.com/{kind}/{id}")})
}
struct Resource {
    details: Details,
    until: i64,
}

fn song(
    row: &Value,
    details: Details,
    assets: &HashMap<(String, String), Resource>,
    now: i64,
) -> Option<Value> {
    let id = row["id"].as_str()?;
    let album_id = details.album_id?;
    let album = assets.get(&("album".into(), album_id.clone()))?;
    let mut until = expiry(row).ok()?.min(album.until);
    let mut artists = vec![];
    for id in details.artist_ids? {
        let artist = assets.get(&("artist".into(), id.clone()))?;
        until = until.min(artist.until);
        artists.push(link("artist", &id, &artist.details.name));
    }
    if until <= now {
        return None;
    }
    let mut v = link("track", id, &details.name);
    v["artists"] = json!(artists);
    v["album"] = link("album", &album_id, &album.details.name);
    v["image"] = json!(album.details.image);
    v["addedAt"] = row["addedAt"].clone();
    v["expiresAt"] = json!(until);
    Some(v)
}

pub(super) async fn render(
    writer: &PgPool,
    viewer: &str,
    row: Value,
) -> Result<Option<Value>, ApiError> {
    let key = Key::load().ok_or_else(unavailable)?;
    let id = row["playlistId"].as_str().ok_or_else(unavailable)?;
    let liked = id == "liked-songs";
    let playlist = if liked {
        json!({"id":id,"name":"Liked Songs","url":"https://open.spotify.com/collection/tracks","image":null})
    } else {
        let details = decrypt(&key, &row)?;
        let mut playlist = link("playlist", id, &details.name);
        playlist["image"] = json!(details.image);
        playlist
    };
    let mut tracks = vec![];
    let mut related = HashSet::new();
    for track in row["tracks"].as_array().ok_or_else(unavailable)? {
        let data = decrypt(&key, track)?;
        related.extend(data.album_id.iter().cloned());
        related.extend(data.artist_ids.iter().flatten().cloned());
        tracks.push((track, data));
    }
    let mut assets = HashMap::new();
    let ids: Vec<_> = related.into_iter().collect();
    for batch in ids.chunks(5000) {
        let result: Value = sqlx::query_scalar("SELECT public.kamille_api_feed_related($1,$2,$3)")
            .bind(viewer)
            .bind(row["id"].as_str())
            .bind(batch)
            .persistent(*PREPARE)
            .fetch_one(writer)
            .await
            .map_err(|e| ApiError::database(e, "Failed to load playlist metadata"))?;
        for resource in result.as_array().ok_or_else(unavailable)? {
            let name = resource["kind"].as_str().ok_or_else(unavailable)?;
            let item_id = resource["id"].as_str().ok_or_else(unavailable)?;
            assets.insert(
                (name.to_owned(), item_id.to_owned()),
                Resource {
                    details: decrypt(&key, resource)?,
                    until: expiry(resource)?,
                },
            );
        }
    }
    let now = chrono::Utc::now().timestamp_millis();
    let mut songs: Vec<_> = tracks
        .into_iter()
        .filter_map(|(r, d)| song(r, d, &assets, now))
        .collect();
    let mut until = expiry(&row)?;
    if songs.is_empty() || until <= now {
        return Ok(None);
    }
    if liked {
        for item in &songs {
            until = until.min(expiry(item)?);
        }
    }
    let count = songs.len();
    songs.truncate(50);
    // Use an allowlist to keep the encrypted envelope out of all responses.
    let mut out = json!({"playlist":playlist,"songCount":count,"sortAt":songs[0]["addedAt"],"songs":songs,"expiresAt":until});
    for k in [
        "id",
        "type",
        "event",
        "day",
        "authorName",
        "authorUsername",
        "userId",
        "likesCount",
        "commentsCount",
        "didUserLike",
    ] {
        out[k] = row[k].clone();
    }
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn details(name: &str) -> Details {
        Details {
            name: name.into(),
            image: None,
            album_id: None,
            artist_ids: None,
        }
    }
    fn track() -> Details {
        Details {
            album_id: Some("release".into()),
            artist_ids: Some(vec!["person".into()]),
            ..details("Song")
        }
    }
    #[test]
    fn playback_metadata_never_outlives_album_or_artist() {
        let mut assets = HashMap::new();
        let row =
            json!({"id":"song","expiresAt":100,"addedAt":"2026-01-01T00:00:00.000Z","enc":"never"});
        assets.insert(
            ("album".into(), "release".into()),
            Resource {
                details: details("Album"),
                until: 80,
            },
        );
        assert!(song(&row, track(), &assets, 10).is_none());
        assets.insert(
            ("artist".into(), "person".into()),
            Resource {
                details: details("Artist"),
                until: 30,
            },
        );
        let visible = song(&row, track(), &assets, 10).unwrap();
        assert_eq!(visible["expiresAt"], 30);
        assert!(visible.get("enc").is_none());
        assert!(song(&row, track(), &assets, 30).is_none());
    }
}
