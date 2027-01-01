use super::*;
use crate::{core::search::words, outbound::cache::scan};
use axum::extract::Path;
use kamille_shared::text::query_number;
use std::{collections::HashMap, time::Instant};

fn missing() -> ApiError {
    ApiError::not_found("Playlist not found.")
}

pub(super) async fn playlist(
    State(pool): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    Path(id): Path<String>,
    Query(params): Query<Params>,
) -> Web {
    let offset = query_number(param(&params, "offset").unwrap_or("0"));
    let is_liked = id == LIKED;
    if !(0.0..=9007199254740991.0).contains(&offset)
        || offset.fract() != 0.0
        || (!is_liked
            && (!(1..=64).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_alphanumeric())))
    {
        return Err(missing());
    }
    let offset = offset as i64;
    let cache = open(writer, &user.id).await?.ok_or_else(missing)?;
    let read = reads::playlist(&pool, &user.id, &cache.binding, &id)
        .await
        .map_err(failure)?;
    let stored = read["stored"].as_i64().ok_or_else(missing)?;
    let playlist = if is_liked {
        let mut v = liked(&read, cache.ttl());
        v["description"] = Value::Null;
        v["count"] = json!(read["count"].as_i64().unwrap_or(stored));
        v
    } else {
        let item = cache
            .resources([id.as_str()])
            .await
            .map_err(failure)?
            .get("playlist", &id)
            .ok_or_else(missing)?;
        json!({"id":id,"name":item["name"],"url":item["url"],"image":item["image"],"description":item["description"],
          "count":item["count"],"expiresAt":expiry(&item).min(read["listed"].as_i64().ok_or_else(missing)?)})
    };
    let needs = is_liked && !cache.library;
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
    .await
    .map_err(failure)?;
    if words.is_empty() {
        total = stored
    }
    if expiry(&playlist) <= now() || !cache.current().await.map_err(failure)? {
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
        && let Some(cache) = open(writer, &user.id).await?
    {
        let mut hits: HashMap<String, (usize, Value)> = HashMap::new();
        scan(&cache, None, &words, 0, |list, v| {
            if v["name"].as_str().is_some_and(|s| !s.is_empty()) {
                hits.entry(list.to_owned()).or_insert((0, v)).0 += 1;
            }
        })
        .await
        .map_err(failure)?;
        let ids = reads::playlist_ids(&pool, &user.id, &cache.binding)
            .await
            .map_err(failure)?;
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
        if !cache.current().await.map_err(failure)? {
            result.clear()
        }
    }
    let timing = format!("search;dur={:.1}", start.elapsed().as_secs_f64() * 1000.);
    Ok(([("server-timing", timing)], Json(json!({"matches":result}))).into_response())
}
