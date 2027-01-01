use super::*;
use crate::{
    core::{playlists::Track, search::words},
    outbound::cache::scan,
};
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
        .map_err(failure)?
        .ok_or_else(missing)?;
    let now = Utc::now().timestamp_millis();
    let item = if is_liked {
        let mut item = liked(Some(&read), cache.ttl(), now);
        item.details.count.get_or_insert(read.stored);
        item
    } else {
        let assets = cache.resources([id.as_str()]).await.map_err(failure)?;
        let mut item = assets.get("playlist", &id, now).ok_or_else(missing)?.item;
        item.expires_at = item.expires_at.min(read.listed.ok_or_else(missing)?);
        item
    };
    let needs = is_liked && !cache.library;
    let state = if needs {
        "pending"
    } else if read.refused {
        "refused"
    } else if read.readable() {
        "ok"
    } else {
        "pending"
    };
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
        total = read.stored
    }
    let now = Utc::now().timestamp_millis();
    if item.expires_at <= now || !cache.current().await.map_err(failure)? {
        return Err(missing());
    }
    let details = item.details;
    let playlist = json!({"id":id,"name":details.name,"url":item.url,"image":details.image,
        "description":details.description,"count":details.count,"expiresAt":item.expires_at});
    Ok(Json(json!({"playlist":playlist,"state":state,"refreshing":read.updating(),"stored":read.stored,"total":total,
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
        let mut hits: HashMap<String, (usize, Track)> = HashMap::new();
        scan(&cache, None, &words, 0, |list, track| {
            if track.named() {
                hits.entry(list.to_owned()).or_insert((0, track)).0 += 1;
            }
        })
        .await
        .map_err(failure)?;
        let ids = reads::playlist_ids(&pool, &user.id, &cache.binding)
            .await
            .map_err(failure)?;
        let now = Utc::now().timestamp_millis();
        for id in ids {
            if let Some((count, track)) = hits.remove(&id)
                && track.expires_at > now
            {
                result.push(json!({"playlistId":id,"count":count,"song":{
                    "name":track.name,"kind":track.kind,"album":track.album.map(|album| album.name),
                    "artists":track.artists.iter().map(|artist| &artist.name).collect::<Vec<_>>()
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
