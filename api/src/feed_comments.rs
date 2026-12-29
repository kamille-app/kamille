//! Resolve the update, viewer access and paged reactions in one snapshot.
use crate::{ApiError, User, database::PREPARE, feed_reactions::update_key, fitness::page_value};
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// The book or Movies & TV update that $2 (kind), $3 (id) and $4 (event or
/// day) name, as `visible_subject`, when viewer $1 may see it. The rules are
/// those of `getVisibleUpdate`.
macro_rules! visible_update {
    ($select:literal) => {
        concat!(
            r#" WITH blocked AS (
    SELECT blocker_id AS id FROM public.user_blocks WHERE blocked_id=$1
    UNION ALL SELECT blocked_id FROM public.user_blocks WHERE blocker_id=$1
 ), subject AS (
    SELECT e.user_id, e.visibility::text FROM public.reading_sessions s
      JOIN public.reading_entries e ON e.id=s.entry_id AND e.user_id=s.user_id
      JOIN public.books b ON b.id=e.book_id
    WHERE $2='book' AND s.id=$3 AND s.deleted_at IS NULL AND e.deleted_at IS NULL
      AND e.import_source IS NULL AND e.status NOT IN ('ignored','want_to_read')
      AND (($4='started' AND s.started_on BETWEEN date '0001-01-01' AND date '9999-12-31')
        OR ($4='finished' AND s.finished_on BETWEEN date '0001-01-01' AND date '9999-12-31'
          AND (s.finish_precision IS NULL OR s.finish_precision<2) AND e.status<>'did_not_finish'))
    UNION ALL
    SELECT e.user_id, e.visibility::text FROM public.watch_entries e
      JOIN public.screen_titles t ON t.id=e.title_id
    WHERE e.deleted_at IS NULL AND (
       ($2='watch-log' AND EXISTS (SELECT FROM public.watch_logs l WHERE l.id=$3 AND l.entry_id=e.id
        AND l.user_id=e.user_id AND l.deleted_at IS NULL AND l.import_source IS NULL))
       OR ($2='watch-episodes' AND e.id=$3 AND EXISTS (SELECT FROM public.watch_episode_plays p
        WHERE p.entry_id=e.id AND p.user_id=e.user_id AND p.deleted_at IS NULL AND p.watched_on::text=$4)))
 ), visible_subject AS (
    SELECT s.user_id FROM subject s WHERE s.user_id=$1 OR (s.visibility IN ('public','followers')
      AND s.user_id NOT IN (SELECT id FROM blocked)
      AND EXISTS(SELECT FROM public.kamille_api_friends f WHERE f.owner_id=$1 AND f.user_id=s.user_id))
 )
"#,
            $select
        )
    };
}
pub(crate) use visible_update;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new().route("/api/feed/updates/{key}/comments", get(list))
}

pub(crate) async fn list(
    direct: Option<Extension<crate::social_reads::Direct>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let missing = || ApiError::not_found("Update not found");
    // Axum has already decoded the path parameter.
    if raw.contains('%') {
        return Err(missing());
    }
    let key = update_key(&raw).ok_or_else(missing)?;
    let mut parts = key.split(':');
    let kind = parts.next().ok_or_else(missing)?;
    if matches!(kind, "spotify-playlist" | "github-week") {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let id = Uuid::parse_str(parts.next().ok_or_else(missing)?).map_err(|_| missing())?;
    let event = parts.next();
    let limit = page_value(&params, "limit", 20, 100);
    let offset = (page_value(&params, "page", 1, 1_000_000) - 1) * limit;
    let result=sqlx::query_scalar::<_,Value>(visible_update!(r#"
 SELECT (SELECT CASE WHEN bool_or(needs_bun) THEN 'null'::jsonb ELSE coalesce(jsonb_agg(item ORDER BY created_at DESC,id DESC),'[]'::jsonb) END
    FROM (SELECT c.id,c.created_at,(c.has_picture AND NOT $8) OR
      c.created_at NOT BETWEEN timestamp '0001-01-01' AND timestamp '9999-12-31 23:59:59.999999' OR
      c.updated_at NOT BETWEEN timestamp '0001-01-01' AND timestamp '9999-12-31 23:59:59.999999' AS needs_bun,
      jsonb_build_object('id',c.id,'updateKey',c.update_key,'userId',c.user_id,'body',c.body,
        'createdAt',to_char(c.created_at,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
        'updatedAt',to_char(c.updated_at,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
        'authorName',c.author_name,'authorImage',NULL,
        'likesCount',(SELECT count(*) FROM public.feed_update_comment_likes l WHERE l.comment_id=c.id
                      AND l.user_id NOT IN (SELECT id FROM blocked)),
        'didUserLike',EXISTS(SELECT FROM public.feed_update_comment_likes l WHERE l.comment_id=c.id AND l.user_id=$1)
      ) AS item FROM public.kamille_api_feed_comments c
     WHERE c.owner_id=s.user_id AND c.update_key=$5 AND c.user_id NOT IN (SELECT id FROM blocked)
     ORDER BY c.created_at DESC,c.id DESC LIMIT $6 OFFSET $7) visible)
 FROM visible_subject s
 "#)).bind(&user.id).bind(kind).bind(id).bind(event).bind(&key).bind(limit).bind(offset).bind(direct.is_some()).persistent(*PREPARE)
 .fetch_optional(&pool).await.map_err(|e|ApiError::database(e,"Failed to get comments"))?.ok_or_else(missing)?;
    if result.is_null() {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    Ok(Json(json!({"comments":result})).into_response())
}
