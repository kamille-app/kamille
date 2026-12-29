//! Web import and access removal. Targets are bound to signed paths or bodies.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{delete, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{database::PREPARE, parse_uuid, write_auth::VerifiedWrite};

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/reading/imports/{id}", delete(write))
        .route("/api/watching/imports/{id}", delete(write))
        .route("/api/integrations/whoop/disconnect", post(whoop))
        .route("/api/integrations/apple-health", delete(disconnect))
        .route("/api/integrations/spotify/disconnect", post(disconnect))
        .route("/api/integrations/disconnect/{provider}", post(disconnect))
        .route(
            "/api/v1/fitness/connections/{service}",
            delete(app_disconnect),
        )
        .route("/api/muse/token", delete(write))
        .route("/api/oauth/grants", delete(write))
        .route("/api/v1/connector-tokens/{id}", delete(write))
        .route("/api/v1/ai-apps/{id}", delete(write))
        .route("/api/v1/connections/{service}", delete(disconnect))
        .route("/api/v1/apple-health", delete(disconnect))
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    id: String,
}

fn whoop_receipt(value: &Value) -> bool {
    value.as_object().is_some_and(|fields| {
        fields.len() == 1
            && fields.get("binding").is_some_and(|v| {
                v.is_null()
                    || v.as_str().is_some_and(|s| {
                        s.len() == 64
                            && s.bytes()
                                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                    })
            })
    })
}

async fn whoop(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    body: Bytes,
) -> Response {
    if body.as_ref() != b"{}" {
        return failure(Some("22023"));
    }
    let result =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_disconnect_whoop($1,$2)")
            .bind(verified.user_id)
            .bind(verified.operation_id)
            .persistent(*PREPARE)
            .fetch_one(&pool)
            .await;
    match result {
        Ok(value) if whoop_receipt(&value) => Json(value).into_response(),
        Ok(_) => failure(None),
        Err(e) => failure(e.as_database_error().and_then(|e| e.code()).as_deref()),
    }
}

async fn disconnect(
    State(pool): State<PgPool>,
    uri: Uri,
    Extension(verified): Extension<VerifiedWrite>,
    body: Bytes,
) -> Response {
    if !body.trim_ascii_start().starts_with(b"{") || serde_json::from_slice::<Empty>(&body).is_err()
    {
        return failure(Some("22023"));
    }
    // Use only the signed path. The request cannot supply an account
    // identifier or select a different provider via the body.
    let provider = match uri.path() {
        "/api/integrations/apple-health" | "/api/v1/apple-health" => None,
        "/api/integrations/spotify/disconnect"
        | "/api/integrations/disconnect/spotify"
        | "/api/v1/connections/spotify" => Some("spotify"),
        "/api/integrations/disconnect/hevy" | "/api/v1/fitness/connections/hevy" => Some("hevy"),
        _ => return failure(Some("22023")),
    };
    let stmt = if provider.is_some() {
        "SELECT public.kamille_api_disconnect_provider($1,$2,$3)"
    } else {
        "SELECT public.kamille_api_disconnect_health($1,$2)"
    };
    let query = sqlx::query_scalar::<_, Value>(stmt)
        .bind(verified.user_id)
        .bind(verified.operation_id);
    let query = if let Some(name) = provider {
        query.bind(name)
    } else {
        query
    };
    let result = query.persistent(*PREPARE).fetch_one(&pool).await;
    match result {
        Ok(value)
            if value == json!({"disconnected":true})
                || (provider == Some("hevy") && value == json!({"disconnected":false})) =>
        {
            Json(value).into_response()
        }
        Ok(_) => failure(None),
        Err(e) => failure(e.as_database_error().and_then(|e| e.code()).as_deref()),
    }
}

// The app has one address per service. Strava is asked to end the access
// first, so its disconnect never leaves Bun and is refused here.
async fn app_disconnect(
    pool: State<PgPool>,
    uri: Uri,
    verified: Extension<VerifiedWrite>,
    body: Bytes,
) -> Response {
    if uri.path() == "/api/v1/fitness/connections/whoop" {
        whoop(pool, verified, body).await
    } else {
        disconnect(pool, uri, verified, body).await
    }
}

