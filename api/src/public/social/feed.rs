// Keep both cursor positions: workout timestamps retain microseconds and
// media advances by whole days, including a single day over the page cap.
use super::profiles::{activities, invalid_cursor};
use super::*;
use crate::{
    feed_page::Position, media_reads::Posters, nutrition::js_trim, pagination::param,
    weekly_goals::viewer_zone,
};
use axum::extract::Query;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{Days, NaiveDate};
use serde::{Deserialize, Serialize};

const CAP: usize = 40;
#[derive(Default, Serialize, Deserialize)]
pub(in crate::public) struct Cursor {
    s: Option<String>,
    c: Option<String>,
    i: Option<String>,
    b: Option<NaiveDate>,
    e: bool,
    #[serde(default)]
    w: bool,
}
impl Cursor {
    pub(in crate::public) fn decode(
        raw: Option<&str>,
    ) -> Result<(Self, Option<Position>), ApiError> {
        let Some(s) = raw.filter(|s| !s.is_empty()) else {
            return Ok((Self::default(), None));
        };
        let decoded = URL_SAFE_NO_PAD.decode(s).map_err(|_| invalid_cursor())?;
        let cursor: Self = serde_json::from_slice(&decoded).map_err(|_| invalid_cursor())?;
        let position = if cursor.w {
            None
        } else {
            Some(
                Position::canonical(
                    cursor.s.clone(),
                    cursor.c.clone().ok_or_else(invalid_cursor)?,
                    cursor.i.as_deref().ok_or_else(invalid_cursor)?,
                )
                .ok_or_else(invalid_cursor)?,
            )
        };
        Ok((cursor, position))
    }
    fn encode(&self) -> String {
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(self).expect("feed cursor"))
    }
}

fn episode_label(episodes: &Value) -> Option<String> {
    let rows = episodes.as_array()?;
    let first = rows.first()?;
    let last = rows.last()?;
    let (s, e) = (first[0].as_i64()?, first[1].as_i64()?);
    let (end, number) = (last[0].as_i64()?, last[1].as_i64()?);
    Some(if rows.len() == 1 {
        format!("S{s} E{e}")
    } else if s != end {
        format!("S{s} E{e} – S{end} E{number}")
    } else if rows.iter().enumerate().all(|(n, r)| r[1] == e + n as i64) {
        format!("S{s} E{e}–E{number}")
    } else {
        format!("Season {s}")
    })
}

fn failed(e: sqlx::Error) -> ApiError {
    ApiError::database(e, "Failed to load feed")
}

pub(in crate::public) async fn updates(
    reader: &PgPool,
    writer: &PgPool,
    viewer: &str,
    since: Option<NaiveDate>,
    before: Option<NaiveDate>,
    key: Option<&str>,
) -> Result<Vec<Value>, ApiError> {
    let mut rows = vec![];
    let mut posters = None;
    let mut ceiling = before;
    loop {
        let data: Value = sqlx::query_scalar("SELECT public.kamille_api_feed_rows($1,$2,$3,$4)")
            .bind(viewer)
            .bind(since)
            .bind(ceiling)
            .bind(key)
            .persistent(*PREPARE)
            .fetch_one(writer)
            .await
            .map_err(failed)?;
        let Value::Array(page) = data else {
            return Err(unavailable());
        };
        let more = page.len() > CAP;
        for mut row in page {
            ceiling = day(&row);
            match row["type"].as_str() {
                Some("book") => {
                    let authors = row["authors"]
                        .as_array()
                        .ok_or_else(unavailable)?
                        .iter()
                        .filter_map(Value::as_str)
                        .map(js_trim)
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(", ");
                    row["authors"] = json!(authors);
                }
                Some("watch") => {
                    if posters.is_none() {
                        posters = Some(Posters::load(reader).await?)
                    }
                    let poster = row
                        .as_object_mut()
                        .ok_or_else(unavailable)?
                        .remove("posterPath");
                    row["posterUrl"] = json!(
                        posters
                            .as_ref()
                            .and_then(|p| p.url(poster.as_ref().and_then(Value::as_str)))
                    );
                    if let Some(numbers) = row
                        .as_object_mut()
                        .ok_or_else(unavailable)?
                        .remove("episodes")
                    {
                        row["episodeLabel"] = json!(episode_label(&numbers));
                    }
                }
                Some("github") => (),
                Some("playlist") => {
                    let Some(item) = spotify::render(writer, viewer, row).await? else {
                        continue;
                    };
                    row = item;
                }
                _ => return Err(unavailable()),
            }
            rows.push(row);
        }
        // Deleted or expired Spotify resources can shrink the page.
        // WITH TIES can fill a whole page with just the newest day. In
        // that case peek at the next page before declaring the feed done.
        let has_boundary =
            rows.len() > CAP && rows.first().and_then(day) != rows.last().and_then(day);
        if !more || has_boundary || key.is_some() || ceiling.is_none() {
            break;
        }
    }
    rows.sort_by(|a, b| {
        b["day"]
            .as_str()
            .cmp(&a["day"].as_str())
            .then_with(|| b["sortAt"].as_str().cmp(&a["sortAt"].as_str()))
            .then_with(|| a["id"].as_str().cmp(&b["id"].as_str()))
    });
    Ok(rows)
}

