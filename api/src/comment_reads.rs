//! Workout comments only. The authenticated viewer, parent access, visible
//! authors and displayed like counts all use one database snapshot.
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::NaiveDateTime;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    ApiError, User,
    activity_stats::iso,
    fitness::page_value,
    mobile::not_found,
    pagination::{decode_text_cursor, encode_cursor, invalid},
    parse_uuid,
    social_reads::mobile_page,
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/activities/{id}/comments", get(list))
        .route("/api/v1/posts/{postId}/comments", get(list))
}

// listCursor re-encodes a JavaScript Date before accepting a cursor. This
// requires exactly three fractional digits, even for a whole second.
pub(crate) fn position(raw: &str) -> Option<(String, Uuid)> {
    let (time, id) = decode_text_cursor("comments", raw)?;
    let at = NaiveDateTime::parse_from_str(&time, "%Y-%m-%dT%H:%M:%S%.3fZ").ok()?;
    (time.len() == 24 && iso(at) == time && !time.contains(":60.")).then_some((time, id))
}

// The first six bytes in network order, plus one, as in commentVersion.
fn version(body: &str) -> u64 {
    Sha256::digest(body.as_bytes())[..6]
        .iter()
        .fold(0u64, |n, &byte| (n << 8) | u64::from(byte))
        + 1
}

#[derive(Deserialize, sqlx::FromRow)]
pub(crate) struct Comment {
    pub(crate) id: Uuid,
    user_id: String,
    author_name: String,
    needs_bun: bool,
    body: String,
    likes_count: i32,
    liked: bool,
    pub(crate) created_at: String,
    updated_at: String,
}

impl Comment {
    pub(crate) fn mobile(&self, viewer: &str) -> Value {
        let name = if self.author_name.is_empty() {
            "Unknown User"
        } else {
            &self.author_name
        };
        json!({
            "id": self.id,
            "author": {"id": self.user_id, "displayName": name, "avatarUrl": null},
            "isOwn": self.user_id == viewer, "body": self.body, "version": version(&self.body),
            "createdAt": self.created_at, "likeCount": self.likes_count, "isLiked": self.liked,
        })
    }

    fn web(&self, activity: Uuid) -> Value {
        json!({
            "id": self.id, "activityId": activity, "userId": self.user_id, "body": self.body,
            "likesCount": self.likes_count, "createdAt": self.created_at, "updatedAt": self.updated_at,
            "authorName": self.author_name, "authorImage": null, "didUserLike": self.liked,
        })
    }
}

