use super::*;
use crate::{
    database::PREPARE,
    js_trim,
    json::{iso_millis, rows},
    pagination::{cursor_issue, invalid, limit, param},
};
use axum::extract::Path;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use music::{
    LIKED,
    cache::Cache,
    expiry, now,
    playlists::{fold, scan, words},
};
use serde_json::Value;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
};

const LIST: &str = "music-playlists";
const TRACKS: &str = "music-playlist";

fn encode(list: &str, offset: usize) -> String {
    URL_SAFE_NO_PAD.encode(json!([list, offset.to_string()]).to_string())
}
fn decode(list: &str, raw: &str) -> Option<usize> {
    let decoded = URL_SAFE_NO_PAD.decode(raw).ok()?;
    let [tag, text]: [String; 2] = serde_json::from_slice(&decoded).ok()?;
    let n = text.parse::<usize>().ok()?;
    (tag == list && (1..=9_007_199_254_740_991).contains(&n) && encode(list, n) == raw).then_some(n)
}

struct Page {
    words: Vec<String>,
    recent: bool,
    offset: usize,
    limit: usize,
}
impl Page {
    fn parse(params: &Params, list: &str) -> Result<Self, Vec<Value>> {
        let mut issues = Vec::new();
        let query = js_trim(param(params, "q").unwrap_or_default());
        if query.encode_utf16().count() > 200 || query.contains('\0') {
            issues.push(json!({"path":"q","message":"q must be at most 200 characters"}));
        }
        let sort = param(params, "sort").unwrap_or("playlist");
        if list == TRACKS && !matches!(sort, "playlist" | "recently_added") {
            issues.push(
                json!({"path":"sort","message":"sort must be one of playlist, recently_added"}),
            );
        }
        let limit = limit(params, &mut issues);
        let cursor = param(params, "cursor");
        let offset = cursor.and_then(|s| decode(list, s));
        if cursor.is_some() && offset.is_none() {
            issues.push(cursor_issue())
        }
        if !issues.is_empty() {
            return Err(issues);
        }
        Ok(Self {
            words: words(query),
            recent: sort == "recently_added",
            offset: offset.unwrap_or_default(),
            limit,
        })
    }
    fn next(&self, list: &str, total: usize) -> Option<String> {
        let end = self.offset + self.limit;
        (end < total).then(|| encode(list, end))
    }
}

fn tracks_state(liked: bool, library: bool, read: &Value) -> &'static str {
    if liked && (!library || read["refused"] == true) {
        "needs_reconnect"
    } else if read["refused"] == true {
        "refused"
    } else if read["complete"] == true || read["stored"].as_i64().unwrap_or(0) > 0 {
        "ready"
    } else {
        "not_read_yet"
    }
}

fn playlist(item: &Value, read: &Value, library: bool, detail: bool) -> Option<Value> {
    let liked = item["id"] == LIKED;
    let state = tracks_state(liked, library, read);
    let count = if liked && state != "ready" {
        &Value::Null
    } else if liked && detail && item["count"].is_null() {
        &read["stored"]
    } else {
        &item["count"]
    };
    let end = if liked {
        expiry(item)
    } else {
        expiry(item).min(read["listed"].as_i64()?)
    };
    if end <= now() {
        return None;
    }
    Some(json!({
        "id":item["id"],"kind":if liked {"liked_songs"} else {"playlist"},
        "name":item["name"],"spotifyUrl":item["url"],"imageUrl":item["image"],
        "trackCount":count,"tracksState":state,"expiresAt":iso_millis(end),
    }))
}

fn track(item: &Value) -> Value {
    let kind = match item["kind"].as_str() {
        Some("track") => "song",
        Some("episode") => "episode",
        Some("local") => "local_file",
        Some("missing") => "pending",
        _ => "unavailable",
    };
    json!({
        "position":item["position"],"kind":kind,"title":item["name"],"spotifyUrl":item["url"],"imageUrl":item["image"],
        "album":(!item["album"].is_null()).then(||listening::link(&item["album"])),
        "artists":rows(&item["artists"]).iter().map(listening::link).collect::<Vec<_>>(),
        "podcast":item["show"],"addedAt":item["addedAt"],"expiresAt":iso_millis(expiry(item)),
    })
}