fn day(row: &Value) -> Option<NaiveDate> {
    row["day"].as_str()?.parse().ok()
}
fn window(rows: &mut Vec<Value>, floor: Option<NaiveDate>) -> (Option<NaiveDate>, bool) {
    let Some(boundary) = rows.get(CAP).and_then(day) else {
        return (floor, false);
    };
    let start = if rows.first().and_then(day) == Some(boundary) {
        Some(boundary)
    } else {
        boundary.succ_opt()
    };
    let cutoff = floor.max(start);
    let total = rows.len();
    rows.retain(|row| day(row) >= cutoff);
    (cutoff, total > rows.len())
}

async fn zone(reader: &PgPool, viewer: &str, request: Option<&str>) -> Result<String, ApiError> {
    let stored: Option<String> = sqlx::query_scalar(
        "SELECT preferences->>'timezone' FROM public.user_preferences WHERE user_id=$1",
    )
    .bind(viewer)
    .persistent(*PREPARE)
    .fetch_optional(reader)
    .await
    .map_err(failed)?
    .flatten();
    if let Some(name) = viewer_zone(reader, request, stored.as_deref())
        .await
        .map_err(failed)?
    {
        return Ok(name);
    }
    Ok(viewer_zone(reader, None, stored.as_deref())
        .await
        .map_err(failed)?
        .unwrap_or_else(|| "UTC".into()))
}

pub(in crate::public) async fn enrich(
    reader: &PgPool,
    viewer: &str,
    zone: &str,
    items: &mut [Value],
    updates: &mut [Value],
) -> Result<(), ApiError> {
    let instants: Vec<_> = items
        .iter()
        .filter(|i| i["userId"] == viewer)
        .filter_map(|r| r["startTime"].as_str())
        .collect();
    if !instants.is_empty() {
        let signals:Value=sqlx::query_scalar(r#"WITH wanted AS (
            SELECT DISTINCT (instant::timestamptz AT TIME ZONE $3)::date AS day FROM unnest($2::text[]) AS t(instant)
        ), cycles AS (
            SELECT DISTINCT ON (c.local_date) c.local_date,c.recovery_score,c.strain
            FROM public.whoop_cycles c JOIN wanted w ON c.local_date=w.day
            WHERE c.user_id=$1 AND (c.recovery_score IS NOT NULL OR c.strain IS NOT NULL)
            ORDER BY c.local_date,c.start_time DESC
        ) SELECT coalesce(jsonb_object_agg(instant,jsonb_build_object('recoveryScore',c.recovery_score,'strain',c.strain::float8)),'{}'::jsonb)
            FROM unnest($2::text[]) AS t(instant) JOIN cycles c ON c.local_date=(instant::timestamptz AT TIME ZONE $3)::date"#)
            .bind(viewer).bind(instants).bind(zone).persistent(*PREPARE).fetch_one(reader).await.map_err(failed)?;
        for item in items.iter_mut() {
            if item["userId"] == viewer
                && let Some(v) = item["startTime"].as_str().and_then(|s| signals.get(s))
            {
                item["whoop"] = v.clone();
            }
        }
    }
    let stamps: Vec<_> = updates
        .iter()
        .filter(|u| u["type"] == "playlist")
        .filter_map(|r| r["sortAt"].as_str())
        .collect();
    if !stamps.is_empty() {
        let local:Value=sqlx::query_scalar("SELECT jsonb_object_agg(t,(t::timestamptz AT TIME ZONE $2)::date) FROM unnest($1::text[]) stamp(t)")
            .bind(stamps).bind(zone).persistent(*PREPARE).fetch_one(reader).await.map_err(failed)?;
        for item in updates {
            if item["type"] == "playlist"
                && let Some(v) = item["sortAt"].as_str().and_then(|s| local.get(s))
            {
                item["day"] = v.clone();
            }
        }
    }
    Ok(())
}