fn command(uri: &Uri, body: &[u8]) -> Option<(&'static str, Uuid)> {
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    match uri.path() {
        path @ ("/api/muse/token" | "/api/oauth/grants") => {
            let target: Target = serde_json::from_slice(body).ok()?;
            Some((
                if path == "/api/muse/token" {
                    "muse"
                } else {
                    "oauth"
                },
                parse_uuid(&target.id)?,
            ))
        }
        path => {
            let (prefix, target) = path.rsplit_once('/')?;
            let kind = match prefix {
                "/api/reading/imports" => "reading",
                "/api/watching/imports" => "watching",
                "/api/v1/connector-tokens" => "muse",
                "/api/v1/ai-apps" => "oauth",
                _ => return None,
            };
            serde_json::from_slice::<Empty>(body).ok()?;
            Some((kind, parse_uuid(target)?))
        }
    }
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "private web removal failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

pub(crate) fn checked_reply(kind: &str, id: Uuid, value: Value) -> Option<Response> {
    if value == json!({"code":"not_found"}) {
        return Some((StatusCode::NOT_FOUND, Json(value)).into_response());
    }
    if matches!(kind, "reading" | "watching") && value == json!({"code":"import_running"}) {
        return Some((StatusCode::CONFLICT, Json(value)).into_response());
    }
    let expected = if kind == "muse" {
        let time = value["revokedAt"].as_str()?;
        if time.len() != 24
            || !time.ends_with('Z')
            || chrono::DateTime::parse_from_rfc3339(time).is_err()
        {
            return None;
        }
        json!({"id":id,"revokedAt":time})
    } else {
        json!({"id":id})
    };
    (value == expected).then(|| Json(value).into_response())
}

async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some((kind, id)) = command(&uri, &body) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_web_removal($1,$2,$3,$4)")
            .bind(verified.user_id)
            .bind(verified.operation_id)
            .bind(kind)
            .bind(id)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await;
    let reply = match result {
        Ok(value) => checked_reply(kind, id, value),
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
    if tx.commit().await.is_err() {
        return failure(None);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn whoop_exposes_only_an_opaque_erasure_binding() {
        assert!(whoop_receipt(&json!({"binding":null})));
        assert!(whoop_receipt(&json!({"binding":"ab".repeat(32)})));
        assert!(!whoop_receipt(&json!({"binding":"not-a-digest"})));
        assert!(!whoop_receipt(
            &json!({"binding":null,"credential":"private"})
        ));
        assert!(!whoop_receipt(&json!({"accountId":null})));
    }
    #[test]
    fn signed_target_cannot_be_replaced() {
        let id = Uuid::nil();
        let path = format!("/api/reading/imports/{id}").parse().unwrap();
        let grant = "/api/oauth/grants".parse().unwrap();
        let target = json!({"id":id}).to_string();
        assert_eq!(command(&path, b"{}"), Some(("reading", id)));
        assert_eq!(command(&grant, target.as_bytes()), Some(("oauth", id)));
        for (path, kind) in [("connector-tokens", "muse"), ("ai-apps", "oauth")] {
            let path = format!("/api/v1/{path}/{id}").parse().unwrap();
            assert_eq!(command(&path, b"{}"), Some((kind, id)));
            assert_eq!(command(&path, target.as_bytes()), None);
        }
        assert_eq!(command(&path, target.as_bytes()), None);
        assert_eq!(command(&path, b"[]"), None);
        assert_eq!(
            command(&grant, format!(r#"{{"id":"{id}","id":"{id}"}}"#).as_bytes()),
            None
        );
        assert_eq!(
            command(&grant, format!(r#"{{"id":"{id}","user":"x"}}"#).as_bytes()),
            None
        );
    }
    #[test]
    fn unexpected_results_never_authorize_fallback() {
        let id = Uuid::nil();
        assert!(checked_reply("oauth", id, json!({"code":"unexecuted"})).is_none());
        assert!(checked_reply("muse", id, json!({"id":id,"revokedAt":"bad"})).is_none());
    }
}
