//! Apple Health in the app. All writes are keyless in v1, including the batches.
use crate::{
    core::phone::{app_status, prepare},
    outbound::phone,
};
use axum::{
    Extension, Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use kamille_platform::{
    contract::{Contract, Repeat},
    database::Error,
    input::{AppInput, invalid},
    reply::ApiError,
    request::Writer,
};
use kamille_shared::auth::User;
use serde_json::{Value, json};
use sqlx::PgPool;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/apple-health",
            get(read).put(connect).delete(disconnect),
        )
        .route("/api/v1/apple-health/batches", post(batch))
}

/// A repeat is always safe: these routes read, or set the same again. A sample has the UUID
/// of the phone, so a batch that comes twice changes nothing more.
fn failure(error: Error) -> ApiError {
    ApiError::mobile(error).repeat(Repeat::Safe)
}
fn unavailable() -> Response {
    Contract::App.error(StatusCode::SERVICE_UNAVAILABLE)
}

async fn read(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Value>, ApiError> {
    let phone = phone::connection(&pool, &user.id).await;
    Ok(Json(app_status(phone.map_err(failure)?)))
}

async fn connect(
    state: State<PgPool>,
    user: Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
    _: AppInput<false, false>,
) -> Result<Response, ApiError> {
    let Some(writer) = writer else {
        return Ok(unavailable());
    };
    let connected = phone::connect(&writer, &user.id).await;
    connected.map_err(failure)?;
    Ok(read(state, user).await?.into_response())
}

async fn disconnect(
    Extension(user): Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
    _: AppInput<false, false>,
) -> Result<Response, ApiError> {
    let Some(writer) = writer else {
        return Ok(unavailable());
    };
    let disconnected = phone::disconnect(&writer, &user.id).await;
    disconnected.map_err(failure)?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn batch(
    Extension(user): Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
    input: AppInput<false, true>,
) -> Result<Response, ApiError> {
    let Some(writer) = writer else {
        return Ok(unavailable());
    };
    let batch = match prepare(&input.fields) {
        Ok(batch) => batch,
        Err((field, message)) => return Ok(invalid(true, field, message)),
    };
    let stored = phone::store(&writer, &user.id, batch.connection, batch.data).await;
    let mut counts = counted(stored)?;
    if counts.get("code").is_some() {
        return Ok((StatusCode::CONFLICT, Json(json!({"error":counts}))).into_response());
    }
    counts["rejected"] = batch.rejected.into();
    counts["trimmed"] = batch.trimmed.into();
    Ok(Json(counts).into_response())
}
/// A batch that took too long is a 500, and the only answer here that is not about a busy
/// database although it waited. After the third one the app sends the batch in halves. A 503
/// would make it send the same one again for ever.
fn counted(stored: Result<Option<Value>, Error>) -> Result<Value, ApiError> {
    stored.map_err(failure)?.ok_or(ApiError::Mobile)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        extract::Request,
    };
    use kamille_platform::request::AppSession;
    use tower::ServiceExt;

    #[tokio::test]
    async fn writes_need_no_key_and_only_batches_need_json() {
        // A closed pool catches accidental reads. Unavailable writes establish
        // that a request passed validation without providing a key.
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes()
            .layer(Extension(Writer(None)))
            .layer(Extension(User { id: "owner".into() }))
            .layer(Extension(AppSession::for_tests()))
            .with_state(pool);
        let empty = r#"{"connectionId":"f0671e9f-6817-4dad-b55d-58e36d63f059","samples":[],"deleted":[],"sources":[]}"#;
        for (method, path, body, status, code) in [
            ("PUT", "", "", 503, "unavailable"),
            ("DELETE", "", "", 503, "unavailable"),
            ("POST", "/batches", empty, 503, "unavailable"),
            ("POST", "/batches", "{", 422, "invalid_request"),
        ] {
            let mut request = Request::builder()
                .method(method)
                .uri(format!("/api/v1/apple-health{path}"));
            if !body.is_empty() {
                request = request.header("content-type", "application/json");
            }
            let request = request.body(Body::from(body)).unwrap();
            let reply = app.clone().oneshot(request).await.unwrap();
            assert_eq!(reply.status(), status, "{method} {path} {body}");
            let body = to_bytes(reply.into_body(), 4096).await.unwrap();
            let body: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(body["error"]["code"], code, "{method} {path}");
        }
    }

    #[test]
    fn a_batch_that_took_too_long_is_not_sent_again_as_it_is() {
        let reply = counted(Ok(None)).unwrap_err().into_response();
        assert_eq!(reply.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert!(!reply.headers().contains_key("retry-after"));
        let counts = counted(Ok(Some(json!({"added":1})))).ok();
        assert_eq!(counts, Some(json!({"added":1})));
    }
}