pub(super) async fn page(
    State(reader): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let writer = writer.0.as_ref().ok_or_else(unavailable)?;
    let (cursor, after) = Cursor::decode(param(&params, "cursor"))?;
    let limit = social_reads::web_limit(&params);
    let zone = zone(&reader, &user.id, param(&params, "tz")).await?;
    let (mut items, mut media, next) =
        select(&reader, writer, &user.id, limit, cursor, after).await?;
    enrich(&reader, &user.id, &zone, &mut items, &mut media).await?;
    let authors: Vec<_> = items
        .iter()
        .chain(&media)
        .filter_map(|item| item["userId"].as_str())
        .map(str::to_owned)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let map = avatars(writer, &user.id, &authors, false).await?;
    for row in items.iter_mut().chain(&mut media) {
        let link = row["userId"].as_str().and_then(|id| map.get(id));
        row["authorAvatarUrl"] = json!(link);
        if row.get("providerSlug").is_some() {
            row["authorImage"] = json!(link)
        }
    }
    Ok(
        Json(json!({"items":items,"updates":media,"hasMore":next.is_some(),"nextCursor":next}))
            .into_response(),
    )
}

pub(in crate::public) async fn select(
    reader: &PgPool,
    writer: &PgPool,
    viewer: &str,
    limit: usize,
    mut cursor: Cursor,
    after: Option<Position>,
) -> Result<(Vec<Value>, Vec<Value>, Option<String>), ApiError> {
    let mut rows = if cursor.w {
        vec![]
    } else {
        activities(writer, Some(viewer), None, after.as_ref(), limit).await?
    };
    let more = rows.len() > limit;
    rows.truncate(limit);
    if let Some(last) = rows.last() {
        cursor.s = last["start"].as_str().map(str::to_owned);
        cursor.c = last["created"].as_str().map(str::to_owned);
        cursor.i = last["item"]["id"].as_str().map(str::to_owned);
    }
    let items: Vec<_> = rows.iter_mut().map(|row| row["item"].take()).collect();
    let since = if more && !cursor.e {
        items
            .iter()
            .filter_map(|i| {
                i["startTime"]
                    .as_str()?
                    .get(..10)?
                    .parse::<NaiveDate>()
                    .ok()
            })
            .min()
            .and_then(|d| d.checked_sub_days(Days::new(1)))
    } else {
        None
    };
    let mut media = if cursor.e {
        vec![]
    } else {
        updates(reader, writer, viewer, since, cursor.b, None).await?
    };
    let (floor, continue_media) = window(&mut media, since);
    let has_more = more || continue_media;
    cursor.e = !continue_media && floor.is_none();
    cursor.w = !more;
    cursor.b = floor;
    Ok((items, media, has_more.then(|| cursor.encode())))
}

pub(super) fn provider(key: &str) -> bool {
    key.starts_with("spotify-playlist:") || key.starts_with("github-week:")
}

