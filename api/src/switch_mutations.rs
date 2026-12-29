//! Web-only owner switches. No provider tokens, cache rows or settings
//! documents pass through this service.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{patch, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{database::PREPARE, write_auth::VerifiedWrite};

const HEVY: &str = "/api/integrations/hevy/settings";
const GITHUB: &str = "/api/integrations/github/sharing";
const SPOTIFY: &str = "/api/integrations/spotify/feed";

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/integrations/hevy/settings", patch(write))
        .route("/api/integrations/github/sharing", post(write))
        .route("/api/integrations/spotify/feed", post(write))
        .layer(DefaultBodyLimit::max(256))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Switch {
    kind: String,
    enabled: bool,
}

fn command(path: &str, body: &[u8]) -> Option<Switch> {
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let input: Switch = serde_json::from_slice(body).ok()?;
    match (path, input.kind.as_str(), input.enabled) {
        (HEVY, "hevy", _) | (GITHUB, "github", _) | (SPOTIFY, "playlist" | "liked", true) => {
            Some(input)
        }
        _ => None,
    }
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "private integration switch failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

fn checked_reply(cmd: &Switch, value: Value) -> Option<Response> {
    if value == json!({"kind":cmd.kind,"enabled":cmd.enabled}) {
        return Some(Json(value).into_response());
    }
    if value == json!({"code":"not_connected"}) {
        return Some((StatusCode::NOT_FOUND, Json(value)).into_response());
    }
    if matches!(cmd.kind.as_str(), "hevy" | "github") && value == json!({"code":"unexecuted"}) {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    None
}

async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(uri.path(), &body) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_integration_switch($1,$2,$3,$4)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(&cmd.kind)
    .bind(cmd.enabled)
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;
    let reply = match result {
        Ok(value) => checked_reply(&cmd, value),
        Err(error) => {
            let code = error.as_database_error().and_then(|e| e.code());
            if tx.rollback().await.is_err() {
                return failure(None);
            }
            return failure(code.as_deref());
        }
    };
    let Some(reply) = reply else {
        let _ = tx.rollback().await;
        return failure(None);
    };
    // A disconnected result or handoff also retains the operation claim.
    if tx.commit().await.is_err() {
        return failure(None);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_path_limits_switch_kind_and_spotify_consent() {
        for (path, kind) in [
            (HEVY, "hevy"),
            (GITHUB, "github"),
            (SPOTIFY, "playlist"),
            (SPOTIFY, "liked"),
        ] {
            for enabled in [false, true] {
                let raw = json!({"kind":kind,"enabled":enabled}).to_string();
                for target in [HEVY, GITHUB, SPOTIFY, "/api/v1/settings/privacy"] {
                    assert_eq!(
                        command(target, raw.as_bytes()).is_some(),
                        path == target && (enabled || path != SPOTIFY)
                    );
                }
            }
        }
        for bad in [
            r#"["hevy",true]"#,
            r#"{"kind":"hevy","enabled":null}"#,
            r#"{"kind":"hevy","enabled":1}"#,
            r#"{"kind":"hevy","enabled":true,"userId":"other"}"#,
            r#"{"kind":"hevy","enabled":true,"enabled":false}"#,
            r#"{"kind":"hevy","kind":"hevy","enabled":true}"#,
        ] {
            assert!(command(HEVY, bad.as_bytes()).is_none());
        }
    }

    #[test]
    fn returns_only_exact_acknowledgements_and_marked_handoffs() {
        let cmd = Switch {
            kind: "hevy".into(),
            enabled: true,
        };
        for invalid in [
            json!({"kind":"hevy","enabled":false}),
            json!({"kind":"github","enabled":true}),
            json!({"kind":"hevy","enabled":true,"settings":{}}),
            json!({"code":"unexecuted","enabled":true}),
            json!({"code":"not_connected","id":1}),
        ] {
            assert!(checked_reply(&cmd, invalid).is_none());
        }
        let ok = checked_reply(&cmd, json!({"kind":"hevy","enabled":true})).unwrap();
        assert_eq!(ok.status(), 200);
        let missing = checked_reply(&cmd, json!({"code":"not_connected"})).unwrap();
        assert_eq!(missing.status(), 404);
        let local = checked_reply(&cmd, json!({"code":"unexecuted"})).unwrap();
        assert_eq!(local.status(), 204);
        assert_eq!(local.headers()["x-kamille-write"], "unexecuted");
        let playlist = Switch {
            kind: "playlist".into(),
            enabled: true,
        };
        assert!(checked_reply(&playlist, json!({"code":"unexecuted"})).is_none());
        assert_eq!(failure(Some("K0001")).status(), 409);
    }
}
