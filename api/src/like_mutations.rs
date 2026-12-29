//! Keyless workout likes. The gateway has checked access and owns post-commit
//! effects. The database rechecks visibility and claims the signed operation
//! in the same transaction as the change, including on mobile.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::State,
    http::{Method, StatusCode, Uri},
    routing::{delete, post, put},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{database::PREPARE, parse_uuid, write_auth::VerifiedWrite};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/activities/{id}/likes", post(write))
        .route("/api/activities/{id}/likes", delete(write))
        .route("/api/comments/{id}/likes", post(write))
        .route("/api/comments/{id}/likes", delete(write))
        .route("/api/v1/posts/{postId}/like", put(write))
        .route("/api/v1/posts/{postId}/like", delete(write))
        .route(
            "/api/v1/posts/{postId}/comments/{commentId}/like",
            put(write),
        )
        .route(
            "/api/v1/posts/{postId}/comments/{commentId}/like",
            delete(write),
        )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Target {
    activity_id: String,
    // Omission means activity. An explicit null is not a comment UUID.
    #[serde(default, deserialize_with = "comment_id")]
    comment_id: Option<String>,
}

fn comment_id<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Outcome {
    liked: bool,
    likes_count: i32,
    changed: bool,
}

// Match only the workout key. Other feed items use different storage in Bun.
// Preserve the original URI for assertion verification and decode no slashes.
fn workout(post: &str) -> Option<Uuid> {
    let (prefix, id) = post.split_at_checked(post.len().checked_sub(36)?)?;
    if !prefix.eq_ignore_ascii_case("workout:") && !prefix.eq_ignore_ascii_case("workout%3a") {
        return None;
    }
    parse_uuid(id)
}

fn command(method: &Method, uri: &Uri, body: &[u8]) -> Option<(Uuid, Option<Uuid>, bool)> {
    let parts = uri.path().split('/').collect::<Vec<_>>();
    // A web comment URL lacks a parent id. SQL checks that the signed
    // activity and comment still belong together before either operation.
    let (add, activity, comment) = match parts.as_slice() {
        ["", "api", "activities", id, "likes"] => (Method::POST, Some(parse_uuid(id)?), None),
        ["", "api", "comments", id, "likes"] => (Method::POST, None, Some(parse_uuid(id)?)),
        ["", "api", "v1", "posts", post, "like"] => (Method::PUT, Some(workout(post)?), None),
        ["", "api", "v1", "posts", post, "comments", id, "like"] => {
            (Method::PUT, Some(workout(post)?), Some(parse_uuid(id)?))
        }
        _ => return None,
    };
    let liked = method == add;
    // Serde also allows positional arrays for structs. Require a JSON object.
    if (!liked && method != Method::DELETE)
        || body.iter().find(|c| !c.is_ascii_whitespace()) != Some(&b'{')
    {
        return None;
    }
    let target: Target = serde_json::from_slice(body).ok()?;
    let id = parse_uuid(&target.activity_id)?;
    if id.to_string() != target.activity_id
        || activity.is_some_and(|expected| expected != id)
        || comment.map(|c| c.to_string()) != target.comment_id
    {
        return None;
    }
    Some((id, comment, liked))
}

type Failure = (StatusCode, Json<Value>);

fn failure(code: Option<&str>) -> Failure {
    let (status, reason) = match code {
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "workout like write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code": reason})))
}

