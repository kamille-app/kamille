//! App-only dashboard, provider and listening endpoints. Configuration comes
//! from this service, never from a caller-supplied gateway header.
use super::{Contract, Writer, effects::AppInput, integrations, music};
use crate::{ApiError, User, github_reads, home_media, mobile_home, music_connection};
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::json;
use sqlx::PgPool;

pub(super) mod listening;
mod playlists;

type Params = Vec<(String, String)>;
type Read = AppInput<false, false>;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/about", get(crate::about::about))
        .route("/api/v1/home", get(home))
        .route("/api/v1/home/media", get(media))
        .route("/api/v1/github/activity", get(github))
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
            get(music_connection::feed_sharing).patch(sharing),
        )
        .route("/api/v1/music/sync", post(sync))
}

async fn home(
    state: State<PgPool>,
    user: Extension<User>,
    query: Query<Params>,
    _: Read,
) -> Result<Response, ApiError> {
    mobile_home::home::<true>(state, user, query).await
}

async fn media(
    state: State<PgPool>,
    user: Extension<User>,
    Extension(writer): Extension<Writer>,
    _input: Read,
) -> Response {
    home_media::home(Some(Extension(writer)), state, user)
        .await
        .into_response()
}

async fn github(state: State<PgPool>, user: Extension<User>, uri: Uri, _: Read) -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-kamille-github",
        integrations::github_slug()
            .as_deref()
            .unwrap_or("-")
            .parse()
            .unwrap(),
    );
    github_reads::read::<true>(state, user, uri, headers)
        .await
        .into_response()
}

async fn connection(
    Extension(user): Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
    _input: Read,
) -> Result<Response, ApiError> {
    music_status(&writer.ok_or(ApiError::Mobile)?, &user.id).await
}
pub(super) async fn music_status(pool: &PgPool, user: &str) -> Result<Response, ApiError> {
    let days = music::days().map_err(|_| ApiError::Mobile)?;
    let mut data = sqlx::query_scalar::<_, Option<serde_json::Value>>(
        "SELECT public.kamille_api_music_cache($1,NULL,'connection',NULL,NULL,0,0)",
    )
    .bind(user)
    .persistent(*crate::database::PREPARE)
    .fetch_one(pool)
    .await
    .map_err(ApiError::mobile)?
    .unwrap_or_else(|| {
        json!({"status":"not_connected","problem":null,"canReadLikedSongs":false,
            "lastSyncedAt":null,"isSyncing":false,"canSyncAt":null})
    });
    data["historyDays"] = json!(days);
    data["webUrl"] = json!(format!(
        "{}/dashboard/integrations#spotify",
        crate::health_reads::app_origin()
    ));
    Ok(Json(data).into_response())
}

async fn sharing(
    state: State<PgPool>,
    user: Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
    input: AppInput<true, true>,
) -> Response {
    let (Some(pool), Some(receipt)) = (writer, input.receipt) else {
        return Contract::App.error(StatusCode::SERVICE_UNAVAILABLE);
    };
    let mut values = [None, None];
    let mut issues = vec![];
    for (slot, key) in values
        .iter_mut()
        .zip(["sharesPlaylists", "sharesLikedSongs"])
    {
        if let Some(value) = input.fields.get(key) {
            *slot = value.as_bool();
            if slot.is_none() {
                issues.push(json!({"path":key,"message":"must be boolean"}));
            }
        }
    }
    if !issues.is_empty() {
        return crate::pagination::invalid(issues);
    }
    let [playlists, liked] = values;
    if playlists.is_none() && liked.is_none() {
        return super::input::invalid(true, "", "Send sharesPlaylists or sharesLikedSongs");
    }
    let replayed = match integrations::change_feed(&pool, &user.id, playlists, liked, Some(receipt))
        .await
    {
        Ok(Some(replayed)) => replayed,
        Ok(None) => {
            let current = music_connection::feed_sharing(state, user)
                .await
                .into_response();
            if current.status() == StatusCode::CONFLICT {
                return current;
            }
            return problem(
                StatusCode::CONFLICT,
                "spotify_not_connected",
                "Spotify is not connected.",
            );
        }
        Err(e) if e.as_database_error().and_then(|db| db.code()).as_deref() == Some("K0002") => {
            return (StatusCode::CONFLICT,Json(json!({"error":{"code":"idempotency_key_reused","message":"This Idempotency-Key belongs to another request."}}))).into_response();
        }
        Err(e) => return ApiError::mobile(e).into_response(),
    };
    let mut reply = music_connection::feed_sharing(state, user)
        .await
        .into_response();
    if replayed && reply.status().is_success() {
        reply.headers_mut().insert(
            "idempotency-replayed",
            axum::http::HeaderValue::from_static("true"),
        );
    }
    reply
}

async fn sync(
    State(reader): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(Writer(writer)): Extension<Writer>,
    _: AppInput<false, false>,
) -> Response {
    use super::app_connections::sync;
    let Some(writer) = writer else {
        return Contract::App.error(StatusCode::SERVICE_UNAVAILABLE);
    };
    sync::run(reader, writer, user, "spotify", sync::Surface::Music).await
}
fn problem(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({"error":{"code":code,"message":message}})),
    )
        .into_response()
}

async fn cache(
    pool: &PgPool,
    writer: Writer,
    user: &User,
) -> Result<music::cache::Cache, Response> {
    if writer.0.is_none() {
        return Err(Contract::App.error(StatusCode::SERVICE_UNAVAILABLE));
    }
    if let Some(cache) = music::cache::Cache::load(writer, &user.id)
        .await
        .map_err(|_| ApiError::Mobile.into_response())?
    {
        return Ok(cache);
    }
    let status = sqlx::query_scalar::<_, String>(
        "SELECT status FROM public.kamille_api_music_connection WHERE user_id=$1",
    )
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_optional(pool)
    .await
    .map_err(|e| ApiError::mobile(e).into_response())?;
    Err(match status.as_deref() {
        Some("error") => problem(
            StatusCode::CONFLICT,
            "spotify_reconnect",
            "Spotify has to be connected again on the website.",
        ),
        Some("connected") => Contract::App.error(StatusCode::SERVICE_UNAVAILABLE),
        _ => problem(
            StatusCode::CONFLICT,
            "spotify_not_connected",
            "Spotify is not connected.",
        ),
    })
}

// Discard the entire result if the connection changed during a multi-batch read.
async fn present(
    cache: &music::cache::Cache,
    body: serde_json::Value,
) -> Result<Response, ApiError> {
    if !cache.current().await.map_err(|_| ApiError::Mobile)? {
        return Ok(Contract::App.error(StatusCode::SERVICE_UNAVAILABLE));
    }
    Ok(Json(body).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::AppSession;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use tower::ServiceExt;

    #[tokio::test]
    async fn invalid_queries_and_missing_key_are_rejected_before_database_or_worker() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let router = routes()
            .with_state(pool)
            .layer(Extension(Writer(None)))
            .layer(Extension(User {
                id: "example".into(),
            }))
            .layer(Extension(AppSession {
                id: "example-session".into(),
                signed_in_at: 0,
            }));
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
            let data: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(data["error"]["code"], "invalid_request");
            assert_eq!(data["error"]["issues"][0]["path"], field);
        }
    }
}
