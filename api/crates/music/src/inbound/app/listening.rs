use super::*;
use crate::core::{
    listening::{range, ranked, song},
    time::{Position, cursor, expiry, now},
};
use chrono::{SecondsFormat, Utc};
use kamille_platform::reply::invalid;
use kamille_shared::{
    dates::iso,
    json::rows,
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
        .map_err(failure)?;
    // A missing song still occupies a place on this page.
    let next = (plays.len() > limit).then(|| {
        let (at, id, _) = &plays[limit - 1];
        format!("{}_{id}", at.to_rfc3339_opts(SecondsFormat::Millis, true))
    });
    let assets = cache
        .resources(plays.iter().take(limit).map(|p| p.1.as_str()))
        .await
        .map_err(failure)?;
    let items = plays
        .into_iter()
        .take(limit)
        .filter_map(|(at, id, end)| {
            let track = assets.get("track", &id)?;
            let until = expiry(&track)
                .min(end.timestamp_millis())
                .min(at.timestamp_millis() + cache.ttl());
            if until <= now() {
                return None;
            }
            let mut item = song(&track, until);
            item["playedAt"] = json!(at.to_rfc3339_opts(SecondsFormat::Millis, true));
            Some(item)
        })
        .collect();
    Ok((items, next))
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
    let entries = cache.fetch("lists", None, None, 0).await.map_err(failure)?;
    let entries = rows(&entries)
        .iter()
        .filter(|r| r["range"] == range && (r["kind"] == "artist" || r["kind"] == "track"))
        .collect::<Vec<_>>();
    let ids = entries
        .iter()
        .filter_map(|r| r["id"].as_str())
        .collect::<Vec<_>>();
    let assets = cache.resources(ids).await.map_err(failure)?;
    let mut tracks = Vec::new();
    let mut artists = Vec::new();
    for entry in entries {
        let kind = entry["kind"].as_str().ok_or(ApiError::Mobile)?;
        let id = entry["id"].as_str().ok_or(ApiError::Mobile)?;
        let Some(item) = assets.get(kind, id) else {
            continue;
        };
        let until = expiry(&item).min(expiry(entry));
        if until > now() {
            let target = if kind == "track" {
                &mut tracks
            } else {
                &mut artists
            };
            target.push(ranked(
                kind,
                &item,
                entry["position"].as_i64().ok_or(ApiError::Mobile)?,
                until,
            ));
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
    let synced = reads::last_synced(&pool, &user.id).await.map_err(failure)?;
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