pub(super) async fn list(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let page = match Page::parse(&params, LIST) {
        Ok(p) => p,
        Err(issues) => return Ok(invalid(issues)),
    };
    let cache = match cache(&pool, writer, &user).await {
        Ok(c) => c,
        Err(r) => return Ok(r),
    };
    let metadata = sqlx::query_as::<_, (String, Value)>(
        "SELECT playlist_id,jsonb_build_object(
            'listed',floor(extract(epoch FROM listed_until)*1000),
            'read',floor(extract(epoch FROM read_until)*1000),
            'count',item_count,'refused',refused,'complete',complete,'stored',stored)
         FROM public.kamille_api_music_playlists WHERE user_id=$1 AND binding=$2
         ORDER BY position NULLS FIRST,playlist_id",
    )
    .bind(&user.id)
    .bind(&cache.binding)
    .persistent(*PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(ApiError::mobile)?;
    let assets = cache
        .resources(
            metadata
                .iter()
                .map(|(id, _)| id.as_str())
                .filter(|id| *id != LIKED),
        )
        .await
        .map_err(|_| ApiError::Mobile)?;
    let mut hits = HashMap::<String, (usize, Value)>::new();
    if !page.words.is_empty() {
        let readable = metadata
            .iter()
            .filter(|(id, read)| tracks_state(id == LIKED, cache.library, read) == "ready")
            .map(|(id, _)| id.as_str())
            .collect::<std::collections::HashSet<_>>();
        if !readable.is_empty() {
            scan(&cache, None, &page.words, 0, |id, row| {
                if readable.contains(id) && row["name"].as_str().is_some_and(|s| !s.is_empty()) {
                    hits.entry(id.to_owned()).or_insert((0, row)).0 += 1;
                }
            })
            .await
            .map_err(|_| ApiError::Mobile)?;
        }
    }
    let mut total = 0;
    let mut items = Vec::new();
    for (id, read) in metadata {
        let raw = if id == LIKED {
            cache.liked(&read)
        } else if let Some(item) = assets.get("playlist", &id) {
            item
        } else {
            continue;
        };
        let Some(mut item) = playlist(&raw, &read, cache.library, false) else {
            continue;
        };
        // Never reveal even a search match for a playlist whose access ended.
        let hit = hits
            .remove(&id)
            .filter(|(_, row)| item["tracksState"] == "ready" && expiry(row) > now());
        if hit.is_none() && !page.words.is_empty() {
            let title = fold(item["name"].as_str().unwrap_or_default());
            if !page.words.iter().all(|word| title.contains(word)) {
                continue;
            }
        }
        if total >= page.offset && items.len() < page.limit {
            item["match"] =
                json!(hit.map(|(count, row)| json!({"count":count,"track":track(&row)})));
            items.push(item);
        }
        total += 1;
    }
    present(
        &cache,
        json!({"items":items,"nextCursor":page.next(LIST,total)}),
    )
    .await
}

fn missing() -> Response {
    crate::not_found("Playlist not found.")
}

pub(super) async fn detail(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
    Path(id): Path<String>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let page = match Page::parse(&params, TRACKS) {
        Ok(p) => p,
        Err(issues) => return Ok(invalid(issues)),
    };
    let cache = match cache(&pool, writer, &user).await {
        Ok(c) => c,
        Err(r) => return Ok(r),
    };
    if id != LIKED
        && (!(1..=64).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        return Ok(missing());
    }
    let read = cache.read(&pool, &id).await.map_err(|_| ApiError::Mobile)?;
    let Some(stored) = read["stored"].as_u64() else {
        return Ok(missing());
    };
    let raw = if id == LIKED {
        cache.liked(&read)
    } else {
        let assets = cache
            .resources([id.as_str()])
            .await
            .map_err(|_| ApiError::Mobile)?;
        let Some(item) = assets.get("playlist", &id) else {
            return Ok(missing());
        };
        item
    };
    let updating = read["refreshing"] == true || read["count"].as_u64().is_some_and(|n| n > stored);
    let (items, total) = if tracks_state(id == LIKED, cache.library, &read) == "ready" {
        tracks(&cache, &id, &page, stored as usize)
            .await
            .map_err(|_| ApiError::Mobile)?
    } else {
        (Vec::new(), 0)
    };
    let Some(playlist) = playlist(&raw, &read, cache.library, true) else {
        return Ok(missing());
    };
    present(
        &cache,
        json!({
            "playlist": playlist,
            "isUpdating": updating,
            "items": items,
            "total": total,
            "nextCursor": page.next(TRACKS, total),
        }),
    )
    .await
}

// A fixed-width ISO UTC timestamp orders like the instant it represents.
// Sort undated rows last and resolve ties by their position on Spotify.
fn recent_key(row: &Value) -> (Reverse<Option<String>>, i64) {
    (
        Reverse(row["addedAt"].as_str().map(str::to_owned)),
        row["position"].as_i64().unwrap_or_default(),
    )
}

