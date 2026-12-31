use super::*;
use serde::Deserialize;
use std::{sync::LazyLock, time::Instant};
use unicode_normalization::UnicodeNormalization;

fn missing() -> ApiError {
    ApiError::not_found("Playlist not found.")
}

pub(in crate::public) fn fold(input: &str) -> String {
    static MARK: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"\p{M}+").unwrap());
    let normalized = input.nfkd().collect::<String>();
    let mut result = String::new();
    for ch in MARK.replace_all(&normalized, "").to_lowercase().chars() {
        match ch {
            'ß' => result.push_str("ss"),
            'ø' => result.push('o'),
            'æ' => result.push_str("ae"),
            'œ' => result.push_str("oe"),
            'ł' => result.push('l'),
            'đ' | 'ð' => result.push('d'),
            'þ' => result.push_str("th"),
            'ı' => result.push('i'),
            _ => result.push(ch),
        }
    }
    result
}
pub(in crate::public) fn words(input: &str) -> Vec<String> {
    let raw = input.chars().filter(|c| *c != '\0').collect::<String>();
    let cut: Vec<_> = raw.encode_utf16().take(200).collect();
    fold(&String::from_utf16_lossy(&cut))
        .split(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}
fn matches(view: &Value, words: &[String]) -> bool {
    let mut text = vec![view["name"].as_str().unwrap_or_default()];
    text.extend(
        rows(&view["artists"])
            .iter()
            .filter_map(|a| a["name"].as_str()),
    );
    text.extend([
        view["album"]["name"].as_str().unwrap_or_default(),
        view["show"].as_str().unwrap_or_default(),
    ]);
    let text = fold(&text.join(" \u{1} "));
    words.iter().all(|w| text.contains(w))
}
#[derive(Deserialize, Default)]
struct Entry {
    name: Option<String>,
    album: Option<String>,
    artists: Option<Vec<String>>,
    image: Option<String>,
    show: Option<String>,
}
fn view(cache: &Cache, assets: &Resources, row: &Value) -> Result<Value, ApiError> {
    let mut v = json!({"position":row["position"],"kind":row["kind"],"addedAt":row["addedAt"].as_i64().and_then(iso),
        "show":null,"album":null,"artists":[],"image":null,"url":null,"name":null,"expiresAt":row["expiresAt"]});
    if row["kind"] == "track" {
        if let Some(song) = row["id"].as_str().and_then(|id| assets.get("track", id)) {
            v["name"] = song["name"].clone();
            v["url"] = song["url"].clone();
            v["image"] = song["album"]["image"].clone();
            v["artists"] = json!(
                rows(&song["artists"])
                    .iter()
                    .map(|a| json!({"name":a["name"],"url":a["url"]}))
                    .collect::<Vec<_>>()
            );
            v["album"] = json!({"name":song["album"]["name"],"url":song["album"]["url"]});
            v["expiresAt"] = json!(expiry(row).min(expiry(&song)));
        } else {
            v["kind"] = json!("missing");
        }
    } else {
        let details: Entry = if row["enc"].is_string() && row["iv"].is_string() {
            cache.decrypt(row)?
        } else {
            Entry::default()
        };
        if row["kind"] == "episode"
            && let Some(id) = row["id"].as_str()
        {
            v["url"] = json!(format!("https://open.spotify.com/episode/{id}"));
        }
        v["name"] = json!(details.name);
        v["image"] = json!(details.image);
        v["show"] = json!(details.show);
        v["artists"] = json!(
            details
                .artists
                .unwrap_or_default()
                .iter()
                .map(|name| json!({"name":name,"url":null}))
                .collect::<Vec<_>>()
        );
        if let Some(album) = details.album.filter(|s| !s.is_empty()) {
            v["album"] = json!({"name":album,"url":null})
        }
    }
    Ok(v)
}

// Only hold one batch of encrypted rows and their song details. The
// unfiltered case asks Postgres for a single page, never the full library.
pub(in crate::public) async fn scan(
    cache: &Cache,
    playlist: Option<&str>,
    words: &[String],
    offset: i64,
    mut take: impl FnMut(&str, Value),
) -> Result<(), ApiError> {
    let page = words.is_empty();
    let ids = playlist.map(|id| [id.to_string()]);
    let mut after: Option<String> = None;
    let mut position = offset;
    loop {
        let block = cache
            .fetch(
                if page { "page" } else { "scan" },
                ids.as_ref().map(|ids| ids.as_slice()),
                after.as_deref(),
                position,
            )
            .await?;
        let tracks = rows(&block);
        let assets = cache
            .resources(
                tracks
                    .iter()
                    .filter(|r| r["kind"] == "track")
                    .filter_map(|r| r["id"].as_str()),
            )
            .await?;
        for row in tracks {
            let track = view(cache, &assets, row)?;
            if page || matches(&track, words) {
                take(row["playlist"].as_str().ok_or_else(failed)?, track)
            }
        }
        if page || tracks.len() < 1000 {
            break;
        }
        let last = &tracks[tracks.len() - 1];
        after = Some(last["playlist"].as_str().ok_or_else(failed)?.to_owned());
        position = last["position"].as_i64().ok_or_else(failed)?;
    }
    Ok(())
}

pub(super) async fn playlist(
    State(pool): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    Path(id): Path<String>,
    Query(params): Query<Params>,
) -> Web {
    let offset = crate::watching::query_number(param(&params, "offset").unwrap_or("0"));
    let liked = id == LIKED;
    if !(0.0..=9007199254740991.0).contains(&offset)
        || offset.fract() != 0.0
        || (!liked
            && (!(1..=64).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_alphanumeric())))
    {
        return Err(missing());
    }
    let offset = offset as i64;
    let cache = Cache::load(writer, &user.id).await?.ok_or_else(missing)?;
    let read = cache.read(&pool, &id).await?;
    let stored = read["stored"].as_i64().ok_or_else(missing)?;
    let playlist = if liked {
        let mut v = cache.liked(&read);
        v["description"] = Value::Null;
        v["count"] = json!(read["count"].as_i64().unwrap_or(stored));
        v
    } else {
        let item = cache
            .resources([id.as_str()])
            .await?
            .get("playlist", &id)
            .ok_or_else(missing)?;
        json!({"id":id,"name":item["name"],"url":item["url"],"image":item["image"],"description":item["description"],
          "count":item["count"],"expiresAt":expiry(&item).min(read["listed"].as_i64().ok_or_else(missing)?)})
    };
    let needs = liked && !cache.library;
    let state = if needs {
        "pending"
    } else if read["refused"] == true {
        "refused"
    } else if stored > 0 || read["complete"] == true {
        "ok"
    } else {
        "pending"
    };
    let refreshing =
        read["refreshing"] == true || read["count"].as_i64().is_some_and(|n| n > stored);
    let words = words(param(&params, "q").unwrap_or_default());
    let mut tracks = Vec::new();
    let mut total = 0;
    scan(&cache, Some(&id), &words, offset, |_, v| {
        if words.is_empty() || (offset..offset + 100).contains(&total) {
            tracks.push(v)
        }
        total += 1;
    })
    .await?;
    if words.is_empty() {
        total = stored
    }
    if expiry(&playlist) <= now() || !cache.current().await? {
        return Err(missing());
    }
    Ok(Json(json!({"playlist":playlist,"state":state,"refreshing":refreshing,"stored":stored,"total":total,
        "offset":offset,"next":(offset+100<total).then_some(offset+100),"tracks":tracks,"needsLibraryAccess":needs})).into_response())
}

