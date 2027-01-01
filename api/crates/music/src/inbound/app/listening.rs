use super::*;
use crate::core::{
    listening::{range, ranked, song},
    time::{Position, cursor},
};
use chrono::Utc;
use kamille_platform::reply::invalid;
use kamille_shared::{
    dates::iso,
    pagination::{cursor_issue, limit, param},
};

async fn recent(
    pool: &PgPool,
    user: &str,
    cache: &Cache,
    limit: usize,
    before: Option<Position<'_>>,
) -> Result<(Vec<Value>, Option<String>), ApiError> {
    let since = Utc::now() - chrono::Duration::days(cache.days.into());
    let plays = reads::plays(pool, user, &cache.binding, since, before, limit as u32 + 1)
        .await
        .map_err(ApiError::mobile)?;
    // A missing song still occupies a place on this page.
    let next = (plays.len() > limit).then(|| plays[limit - 1].cursor());
    let plays = &plays[..plays.len().min(limit)];
    let assets = cache
        .resources(plays.iter().map(|play| play.track.as_str()))
        .await
        .map_err(ApiError::mobile)?;
    let now = Utc::now().timestamp_millis();
    let items = plays.iter().filter_map(|play| {
        let mut item = song(&play.song(&assets, cache.ttl(), now)?);
        item["playedAt"] = json!(play.played_at());
        Some(item)
    });
    Ok((items.collect(), next))
}

pub(super) async fn plays(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let mut issues = Vec::new();
    let limit = limit(&params, &mut issues);
    let raw = param(&params, "cursor");
    let before = raw.and_then(cursor);
    if raw.is_some() && before.is_none() {
        issues.push(cursor_issue())
    }
    if !issues.is_empty() {
        return Ok(invalid(issues));
    }
    let cache = match open(&pool, writer, &user).await {
        Ok(c) => c,
        Err(r) => return Ok(r),
    };
    let (items, next) = recent(&pool, &user.id, &cache, limit, before).await?;
    present(&cache, json!({"items":items,"nextCursor":next})).await
}

async fn ranking(cache: &Cache, range: &str) -> Result<(Vec<Value>, Vec<Value>), ApiError> {
    let mut places = cache.lists().await.map_err(ApiError::mobile)?;
    places.retain(|p| p.range == range && (p.kind == "artist" || p.kind == "track"));
    let ids = places.iter().map(|place| place.id.as_str());
    let assets = cache.resources(ids).await.map_err(ApiError::mobile)?;
    let now = Utc::now().timestamp_millis();
    let (mut tracks, mut artists) = (Vec::new(), Vec::new());
    for place in &places {
        if let Some(item) = place.item(&assets, now) {
            let target = if place.kind == "track" {
                &mut tracks
            } else {
                &mut artists
            };
            target.push(ranked(place, &item));
        }
    }
    Ok((tracks, artists))
}

pub(super) async fn top(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
    Query(params): Query<Params>,
    _input: Read,
) -> Result<Response, ApiError> {
    let period = param(&params, "period").unwrap_or("four_weeks");
    let Some(range) = range(period) else {
        return Ok(invalid(vec![
            json!({"path":"period","message":"period must be one of four_weeks, six_months, one_year"}),
        ]));
    };
    let cache = match open(&pool, writer, &user).await {
        Ok(c) => c,
        Err(r) => return Ok(r),
    };
    let (tracks, artists) = ranking(&cache, range).await?;
    present(
        &cache,
        json!({"period":period,"tracks":tracks,"artists":artists}),
    )
    .await
}

pub(super) async fn summary(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
    _input: Read,
) -> Result<Response, ApiError> {
    let cache = match open(&pool, writer, &user).await {
        Ok(c) => c,
        Err(r) => return Ok(r),
    };
    let (mut tracks, mut artists) = ranking(&cache, "short_term").await?;
    let synced = reads::last_synced(&pool, &user.id)
        .await
        .map_err(ApiError::mobile)?;
    let (mut plays, _) = recent(&pool, &user.id, &cache, 12, None).await?;
    plays.truncate(3);
    tracks.truncate(3);
    artists.truncate(3);
    present(
        &cache,
        json!({
            "lastSyncedAt": synced.map(iso),
            "recentPlays": plays,
            "topTracks": tracks,
            "topArtists": artists,
        }),
    )
    .await
}
