//! Token clients can inspect and revoke existing access. No route here issues
//! credentials. All writes are keyless in v1.
use super::{Contract, Writer, effects::AppInput};
use crate::{ApiError, User, about, database::PREPARE, not_found, parse_uuid, removal_mutations};
use axum::{
    Extension, Router,
    extract::{MatchedPath, Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{delete, get},
};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/ai-apps", get(list))
        .route("/api/v1/ai-apps/{id}", delete(revoke::<false>))
        .route("/api/v1/connector-tokens", get(list))
        .route("/api/v1/connector-tokens/{id}", delete(revoke::<true>))
}

fn unavailable() -> Response {
    Contract::App.error(StatusCode::SERVICE_UNAVAILABLE)
}

async fn list(
    state: State<PgPool>,
    user: Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
    path: MatchedPath,
    _: AppInput<false, false>,
) -> Result<Response, ApiError> {
    match path.as_str() {
        "/api/v1/ai-apps" => about::ai_apps(state, user).await,
        "/api/v1/connector-tokens" => {
            let Some(writer) = writer else {
                return Ok(unavailable());
            };
            // Revoke idle tokens in the same transaction used by the web list.
            sqlx::query_scalar::<_, i32>("SELECT public.kamille_api_muse_capacity($1,$2)")
                .bind(&user.id)
                .bind(Uuid::new_v4())
                .persistent(*PREPARE)
                .fetch_one(&writer)
                .await
                .map_err(ApiError::mobile)?;
            about::connector_tokens(state, user).await
        }
        _ => Ok(unavailable()),
    }
}

async fn revoke<const TOKEN: bool>(
    Extension(user): Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
    Path(raw): Path<String>,
    _: AppInput<false, false>,
) -> Result<Response, ApiError> {
    let (kind, missing) = if TOKEN {
        ("muse", "Token not found.")
    } else {
        ("oauth", "App not found.")
    };
    let Some(id) = parse_uuid(&raw) else {
        return Ok(not_found(missing));
    };
    let Some(writer) = writer else {
        return Ok(unavailable());
    };
    // The function checks ownership and kind, and a repeated revocation of
    // an old grant leaves the client's subsequent sign-ins intact.
    let mut tx = writer.begin().await.map_err(ApiError::mobile)?;
    let reply: Value = sqlx::query_scalar("SELECT public.kamille_api_web_removal($1,$2,$3,$4)")
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .bind(kind)
        .bind(id)
        .persistent(*PREPARE)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::mobile)?;
    let response = revocation_response(kind, id, reply, missing).ok_or(ApiError::Mobile)?;
    tx.commit().await.map_err(ApiError::mobile)?;
    Ok(response)
}

// Never include the private receipt, even on a repeat.
fn revocation_response(kind: &str, id: Uuid, reply: Value, missing: &str) -> Option<Response> {
    let checked = removal_mutations::checked_reply(kind, id, reply)?;
    match checked.status() {
        StatusCode::NOT_FOUND => Some(not_found(missing)),
        StatusCode::OK => Some(StatusCode::NO_CONTENT.into_response()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::AppSession;
    use axum::{
        body::{Body, to_bytes},
        extract::Request,
    };
    use serde_json::json;
    use tower::ServiceExt;

    // A closed pool catches accidental reads. Unavailable writes establish
    // that a request passed validation without providing a key.
    async fn offline() -> Router {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        routes()
            .layer(Extension(Writer(None)))
            .layer(Extension(User { id: "owner".into() }))
            .layer(Extension(AppSession::for_tests()))
            .with_state(pool)
    }

    async fn send(app: &Router, method: &str, path: &str) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(format!("/api/v1/{path}"))
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn revocation_receipts_are_checked_then_discarded_even_on_retry() {
        let id = Uuid::new_v4();
        for (kind, receipt, missing) in [
            ("oauth", json!({"id":id}), "App not found."),
            (
                "muse",
                json!({"id":id,"revokedAt":"2026-12-01T12:00:00.000Z"}),
                "Token not found.",
            ),
        ] {
            for _ in 0..2 {
                let reply = revocation_response(kind, id, receipt.clone(), missing).unwrap();
                assert_eq!(reply.status(), StatusCode::NO_CONTENT);
                assert!(to_bytes(reply.into_body(), 0).await.unwrap().is_empty());
            }
            let absent =
                revocation_response(kind, id, json!({"code":"not_found"}), missing).unwrap();
            assert_eq!(absent.status(), StatusCode::NOT_FOUND);
            assert!(revocation_response(kind, Uuid::new_v4(), receipt.clone(), missing).is_none());
            let mut unexpected = receipt;
            unexpected["extra"] = json!(1);
            assert!(revocation_response(kind, id, unexpected, missing).is_none());
        }
    }

    #[tokio::test]
    async fn writes_need_neither_a_key_nor_json() {
        let app = offline().await;
        for path in [
            "ai-apps/F0671E9F-6817-4DAD-B55D-58E36D63F059",
            "connector-tokens/f0671e9f-6817-4dad-b55d-58e36d63f059",
        ] {
            let (status, body) = send(&app, "DELETE", path).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{path}");
            assert_eq!(body["error"]["code"], "unavailable");
        }
    }

    #[tokio::test]
    async fn malformed_ids_reveal_no_input_or_internal_status() {
        let app = offline().await;
        for (path, message) in [
            ("ai-apps/bad", "App not found."),
            ("connector-tokens/bad", "Token not found."),
        ] {
            let (status, body) = send(&app, "DELETE", path).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(
                body,
                json!({"error":{"code":"not_found","message":message}})
            );
        }
    }
}