pub(super) async fn search(
    State(pool): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Web {
    let start = Instant::now();
    let words = words(param(&params, "q").unwrap_or_default());
    let mut result = Vec::new();
    if !words.is_empty()
        && let Some(cache) = Cache::load(writer, &user.id).await?
    {
        let mut hits: HashMap<String, (usize, Value)> = HashMap::new();
        scan(&cache, None, &words, 0, |list, v| {
            if v["name"].as_str().is_some_and(|s| !s.is_empty()) {
                hits.entry(list.to_owned()).or_insert((0, v)).0 += 1;
            }
        })
        .await?;
        let ids = sqlx::query_scalar::<_, String>(
            "SELECT playlist_id FROM public.kamille_api_music_playlists
            WHERE user_id=$1 AND binding=$2 ORDER BY position NULLS FIRST,playlist_id",
        )
        .bind(&user.id)
        .bind(&cache.binding)
        .persistent(*PREPARE)
        .fetch_all(&pool)
        .await
        .map_err(db)?;
        for id in ids {
            if let Some((count, v)) = hits.remove(&id)
                && expiry(&v) > now()
            {
                result.push(json!({"playlistId":id,"count":count,"song":{
                    "name":v["name"],"kind":v["kind"],"album":v["album"]["name"],
                    "artists":rows(&v["artists"]).iter().map(|a|&a["name"]).collect::<Vec<_>>()
                }}));
            }
        }
        if !cache.current().await? {
            result.clear()
        }
    }
    let timing = format!("search;dur={:.1}", start.elapsed().as_secs_f64() * 1000.);
    Ok(([("server-timing", timing)], Json(json!({"matches":result}))).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_words_can_match_different_fields() {
        let track = json!({"name":"Beyoncé","artists":[{"name":"MØ"}],"album":{"name":"Straße"}});
        assert!(matches(&track, &words("Beyo\0nce  MO strasse")));
        assert!(!matches(&track, &words("beyonce missing")));
        assert_eq!(
            words(&format!("{}a", "🎵".repeat(100)))[0].chars().count(),
            100
        );
    }
}
