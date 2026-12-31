//! Token clients can inspect and revoke existing access. No route here issues
//! credentials. All writes are keyless in v1, including Apple Health batches.
use super::{
    Contract, Writer,
    effects::AppInput,
    integrations,
    lane::{self, Missed},
    media,
};
use crate::{
    ApiError, User, about, connection_reads::mobile_apple_health, database::PREPARE,
    mobile_settings, not_found, parse_uuid, removal_mutations, sync_history,
};
use axum::{
    Extension, Router,
    extract::{MatchedPath, Path, Query, State},
    http::{HeaderMap, Method, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

mod health;
pub(super) mod sync;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/ai-apps", get(list))
        .route("/api/v1/ai-apps/{id}", delete(revoke::<false>))
        .route("/api/v1/connector-tokens", get(list))
        .route("/api/v1/connector-tokens/{id}", delete(revoke::<true>))
        .route(
            "/api/v1/apple-health",
            get(mobile_apple_health).put(health).delete(health),
        )
        .route("/api/v1/apple-health/batches", post(health::batch))
        .route("/api/v1/connections", get(list))
        .route("/api/v1/connections/syncs", get(list))
        .route("/api/v1/connections/{service}/sync", post(provider))
        .route("/api/v1/connections/{service}", delete(provider))
}

fn unavailable() -> Response {
    Contract::App.error(StatusCode::SERVICE_UNAVAILABLE)
}

// The shared reader takes three setup flags in a header. Derive them here,
// ignoring client headers. Calendar is never visible in the app.
pub(super) fn provider_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    let bits = match (
        integrations::github_slug().is_some(),
        media::context().configured,
    ) {
        (false, false) => "000",
        (true, false) => "100",
        (false, true) => "010",
        (true, true) => "110",
    };
    headers.insert(
        "x-kamille-providers",
        axum::http::HeaderValue::from_static(bits),
    );
    headers
}

