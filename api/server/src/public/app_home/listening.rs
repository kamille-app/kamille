use super::*;
use crate::{
    activity_stats::iso as synced_iso,
    database::PREPARE,
    pagination::{invalid, param},
};
use chrono::{DateTime, NaiveDateTime, SecondsFormat, Utc};
use music::{cache::Cache, cursor, expiry, iso, now, rows};
use serde_json::Value;

pub(in crate::public) fn limit(params: &Params, issues: &mut Vec<Value>) -> usize {
    let raw = param(params, "limit").unwrap_or("20");
    if raw.len() <= 3
        && raw.bytes().all(|b| b.is_ascii_digit())
        && let Ok(n @ 1..=100) = raw.parse::<usize>()
    {
        return n;
    }
    issues.push(json!({"path":"limit","message":"limit must be from 1 to 100"}));
    0
}

pub(in crate::public) fn cursor_issue() -> Value {
    json!({"path":"cursor","message":"cursor must be a nextCursor from this list"})
}

pub(in crate::public) fn link(item: &Value) -> Value {
    json!({"name":item["name"],"spotifyUrl":item["url"]})
}

// Build an allowlist. Cache rows also contain internal artist and album ids.
fn song(item: &Value, until: i64) -> Value {
    json!({
        "title":item["name"],"spotifyUrl":item["url"],"imageUrl":item["album"]["image"],
        "album":link(&item["album"]), "artists":rows(&item["artists"]).iter().map(link).collect::<Vec<_>>(),
        "expiresAt":iso(until),
    })
}

type Position<'a> = (DateTime<Utc>, Option<&'a str>);

async fn recent(
    pool: &PgPool,
    user: &str,
    cache: &Cache,
    limit: usize,
    before: Option<Position<'_>>,
) -> Result<(Vec<Value>, Option<String>), ApiError> {
    let plays = sqlx::query_as::<_, (DateTime<Utc>, String, DateTime<Utc>)>(
        "SELECT played_at,track_id,expires_at FROM public.kamille_api_music_plays
           WHERE user_id=$1 AND binding=$2 AND played_at>$3
             AND ($4::timestamptz IS NULL OR played_at<$4 OR (played_at=$4 AND track_id<$5))
           ORDER BY played_at DESC,track_id DESC LIMIT $6",
    )
    .bind(user)
    .bind(&cache.binding)
    .bind(Utc::now() - chrono::Duration::days(cache.days.into()))
    .bind(before.map(|p| p.0))
    .bind(before.and_then(|p| p.1))
    .bind((limit + 1) as i64)
    .persistent(*PREPARE)
    .fetch_all(pool)
    .await
    .map_err(ApiError::mobile)?;
    // A missing song still occupies a place on this page.
    let next = (plays.len() > limit).then(|| {
        let (at, id, _) = &plays[limit - 1];
        format!("{}_{id}", at.to_rfc3339_opts(SecondsFormat::Millis, true))
    });
    let assets = cache
        .resources(plays.iter().take(limit).map(|p| p.1.as_str()))
        .await
        .map_err(|_| ApiError::Mobile)?;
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
    let cache = match cache(&pool, writer, &user).await {
        Ok(c) => c,
        Err(r) => return Ok(r),
    };
    let (items, next) = recent(&pool, &user.id, &cache, limit, before).await?;
    present(&cache, json!({"items":items,"nextCursor":next})).await
}

fn range(period: &str) -> Option<&'static str> {
    match period {
        "four_weeks" => Some("short_term"),
        "six_months" => Some("medium_term"),
        "one_year" => Some("long_term"),
        _ => None,
    }
}

fn ranked(kind: &str, item: &Value, position: i64, until: i64) -> Value {
    let mut value = if kind == "track" {
        song(item, until)
    } else {
        json!({"name":item["name"],"spotifyUrl":item["url"],"imageUrl":item["image"],"expiresAt":iso(until)})
    };
    value["rank"] = json!(position + 1);
    value
}

async fn ranking(cache: &Cache, range: &str) -> Result<(Vec<Value>, Vec<Value>), ApiError> {
    let entries = cache
        .fetch("lists", None, None, 0)
        .await
        .map_err(|_| ApiError::Mobile)?;
    let entries = rows(&entries)
        .iter()
        .filter(|r| r["range"] == range && (r["kind"] == "artist" || r["kind"] == "track"))
        .collect::<Vec<_>>();
    let ids = entries
        .iter()
        .filter_map(|r| r["id"].as_str())
        .collect::<Vec<_>>();
    let assets = cache.resources(ids).await.map_err(|_| ApiError::Mobile)?;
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
    let cache = match cache(&pool, writer, &user).await {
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
    let cache = match cache(&pool, writer, &user).await {
        Ok(c) => c,
        Err(r) => return Ok(r),
    };
    let (mut tracks, mut artists) = ranking(&cache, "short_term").await?;
    let synced = sqlx::query_scalar::<_, Option<NaiveDateTime>>(
        "SELECT last_synced_at FROM public.kamille_api_music_connection
          WHERE user_id=$1 AND status='connected'",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(ApiError::mobile)?
    .flatten();
    let (mut plays, _) = recent(&pool, &user.id, &cache, 12, None).await?;
    plays.truncate(3);
    tracks.truncate(3);
    artists.truncate(3);
    present(
        &cache,
        json!({
            "lastSyncedAt": synced.map(synced_iso),
            "recentPlays": plays,
            "topTracks": tracks,
            "topArtists": artists,
        }),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_periods_and_rank_are_independent_of_cache_labels_and_expiry_gaps() {
        assert_eq!(range("one_year"), Some("long_term"));
        assert_eq!(range("six_months"), Some("medium_term"));
        assert_eq!(range("four_weeks"), Some("short_term"));
        assert_eq!(range("short_term"), None);
        let song = json!({"id":"hidden","name":"Title","url":"song","album":{"name":"Album","url":"album","image":"art","id":"hidden"},
            "artists":[{"id":"hidden","url":"artist","name":"Name"}]});
        assert_eq!(
            ranked("track", &song, 4, 1000),
            json!({
                "rank":5,"title":"Title","spotifyUrl":"song","imageUrl":"art",
                "album":{"name":"Album","spotifyUrl":"album"},"artists":[{"name":"Name","spotifyUrl":"artist"}],
                "expiresAt":"1970-01-01T00:00:01.000Z",
            })
        );
    }
}
