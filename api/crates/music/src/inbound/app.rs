//! The app's listening endpoints. Configuration comes from this service, never
//! from a header that the client supplied.
use crate::{
    outbound::{cache::Cache, reads},
    service::music_status,
};
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use kamille_platform::{
    contract::{Contract, Repeat},
    database::Error,
    input::AppInput,
    reply::ApiError,
    request::Writer,
};
use kamille_shared::auth::User;
use serde_json::{Value, json};
use sqlx::PgPool;

mod listening;
mod playlists;
mod sharing;

type Params = Vec<(String, String)>;
type Read = AppInput<false, false>;

/// A repeat is always safe: most of these only read, and a change has a key.
fn failure(error: Error) -> ApiError {
    ApiError::mobile(error).repeat(Repeat::Safe)
}

pub fn app_routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/music/connection", get(connection))
        .route("/api/v1/music/plays", get(listening::plays))
        .route("/api/v1/music/summary", get(listening::summary))
        .route("/api/v1/music/top", get(listening::top))
        .route("/api/v1/music/playlists", get(playlists::list))
        .route(
            "/api/v1/music/playlists/{playlistId}",
            get(playlists::detail),
        )
        .route(
            "/api/v1/music/feed-sharing",
            get(sharing::read).patch(sharing::change),
        )
}

async fn connection(
    Extension(user): Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
    _input: Read,
) -> Result<Response, ApiError> {
    let writer = writer.ok_or(ApiError::Mobile)?;
    let status = music_status(&writer, &user.id).await;
    Ok(Json(status.map_err(failure)?).into_response())
}

fn problem(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({"error":{"code":code,"message":message}})),
    )
        .into_response()
}

/// The cache of a connected account, or the answer that says why there is none.
async fn open(pool: &PgPool, writer: Writer, user: &User) -> Result<Cache, Response> {
    let Some(writer) = writer.0 else {
        return Err(Contract::App.error(StatusCode::SERVICE_UNAVAILABLE));
    };
    let failed = |error| failure(error).into_response();
    if let Some(cache) = Cache::load(writer, &user.id).await.map_err(failed)? {
        return Ok(cache);
    }
    let sharing = reads::sharing(pool, &user.id).await.map_err(failed)?;
    Err(match sharing.as_ref().map(|sharing| &*sharing.status) {
        Some("error") => reconnect(),
        Some("connected") => Contract::App.error(StatusCode::SERVICE_UNAVAILABLE),
        _ => not_connected(),
    })
}
fn reconnect() -> Response {
    problem(
        StatusCode::CONFLICT,
        "spotify_reconnect",
        "Spotify has to be connected again on the website.",
    )
}
fn not_connected() -> Response {
    problem(
        StatusCode::CONFLICT,
        "spotify_not_connected",
        "Spotify is not connected.",
    )
}

// Discard the entire result if the connection changed during a multi-batch read.
async fn present(cache: &Cache, body: Value) -> Result<Response, ApiError> {
    if !cache.current().await.map_err(failure)? {
        return Ok(Contract::App.error(StatusCode::SERVICE_UNAVAILABLE));
    }
    Ok(Json(body).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use kamille_platform::request::AppSession;
    use tower::ServiceExt;

    #[tokio::test]
    async fn invalid_queries_and_missing_key_are_rejected_before_database_or_worker() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let router = app_routes()
            .with_state(pool)
            .layer(Extension(Writer(None)))
            .layer(Extension(User {
                id: "example".into(),
            }))
            .layer(Extension(AppSession::for_tests()));
        for (method, suffix, field) in [
            ("GET", "top?period=short_term", "period"),
            ("GET", "plays?limit=101", "limit"),
            ("GET", "plays?cursor=2026-02-29T00:00:00Z", "cursor"),
            ("GET", "playlists?q=%00", "q"),
            ("GET", "playlists/liked-songs?sort=name", "sort"),
            ("PATCH", "feed-sharing", "Idempotency-Key"),
        ] {
            let request = Request::builder()
                .method(method)
                .uri(format!("/api/v1/music/{suffix}"))
                .body(Body::empty())
                .unwrap();
            let response = router.clone().oneshot(request).await.unwrap();
            assert_eq!(
                response.status(),
                StatusCode::UNPROCESSABLE_ENTITY,
                "{suffix}"
            );
            let body = to_bytes(response.into_body(), 4096).await.unwrap();
            let data: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(data["error"]["code"], "invalid_request");
            assert_eq!(data["error"]["issues"][0]["path"], field);
        }
    }
}