async fn list(
    state: State<PgPool>,
    user: Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
    path: MatchedPath,
    query: Query<Vec<(String, String)>>,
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
        "/api/v1/connections" => {
            let Some(writer) = writer else {
                return Ok(unavailable());
            };
            let items = mobile_settings::direct_connections(
                &state,
                &user.id,
                provider_headers(),
                Some(&writer),
                &[],
            )
            .await?;
            Ok(axum::Json(json!({"items":items,"nextCursor":null})).into_response())
        }
        "/api/v1/connections/syncs" => {
            if let Some(field) = sync_history::invalid_mobile_field(&query) {
                return Ok(super::input::invalid(
                    true,
                    field,
                    "Invalid sync history query",
                ));
            }
            let response = sync_history::history::<true>(state, user, query).await?;
            Ok(if response.status() == StatusCode::NO_CONTENT {
                unavailable()
            } else {
                response
            })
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

async fn health(
    state: State<PgPool>,
    user: Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
    input: AppInput<false, false>,
) -> Result<Response, ApiError> {
    let Some(writer) = writer else {
        return Ok(unavailable());
    };
    let connect = input.method == Method::PUT;
    let sql = if connect {
        "SELECT public.kamille_api_connect_health($1,$2)"
    } else {
        "SELECT public.kamille_api_disconnect_health($1,$2)"
    };
    let result: Value = sqlx::query_scalar(sql)
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .persistent(*PREPARE)
        .fetch_one(&writer)
        .await
        .map_err(ApiError::mobile)?;
    if connect && result == json!({"connected": true}) {
        return Ok(mobile_apple_health(state, user).await?.into_response());
    }
    if !connect && result == json!({"disconnected": true}) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    Err(ApiError::Mobile)
}

fn provider_action(service: &str, sync: bool) -> Result<&'static str, &'static str> {
    match service {
        "github" | "hardcover" | "spotify" | "todoist" => {}
        "hevy" if !sync => return Err("This address does not disconnect Hevy."),
        "strava" if !sync => return Err("This address does not disconnect Strava."),
        "whoop" if !sync => return Err("This address does not disconnect Whoop."),
        "hevy" | "strava" | "whoop" => {}
        _ => return Err("There is no such connection."),
    }
    Ok(if sync {
        "connections.sync"
    } else {
        "connections.disconnect"
    })
}

async fn provider(
    State(reader): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
    Path(service): Path<String>,
    input: AppInput<false, false>,
) -> Result<Response, ApiError> {
    match provider_action(&service, input.method == Method::POST) {
        Ok(_) => (),
        Err(message) => return Ok(not_found(message)),
    };
    let Some(writer) = writer else {
        return Ok(unavailable());
    };
    if input.method == Method::POST {
        return Ok(sync::run(reader, writer, user, &service, sync::Surface::General).await);
    }
    // Spotify has no remote disconnect. Its function also erases reactions
    // before cascading to the account's cached data.
    if input.method == Method::DELETE && service == "spotify" {
        let reply: Value =
            sqlx::query_scalar("SELECT public.kamille_api_disconnect_provider($1,$2,'spotify')")
                .bind(&user.id)
                .bind(Uuid::new_v4())
                .persistent(*PREPARE)
                .fetch_one(&writer)
                .await
                .map_err(ApiError::mobile)?;
        if reply != json!({"disconnected": true}) {
            return Err(ApiError::Mobile);
        }
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    // These three providers revoke remote access on the same ticket as the website.
    let result = integrations::provider_job(&writer, &user.id, &service, "unlink", None).await;
    Ok(match result {
        Ok(v) if matches!(v["result"].as_str(), Some("ok" | "missing")) => {
            StatusCode::NO_CONTENT.into_response()
        }
        _ => unavailable(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::AppSession;
    use axum::{
        body::{Body, to_bytes},
        extract::Request,
    };
    use tower::ServiceExt;

    // A closed pool catches accidental reads. Unavailable writes establish
    // that a request passed validation without providing a key.
    async fn offline() -> Router {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        routes()
            .layer(Extension(Writer(None)))
            .layer(Extension(User { id: "owner".into() }))
            .layer(Extension(AppSession {
                id: "session".into(),
                signed_in_at: 1,
            }))
            .with_state(pool)
    }

    async fn send(
        app: &Router,
        method: &str,
        path: &str,
        body: &'static str,
    ) -> (StatusCode, Value) {
        let mut request = Request::builder()
            .method(method)
            .uri(format!("/api/v1/{path}"));
        if !body.is_empty() {
            request = request.header("content-type", "application/json");
        }
        let response = app
            .clone()
            .oneshot(request.body(Body::from(body)).unwrap())
            .await
            .unwrap();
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
    async fn writes_need_no_key_and_only_batches_need_json() {
        let app = offline().await;
        for (method, path, data) in [
            ("DELETE", "ai-apps/F0671E9F-6817-4DAD-B55D-58E36D63F059", ""),
            (
                "DELETE",
                "connector-tokens/f0671e9f-6817-4dad-b55d-58e36d63f059",
                "",
            ),
            ("PUT", "apple-health", ""),
            ("DELETE", "apple-health", ""),
            (
                "POST",
                "apple-health/batches",
                r#"{"connectionId":"f0671e9f-6817-4dad-b55d-58e36d63f059","samples":[],"deleted":[],"sources":[]}"#,
            ),
            ("DELETE", "connections/spotify", ""),
            ("DELETE", "connections/github", ""),
            ("POST", "connections/strava/sync", ""),
        ] {
            let (status, body) = send(&app, method, path, data).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{method} {path}");
            assert_eq!(body["error"]["code"], "unavailable");
        }
        let (status, body) = send(&app, "POST", "apple-health/batches", "{").await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["error"]["code"], "invalid_request");
    }

    #[tokio::test]
    async fn malformed_ids_and_hidden_services_reveal_no_input_or_internal_status() {
        let app = offline().await;
        for (method, path, message) in [
            ("DELETE", "ai-apps/bad", "App not found."),
            ("DELETE", "connector-tokens/bad", "Token not found."),
            (
                "DELETE",
                "connections/google-calendar",
                "There is no such connection.",
            ),
            (
                "POST",
                "connections/google-calendar/sync",
                "There is no such connection.",
            ),
            (
                "DELETE",
                "connections/hevy",
                "This address does not disconnect Hevy.",
            ),
        ] {
            let (status, body) = send(&app, method, path, "").await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(
                body,
                json!({"error":{"code":"not_found","message":message}})
            );
        }
        // Reject malformed cursors even when no worker or writer is available.
        let (status, body) = send(&app, "GET", "connections/syncs?cursor=bad", "").await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["error"]["issues"][0]["path"], "cursor");
    }

    #[test]
    fn only_the_general_connections_screen_services_can_be_disconnected_here() {
        for service in ["github", "hardcover", "spotify", "todoist"] {
            assert_eq!(provider_action(service, true), Ok("connections.sync"));
            assert_eq!(
                provider_action(service, false),
                Ok("connections.disconnect")
            );
        }
        for service in ["hevy", "strava", "whoop"] {
            assert_eq!(provider_action(service, true), Ok("connections.sync"));
            assert!(
                provider_action(service, false)
                    .unwrap_err()
                    .starts_with("This address")
            );
        }
        for service in ["google-calendar", "Hevy", "apple-health", "syncs", ""] {
            for sync in [true, false] {
                assert_eq!(
                    provider_action(service, sync),
                    Err("There is no such connection.")
                );
            }
        }
    }
}