async fn tracks(
    cache: &Cache,
    id: &str,
    page: &Page,
    stored: usize,
) -> Result<(Vec<Value>, usize), ApiError> {
    let mut tracks = Vec::new();
    let mut total = 0;
    if page.recent {
        // The cache's unfiltered page is in playlist order. Match all rows
        // during a batched scan when sorting without a search term.
        let all = [String::new()];
        let words = if page.words.is_empty() {
            &all[..]
        } else {
            &page.words
        };
        // Keep only the newest rows through the end of the requested page.
        let mut newest = BTreeMap::new();
        scan(cache, Some(id), words, 0, |_, item| {
            total += 1;
            newest.insert(recent_key(&item), item);
            if newest.len() > page.offset + page.limit {
                newest.pop_last();
            }
        })
        .await?;
        tracks = newest.into_values().skip(page.offset).collect();
    } else if page.words.is_empty() {
        total = stored;
        if page.offset < total {
            scan(cache, Some(id), &[], page.offset as i64, |_, item| {
                if tracks.len() < page.limit {
                    tracks.push(item)
                }
            })
            .await?;
        }
    } else {
        scan(cache, Some(id), &page.words, 0, |_, item| {
            if total >= page.offset && tracks.len() < page.limit {
                tracks.push(item)
            }
            total += 1;
        })
        .await?;
    }
    Ok((
        tracks
            .iter()
            .filter(|v| expiry(v) > now())
            .map(track)
            .collect(),
        total,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursors_are_canonical_and_bound_to_their_list() {
        let raw = encode(LIST, 1);
        assert_eq!(raw, "WyJtdXNpYy1wbGF5bGlzdHMiLCIxIl0");
        assert_eq!(decode(LIST, &raw), Some(1));
        assert_eq!(decode(TRACKS, &raw), None);
        for bad in [
            encode(LIST, 0),
            encode(LIST, 9_007_199_254_740_992),
            format!("{raw}="),
            URL_SAFE_NO_PAD.encode(r#"["music-playlists","01"]"#),
        ] {
            assert_eq!(decode(LIST, &bad), None);
        }
    }

    #[test]
    fn query_uses_first_value_and_js_character_limits() {
        let mut params = vec![
            ("q".into(), format!(" {} ", "🎵".repeat(100))),
            ("limit".into(), "001".into()),
            ("limit".into(), "0".into()),
            ("sort".into(), "recently_added".into()),
        ];
        let page = Page::parse(&params, TRACKS).unwrap();
        assert_eq!(page.limit, 1);
        assert!(page.recent);
        assert_eq!(page.next(TRACKS, 2), Some(encode(TRACKS, 1)));
        params[0].1.push('a');
        params[3].1 = "recent".into();
        let errors = Page::parse(&params, TRACKS).err().unwrap();
        assert_eq!(errors[0]["path"], "q");
        assert_eq!(errors[1]["path"], "sort");
    }

    #[test]
    fn lost_library_access_hides_existing_likes_and_count() {
        let item = json!({"id":LIKED,"count":17,"expiresAt":now()+60000});
        let read = json!({"stored":17,"complete":true});
        let hidden = playlist(&item, &read, false, true).unwrap();
        assert_eq!(hidden["kind"], "liked_songs");
        assert_eq!(hidden["tracksState"], "needs_reconnect");
        assert!(hidden["trackCount"].is_null());
        let refused = json!({"refused":true,"stored":17});
        assert_eq!(tracks_state(true, true, &refused), "needs_reconnect");
        assert_eq!(tracks_state(false, true, &refused), "refused");
        assert_eq!(tracks_state(true, true, &read), "ready");
        assert_eq!(tracks_state(false, true, &json!({})), "not_read_yet");
    }

    #[test]
    fn translates_provider_kinds_and_sorts_ties_by_position() {
        for (kind, expected) in [
            ("track", "song"),
            ("episode", "episode"),
            ("local", "local_file"),
            ("unavailable", "unavailable"),
            ("missing", "pending"),
        ] {
            let row = track(&json!({"kind":kind,"show":"show","enc":"secret","expiresAt":1000}));
            assert_eq!(row["kind"], expected);
            assert_eq!(row["podcast"], "show");
            assert!(row.get("enc").is_none());
        }
        let mut rows = [
            json!({"position":0,"addedAt":null}),
            json!({"position":1,"addedAt":"2026-01-01T00:00:00.000Z"}),
            json!({"position":3,"addedAt":"2026-02-01T00:00:00.000Z"}),
            json!({"position":2,"addedAt":"2026-02-01T00:00:00.000Z"}),
        ];
        rows.sort_by_key(recent_key);
        assert_eq!(rows.map(|r| r["position"].as_i64().unwrap()), [2, 3, 1, 0]);
    }
}