// Provider-backed comments require checking an unexpired song or a complete
// shared week before selecting a page. Other keys use the existing SQL read.
pub(super) async fn comments(
    State(reader): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    axum::extract::Path(key): axum::extract::Path<String>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    use crate::fitness::page_value;
    use axum::extract::Path;
    if !provider(&key) {
        return feed_comments::list(
            Some(Extension(social_reads::Direct)),
            State(reader),
            Extension(user),
            Path(key),
            Query(params),
        )
        .await;
    }
    let missing = || ApiError::not_found("Update not found");
    let key = crate::feed_reactions::update_key(&key)
        .filter(|x| *x == key)
        .ok_or_else(missing)?;
    let writer = writer.0.as_ref().ok_or_else(unavailable)?;
    let page = updates(&reader, writer, &user.id, None, None, Some(&key)).await?;
    let owner = page
        .first()
        .and_then(|i| i["userId"].as_str())
        .ok_or_else(missing)?;
    let limit = page_value(&params, "limit", 20, 100);
    let offset = (page_value(&params, "page", 1, 1_000_000) - 1) * limit;
    let items=sqlx::query_scalar::<_,Value>(r#"WITH blocked AS (
        SELECT blocked_id AS id FROM public.user_blocks WHERE blocker_id=$1
        UNION SELECT blocker_id FROM public.user_blocks WHERE blocked_id=$1
    )
    SELECT jsonb_build_object('id',c.id,'updateKey',c.update_key,'userId',c.user_id,'body',c.body,
      'createdAt',to_char(c.created_at,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
      'updatedAt',to_char(c.updated_at,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
      'authorName',c.author_name,'authorImage',NULL,
      'likesCount',(SELECT count(*) FROM public.feed_update_comment_likes l WHERE l.comment_id=c.id AND l.user_id NOT IN (SELECT id FROM blocked)),
      'didUserLike',EXISTS(SELECT FROM public.feed_update_comment_likes l WHERE l.comment_id=c.id AND l.user_id=$1))
    FROM public.kamille_api_feed_comments c
    WHERE c.owner_id=$2 AND c.update_key=$3 AND c.user_id NOT IN (SELECT id FROM blocked)
      AND c.owner_id NOT IN (SELECT id FROM blocked)
      AND (c.owner_id=$1 OR EXISTS(SELECT FROM public.kamille_api_friends f WHERE f.owner_id=$1 AND f.user_id=c.owner_id))
    ORDER BY c.created_at DESC,c.id DESC LIMIT $4 OFFSET $5"#)
    .bind(&user.id).bind(owner).bind(&key).bind(limit).bind(offset).persistent(*PREPARE)
    .fetch_all(&reader).await.map_err(failed)?;
    Ok(Json(json!({"comments":items})).into_response())
}

pub(in crate::public) async fn resolve_provider(
    reader: &PgPool,
    writer: &PgPool,
    viewer: &str,
    d: &mut Value,
) -> Result<bool, ApiError> {
    let missing = || ApiError::not_found("Comment not found");
    let implicit = d["updateKey"].is_null();
    let key = if let Some(k) = d["updateKey"].as_str() {
        k.to_owned()
    } else {
        let id = d["commentId"]
            .as_str()
            .and_then(crate::parse_uuid)
            .ok_or_else(missing)?;
        sqlx::query_scalar::<_,String>(r#"SELECT c.update_key FROM public.kamille_api_feed_comments c
            WHERE c.id=$1 AND NOT EXISTS(SELECT FROM public.user_blocks b WHERE
              (b.blocker_id=$2 AND b.blocked_id=c.user_id) OR (b.blocker_id=c.user_id AND b.blocked_id=$2))"#)
        .bind(id).bind(viewer).persistent(*PREPARE).fetch_optional(reader).await.map_err(failed)?.ok_or_else(missing)?
    };
    if !provider(&key) {
        return Ok(false);
    }
    let rows = updates(reader, writer, viewer, None, None, Some(&key)).await?;
    let owner = rows
        .first()
        .and_then(|item| item["userId"].as_str())
        .ok_or_else(|| {
            if implicit {
                missing()
            } else {
                ApiError::not_found("Update not found")
            }
        })?;
    d["checkedKey"] = json!(key);
    d["checkedOwner"] = json!(owner);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_whole_days_and_disjoint_ranges() {
        let mut dense = vec![json!({"day":"2025-05-12"}); 41];
        dense.push(json!({"day":"2025-05-11"}));
        assert_eq!(
            window(&mut dense, None),
            (Some("2025-05-12".parse().unwrap()), true)
        );
        assert_eq!(dense.len(), 41);
        let mut sparse = vec![json!({"day":"2025-05-12"}); 39];
        sparse.extend(vec![json!({"day":"2025-05-08"}); 4]);
        assert_eq!(
            window(&mut sparse, None),
            (Some("2025-05-09".parse().unwrap()), true)
        );
        assert_eq!(sparse.len(), 39);
        assert_eq!(episode_label(&json!([[2, 1], [2, 2]])).unwrap(), "S2 E1–E2");
        assert_eq!(episode_label(&json!([[2, 1], [2, 3]])).unwrap(), "Season 2");
        assert_eq!(
            episode_label(&json!([[2, 1], [3, 1]])).unwrap(),
            "S2 E1 – S3 E1"
        );
    }
}