async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Result<Json<Outcome>, Failure> {
    let (activity, comment, liked) =
        command(&method, &uri, &body).ok_or_else(|| failure(Some("22023")))?;
    let sqlx::types::Json(result) = sqlx::query_scalar::<_, sqlx::types::Json<Outcome>>(
        "SELECT public.kamille_api_write_like($1, $2, $3, $4, $5)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(activity)
    .bind(comment)
    .bind(liked)
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(|e| failure(e.as_database_error().and_then(|db| db.code()).as_deref()))?;
    if result.liked != liked || result.likes_count < 0 {
        return Err(failure(None));
    }
    Ok(Json(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACTIVITY: &str = "fa36f8d6-ead8-47ad-a9be-1088ec738a10";
    const COMMENT: &str = "8cd0b0fc-28da-452a-8a47-91c863d10a12";

    fn read(method: Method, path: &str, body: Value) -> Option<(Uuid, Option<Uuid>, bool)> {
        command(&method, &path.parse().unwrap(), body.to_string().as_bytes())
    }

    #[test]
    fn binds_both_methods_to_the_checked_target_on_each_client() {
        let activity = ACTIVITY.to_ascii_uppercase();
        let comment = COMMENT.to_ascii_uppercase();
        for (add, path, is_comment) in [
            (
                Method::POST,
                format!("/api/activities/{activity}/likes"),
                false,
            ),
            (Method::POST, format!("/api/comments/{comment}/likes"), true),
            (
                Method::PUT,
                format!("/api/v1/posts/workout:{activity}/like"),
                false,
            ),
            (
                Method::PUT,
                format!("/api/v1/posts/WORKOUT%3A{activity}/comments/{comment}/like"),
                true,
            ),
            (
                Method::PUT,
                format!("/api/v1/posts/workout%3a{activity}/like?x=1&x=2"),
                false,
            ),
        ] {
            let mut body = json!({"activityId": ACTIVITY});
            if is_comment {
                body["commentId"] = json!(COMMENT);
            }
            for (method, liked) in [(add, true), (Method::DELETE, false)] {
                assert_eq!(
                    read(method, &path, body.clone()),
                    Some((
                        parse_uuid(ACTIVITY).unwrap(),
                        is_comment.then(|| parse_uuid(COMMENT).unwrap()),
                        liked
                    ))
                );
            }
        }
    }

    #[test]
    fn rejects_mismatches_and_ambiguous_bodies() {
        let activity = format!("/api/activities/{ACTIVITY}/likes");
        for bad in [
            json!({"activityId": COMMENT}),
            json!({"activityId": ACTIVITY.to_ascii_uppercase()}),
            json!({"activityId": ACTIVITY, "commentId": COMMENT}),
            json!({"activityId": ACTIVITY, "commentId": null}),
            json!({"activityId": ACTIVITY, "liked": true}),
            json!({"activityId": ACTIVITY, "key": COMMENT}),
            json!({"activityId": ACTIVITY, "userId": "other"}),
            json!([ACTIVITY]),
        ] {
            assert!(read(Method::POST, &activity, bad).is_none());
        }
        let duplicate = format!(r#"{{"activityId":"{COMMENT}","activityId":"{ACTIVITY}"}}"#);
        assert!(
            command(
                &Method::DELETE,
                &activity.parse().unwrap(),
                duplicate.as_bytes()
            )
            .is_none()
        );
        let comment = format!("/api/v1/posts/workout:{ACTIVITY}/comments/{COMMENT}/like");
        for bad in [
            json!({"activityId": ACTIVITY}),
            json!({"activityId": COMMENT, "commentId": COMMENT}),
            json!({"activityId": ACTIVITY, "commentId": ACTIVITY}),
            json!({"activityId": ACTIVITY, "commentId": COMMENT.to_ascii_uppercase()}),
        ] {
            assert!(read(Method::DELETE, &comment, bad).is_none());
        }
    }

    #[test]
    fn rejects_other_post_keys_encoded_slashes_and_other_methods() {
        let body = json!({"activityId": ACTIVITY});
        for prefix in ["book:", "workout%253A", "workout%2F", "workout::", ""] {
            let path = format!("/api/v1/posts/{prefix}{ACTIVITY}/like");
            assert!(read(Method::PUT, &path, body.clone()).is_none());
        }
        let web = format!("/api/activities/{ACTIVITY}/likes");
        let mobile = format!("/api/v1/posts/workout:{ACTIVITY}/like");
        assert!(read(Method::PUT, &web, body.clone()).is_none());
        assert!(read(Method::POST, &mobile, body.clone()).is_none());
        assert!(read(Method::PATCH, &mobile, body).is_none());
    }

    #[test]
    fn maps_known_sql_states_without_claiming_unexecuted_writes() {
        for (sql, status, code) in [
            ("K0004", StatusCode::NOT_FOUND, "not_found"),
            ("K0001", StatusCode::CONFLICT, "replay"),
            ("22023", StatusCode::BAD_REQUEST, "bad_request"),
            ("XX000", StatusCode::INTERNAL_SERVER_ERROR, "internal_error"),
        ] {
            let (actual, Json(value)) = failure(Some(sql));
            assert_eq!(actual, status);
            assert_eq!(value, json!({"code":code}));
        }
    }
}
