//! Feed workout selection for the website and the app. Bun reads only these IDs (after another
//! access check), resolves avatars and merges provider-specific updates.
use crate::{
    ApiError, User,
    database::PREPARE,
    pagination::{is_timestamp, param},
    parse_uuid,
    social_reads::web_limit,
};
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/feed", get(page))
        .route("/api/v1/feed", get(page))
}

#[derive(Deserialize)]
struct Cursor {
    s: Option<String>,
    c: String,
    i: String,
    w: Option<bool>,
    // The rest of the cursor describes the media window, resolved in Bun.
    #[serde(rename = "e")]
    _updates_exhausted: bool,
}
pub(crate) struct Position {
    pub(crate) start: Option<String>,
    pub(crate) created: String,
    pub(crate) id: Uuid,
}
impl Position {
    // Accept the microsecond wall times emitted by the website. Bun retains
    // compatibility with alternate legacy encodings and media-only pages.
    pub(crate) fn canonical(start: Option<String>, created: String, id: &str) -> Option<Self> {
        let canonical = |s: &str| {
            s.len() == 26
                && s.as_bytes()[10] == b' '
                && s.as_bytes()[19] == b'.'
                && is_timestamp(s)
                && s.as_bytes()[20..].iter().all(u8::is_ascii_digit)
        };
        (canonical(&created) && start.as_deref().is_none_or(canonical)).then_some(())?;
        Some(Self {
            start,
            created,
            id: parse_uuid(id)?,
        })
    }
}
fn position(raw: &str) -> Option<Position> {
    let cursor: Cursor = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(raw).ok()?).ok()?;
    if cursor.w == Some(true) {
        return None;
    }
    Position::canonical(cursor.s, cursor.c, &cursor.i)
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Selection {
    id: Uuid,
    start_time_text: Option<String>,
    created_at_text: String,
}

/// `workouts` has one more than `limit` when there is another page.
pub(crate) fn selection(mut workouts: Vec<Selection>, limit: usize) -> Response {
    let has_more = workouts.len() > limit;
    workouts.truncate(limit);
    Json(json!({"workouts":workouts,"hasMore":has_more})).into_response()
}

async fn page(
    State(pool): State<PgPool>,
    Extension(viewer): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let limit = web_limit(&params);
    let after = match param(&params, "cursor") {
        None | Some("") => None,
        Some(raw) => match position(raw) {
            Some(after) => Some(after),
            None => return Ok(StatusCode::NO_CONTENT.into_response()),
        },
    };
    // DESC NULLS FIRST: after an undated workout, every dated one qualifies.
    // Preserve Postgres microseconds in both halves of the tie-breaker.
    let workouts=sqlx::query_as::<_,Selection>(
        "SELECT a.id,to_char(a.start_time,'YYYY-MM-DD HH24:MI:SS.US') AS start_time_text,
                to_char(a.created_at,'YYYY-MM-DD HH24:MI:SS.US') AS created_at_text
         FROM public.activities a
         WHERE a.status='active' AND a.deleted_at IS NULL
           AND (a.user_id=$1 OR (
             a.visibility IN ('public','followers')
             AND (a.provider_slug IS NULL OR a.provider_slug NOT IN ('strava','whoop'))
             AND EXISTS(SELECT FROM public.kamille_api_friends f WHERE f.owner_id=$1 AND f.user_id=a.user_id)
             AND NOT EXISTS(SELECT FROM public.user_blocks b
               WHERE (b.blocker_id=$1 AND b.blocked_id=a.user_id)
                  OR (b.blocked_id=$1 AND b.blocker_id=a.user_id))
           ))
           AND ($2::uuid IS NULL OR CASE WHEN $3::text IS NULL THEN
             a.start_time IS NOT NULL OR (a.created_at,a.id)<($4::text::timestamp,$2)
           ELSE (a.start_time,a.created_at,a.id)<($3::text::timestamp,$4::text::timestamp,$2) END)
         ORDER BY a.start_time DESC NULLS FIRST,a.created_at DESC,a.id DESC LIMIT $5"
    )
    .bind(viewer.id)
    .bind(after.as_ref().map(|p|p.id))
    .bind(after.as_ref().and_then(|p|p.start.as_deref()))
    .bind(after.as_ref().map(|p|p.created.as_str()))
    .bind((limit+1) as i64)
    .persistent(*PREPARE)
    .fetch_all(&pool).await
    .map_err(|err|ApiError::database(err,"Could not select feed workouts"))?;
    Ok(selection(workouts, limit))
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "ae2166cd-2ed3-44d7-bbe6-a5bf4f238bf7";
    #[test]
    fn preserves_null_start_times_and_microsecond_ties() {
        let stamp = "2026-12-27 13:14:15.123456";
        let encode = |s: Option<&str>, c: &str, w: bool| {
            URL_SAFE_NO_PAD.encode(json!({"s":s,"c":c,"i":ID,"w":w,"b":null,"e":false}).to_string())
        };
        let first = position(&encode(None, stamp, false)).unwrap();
        assert_eq!(first.start, None);
        assert_eq!(first.created, stamp);
        let second = position(&encode(Some(stamp), stamp, false)).unwrap();
        assert_eq!(second.start.as_deref(), Some(stamp));
        assert!(position(&encode(None, stamp, true)).is_none());
        assert!(position(&encode(None, "2026-02-29 12:10:00.123456", false)).is_none());
        assert!(position(&encode(None, "2026-12-27T13:14:15.123Z", false)).is_none());
        assert!(position("malformed").is_none());
    }
}