pub(crate) async fn list(
    direct: Option<Extension<crate::social_reads::Direct>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    uri: Uri,
    Path(raw): Path<String>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let mobile = uri.path().starts_with("/api/v1/");
    let (activity, limit, offset, after) = if mobile {
        let Some((kind, id)) = raw.split_once(':') else {
            return Ok(StatusCode::NO_CONTENT.into_response());
        };
        if !kind.eq_ignore_ascii_case("workout") || id.contains('%') {
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        // parsePostId checks the UUID shape only, unlike assertUuid on the web.
        let Some(activity) = Uuid::parse_str(id).ok().filter(|_| id.len() == 36) else {
            return Ok(not_found("Post not found."));
        };
        let (limit, after) = match mobile_page(&params, position, Vec::new()) {
            Ok(page) => page,
            Err(issues) => return Ok(invalid(issues)),
        };
        (activity, limit, 0, after)
    } else {
        let activity = parse_uuid(&raw).ok_or_else(|| ApiError::not_found("Activity not found"))?;
        let limit = page_value(&params, "limit", 20, 100);
        let page = page_value(&params, "page", 1, 1_000_000);
        (activity, limit as usize, (page - 1) * limit, None)
    };
    let (time, id) = after.unzip();
    if time.as_deref().is_some_and(|t| t.starts_with("0000-")) {
        // PostgreSQL timestamp input has no year zero.
        return Ok(StatusCode::NO_CONTENT.into_response());
    }

    // An inaccessible parent returns no row. An accessible parent with no
    // visible comments returns an empty array, including past the last page.
    let page = sqlx::query_scalar::<_, sqlx::types::Json<Vec<Comment>>>(
        r#"WITH blocked AS (
             SELECT blocked_id AS id FROM public.user_blocks WHERE blocker_id = $1
             UNION ALL
             SELECT blocker_id FROM public.user_blocks WHERE blocked_id = $1
           )
           SELECT (
             SELECT coalesce(json_agg(item), '[]'::json) FROM (
               SELECT c.id, c.user_id, c.author_name, c.body,
                      ((c.has_picture AND NOT $7) OR c.created_at < timestamp '0001-01-01'
                        OR c.created_at >= timestamp '10000-01-01'
                        OR c.updated_at < timestamp '0001-01-01'
                        OR c.updated_at >= timestamp '10000-01-01') AS needs_bun,
                      coalesce(to_char(c.created_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'), '') AS created_at,
                      coalesce(to_char(c.updated_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'), '') AS updated_at,
                      greatest(0, c.likes_count - (
                        SELECT count(*) FROM public.comment_likes l
                         WHERE l.comment_id = c.id AND l.user_id IN (SELECT id FROM blocked)
                      ))::int AS likes_count,
                      EXISTS (SELECT 1 FROM public.comment_likes l
                               WHERE l.comment_id = c.id AND l.user_id = $1) AS liked
                 FROM public.kamille_api_workout_comments c
                WHERE c.activity_id = a.id AND c.user_id NOT IN (SELECT id FROM blocked)
                  AND ($3::text IS NULL OR (c.created_at, c.id) < ($3::text::timestamp, $4::uuid))
                ORDER BY c.created_at DESC, c.id DESC LIMIT $5 OFFSET $6
             ) item
           )
           FROM public.activities a
           LEFT JOIN public.user_social_settings s ON s.user_id = a.user_id
           WHERE a.id = $2 AND a.status = 'active' AND a.deleted_at IS NULL
             AND (a.user_id = $1 OR (
               a.user_id NOT IN (SELECT id FROM blocked)
               AND (a.provider_slug IS NULL OR a.provider_slug NOT IN ('strava', 'whoop'))
               AND a.visibility IN ('public', 'followers')
               AND ((a.visibility = 'public' AND s.profile_visibility = 'public')
                    OR EXISTS (SELECT 1 FROM public.kamille_api_friends f
                                WHERE f.owner_id = $1 AND f.user_id = a.user_id))
             ))"#,
    )
    .bind(&user.id)
    .bind(activity)
    .bind(time)
    .bind(id)
    .bind(limit as i64 + i64::from(mobile))
    .bind(offset)
    .bind(direct.is_some())
    .persistent(*crate::database::PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(|e| {
        if mobile {
            ApiError::mobile(e)
        } else {
            ApiError::database(e, "Failed to get comments")
        }
    })?;
    let Some(sqlx::types::Json(mut rows)) = page else {
        return Ok(if mobile {
            not_found("Post not found.")
        } else {
            ApiError::not_found("Activity not found").into_response()
        });
    };
    let more = rows.len() > limit;
    rows.truncate(limit);
    // The extra row is never presented. Bun resolves pictures and handles
    // timestamps outside the four-digit years our ISO formatter supports.
    if rows.iter().any(|c| c.needs_bun) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    if mobile {
        let next = rows
            .last()
            .filter(|_| more)
            .map(|c| encode_cursor("comments", &c.created_at, &c.id.to_string()));
        let items: Vec<_> = rows.iter().map(|c| c.mobile(&user.id)).collect();
        Ok(Json(json!({"items": items, "nextCursor": next})).into_response())
    } else {
        let comments: Vec<_> = rows.iter().map(|c| c.web(activity)).collect();
        Ok(Json(json!({"comments": comments})).into_response())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comment_versions_use_utf8_bytes() {
        assert_eq!(version("é🏃"), 135_895_581_284_011);
    }

    #[test]
    fn comment_positions_require_a_canonical_date() {
        let id = "8BF45868-6452-463C-874D-BF79977F97E9";
        let cursor = |time| encode_cursor("comments", time, id);
        assert!(position(&cursor("2024-02-29T23:59:59.000Z")).is_some());
        for invalid in [
            "2026-02-29T23:59:59.000Z",
            "2024-02-29T23:59:60.000Z",
            "2024-02-29T23:59:59Z",
            "2024-02-29T23:59:59.000000Z",
        ] {
            assert!(position(&cursor(invalid)).is_none());
        }
    }
}
