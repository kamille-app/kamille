use super::*;
use crate::{
    core::{
        playlists::{
            LIKED, LIST, TRACKS, Track, decode, encode, liked, playlist, recent_key, track,
            tracks_state,
        },
        search::{fold, words},
    },
    outbound::cache::scan,
};
use axum::extract::Path;
use chrono::Utc;
use kamille_platform::{
    database::Error,
    reply::{invalid, not_found},
};
use kamille_shared::{
    pagination::{cursor_issue, limit, param},
    text::js_trim,
};
use std::collections::{BTreeMap, HashMap};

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
    let cache = match open(&pool, writer, &user).await {
        Ok(c) => c,
        Err(r) => return Ok(r),
    };
    let metadata = reads::playlists(&pool, &user.id, &cache.binding)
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
        .map_err(ApiError::mobile)?;
    let mut hits = HashMap::<String, (usize, Track)>::new();
    if !page.words.is_empty() {
        let readable = metadata
            .iter()
            .filter(|(id, read)| tracks_state(id == LIKED, cache.library, read) == "ready")
            .map(|(id, _)| id.as_str())
            .collect::<std::collections::HashSet<_>>();
        if !readable.is_empty() {
            scan(&cache, None, &page.words, 0, |id, track| {
                if readable.contains(id) && track.named() {
                    hits.entry(id.to_owned()).or_insert((0, track)).0 += 1;
                }
            })
            .await
            .map_err(ApiError::mobile)?;
        }
    }
    let now = Utc::now().timestamp_millis();
    let mut total = 0;
    let mut items = Vec::new();
    for (id, read) in metadata {
        let raw = if id == LIKED {
            liked(Some(&read), cache.ttl(), now)
        } else if let Some(found) = assets.get("playlist", &id, now) {
            found.item
        } else {
            continue;
        };
        let Some(mut item) = playlist(&raw, &read, cache.library, false, now) else {
            continue;
        };
        let ready = tracks_state(id == LIKED, cache.library, &read) == "ready";
        // Never reveal even a search match for a playlist whose access ended.
        let hit = hits
            .remove(&id)
            .filter(|(_, track)| ready && track.expires_at > now);
        if hit.is_none() && !page.words.is_empty() {
            let title = fold(&raw.details.name);
            if !page.words.iter().all(|word| title.contains(word)) {
                continue;
            }
        }
        if total >= page.offset && items.len() < page.limit {
            item["match"] =
                json!(hit.map(|(count, found)| json!({"count":count,"track":track(&found)})));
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
    not_found("Playlist not found.")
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
    let cache = match open(&pool, writer, &user).await {
        Ok(c) => c,
        Err(r) => return Ok(r),
    };
    if id != LIKED
        && (!(1..=64).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        return Ok(missing());
    }
    let read = reads::playlist(&pool, &user.id, &cache.binding, &id)
        .await
        .map_err(ApiError::mobile)?;
    let Some(read) = read else {
        return Ok(missing());
    };
    let now = Utc::now().timestamp_millis();
    let raw = if id == LIKED {
        liked(Some(&read), cache.ttl(), now)
    } else {
        let assets = cache
            .resources([id.as_str()])
            .await
            .map_err(ApiError::mobile)?;
        let Some(found) = assets.get("playlist", &id, now) else {
            return Ok(missing());
        };
        found.item
    };
    let (items, total) = if tracks_state(id == LIKED, cache.library, &read) == "ready" {
        tracks(&cache, &id, &page, read.stored as usize)
            .await
            .map_err(ApiError::mobile)?
    } else {
        (Vec::new(), 0)
    };
    let now = Utc::now().timestamp_millis();
    let Some(playlist) = playlist(&raw, &read, cache.library, true, now) else {
        return Ok(missing());
    };
    present(
        &cache,
        json!({
            "playlist": playlist,
            "isUpdating": read.updating(),
            "items": items,
            "total": total,
            "nextCursor": page.next(TRACKS, total),
        }),
    )
    .await
}

async fn tracks(
    cache: &Cache,
    id: &str,
    page: &Page,
    stored: usize,
) -> Result<(Vec<Value>, usize), Error> {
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
    let now = Utc::now().timestamp_millis();
    let shown = tracks.iter().filter(|track| track.expires_at > now);
    Ok((shown.map(track).collect(), total))
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
