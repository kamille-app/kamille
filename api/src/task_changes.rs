//! Poll only local counters. Bun owns page-open Todoist sync scheduling.
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;

use crate::{ApiError, User, pagination::param};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/tasks/changes", get(changes))
        .route("/api/v1/tasks/changes", get(changes))
}

pub(crate) fn mobile_changes(user_id: &str, revision: i32, previous: Option<&str>) -> Value {
    let account = URL_SAFE_NO_PAD.encode(Sha256::digest(user_id.as_bytes()));
    let cursor =
        URL_SAFE_NO_PAD.encode(json!(["task-changes", &account[..12], revision]).to_string());
    json!({"cursor": cursor, "changed": previous != Some(cursor.as_str())})
}

async fn changes(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
    uri: Uri,
) -> Result<Response, ApiError> {
    let mobile = uri.path().starts_with("/api/v1/");
    // One snapshot. A missing counter means zero, while a Todoist account
    // (including an errored connection) suppresses the entire result row.
    let revision = sqlx::query_scalar::<_, i32>(
        "SELECT COALESCE((SELECT revision FROM public.task_changes WHERE user_id = $1), 0)
          WHERE NOT EXISTS (SELECT 1 FROM public.kamille_api_todoist WHERE user_id = $1)",
    )
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(|e| {
        if mobile {
            ApiError::mobile(e)
        } else {
            ApiError::database(e, "Failed to read task changes")
        }
    })?;
    let Some(revision) = revision else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    Ok(Json(if mobile {
        mobile_changes(&user.id, revision, param(&params, "cursor"))
    } else {
        json!({"revision": revision})
    })
    .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_exact_current_bun_cursor_matches() {
        let cursor = "WyJ0YXNrLWNoYW5nZXMiLCJSRzk3LVBRZ01Fb1giLDdd";
        assert_eq!(
            mobile_changes("poll-user", 7, Some(cursor)),
            json!({"cursor": cursor, "changed": false})
        );
        for previous in [
            None,
            Some(""),
            Some("bad"),
            Some(format!("{cursor}=").as_str()),
        ] {
            assert_eq!(
                mobile_changes("poll-user", 7, previous),
                json!({"cursor": cursor, "changed": true})
            );
        }
        assert_eq!(
            mobile_changes("poll-user", 8, Some(cursor))["changed"],
            true
        );
        assert_eq!(mobile_changes("other", 7, Some(cursor))["changed"], true);
    }
}
