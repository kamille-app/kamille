//! Browser-only adapters for the shared, permission-checked social queries.
pub(super) mod feed;
pub(super) use feed::resolve_provider;
pub(super) mod profiles;
pub(crate) use profiles::github;
mod reports;
pub(super) use reports::app_report;
mod spotify;
mod writes;
use super::{Contract, Repeat, Writer, input::Input};
use crate::{
    ApiError, User, comment_reads, database::PREPARE, feed_comments, friends, people_search,
    social_reads,
};
use axum::{
    Extension, Json, Router,
    body::to_bytes,
    extract::{FromRequest, Request, State},
    http::{Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use kamille_platform::files;
pub(super) use profiles::{address, profile};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::{HashMap, HashSet},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/social/friends", get(friends::own))
        .route("/api/social/friends/{username}", get(friends::named))
        .route("/api/social/search", get(people_search::search))
        .route("/api/social/blocks", get(social_reads::blocks))
        .route(
            "/api/social/friend-requests",
            get(social_reads::web_requests),
        )
        .route("/api/activities/{id}/comments", get(comment_reads::list))
        .route("/api/feed/updates/{key}/comments", get(feed::comments))
        .route_layer(middleware::from_fn(pictures))
        .route("/api/feed", get(feed::page))
        .route("/api/social/reports", post(reports::report))
        .merge(writes::routes())
}

/// The profile pictures of these people, as far as the viewer may see them.
pub(super) async fn avatars(
    writer: &PgPool,
    viewer: &str,
    ids: &[String],
) -> Result<HashMap<String, String>, ApiError> {
    files::avatars(writer, viewer, ids, false)
        .await
        .map_err(|e| ApiError::database(e, "Failed to load avatars"))
}

fn subject(item: &Value) -> Option<&str> {
    item["userId"]
        .as_str()
        .or_else(|| item["id"].as_str())
        .or_else(|| item["user"]["id"].as_str())
}

// Resolve the pictures of the selected page after authorization.
async fn pictures(
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    req: Request,
    next: Next,
) -> Result<Response, ApiError> {
    if req.uri().path() == "/api/social/search"
        && let Some(response) = limit(&user.id, Kind::Search)
    {
        return Ok(response);
    }
    let response = next.run(req).await;
    if response.status() != StatusCode::OK {
        return Ok(response);
    }
    let bad = || {
        ApiError::Web(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not load social page",
        )
    };
    let bytes = to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .map_err(|_| bad())?;
    let mut value: Value = serde_json::from_slice(&bytes).map_err(|_| bad())?;
    let keys = ["incoming", "outgoing", "people", "friends", "comments"];
    let ids: Vec<_> = keys
        .iter()
        .flat_map(|k| value[*k].as_array().into_iter().flatten())
        .filter_map(subject)
        .map(str::to_owned)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    if !ids.is_empty() {
        let map = avatars(writer.0.as_ref().ok_or_else(unavailable)?, &user.id, &ids).await?;
        for key in keys {
            for item in value
                .get_mut(key)
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                if let Some(url) = subject(item).and_then(|id| map.get(id)) {
                    let row = if item["user"].is_object() {
                        &mut item["user"]
                    } else {
                        item
                    };
                    row[if key == "comments" {
                        "authorImage"
                    } else {
                        "avatarUrl"
                    }] = json!(url);
                }
            }
        }
    }
    Ok(Json(value).into_response())
}

fn unavailable() -> ApiError {
    ApiError::Web(
        StatusCode::SERVICE_UNAVAILABLE,
        "Could not load social data",
    )
}
fn invalid() -> ApiError {
    ApiError::Web(StatusCode::BAD_REQUEST, "Invalid request data")
}
#[derive(Clone, Copy, Hash, PartialEq, Eq)]
pub(super) enum Kind {
    Search,
    Like,
    Comment,
    Block,
    Report,
}
type Windows = HashMap<(String, Kind), (Instant, u32)>;
pub(super) static WINDOWS: LazyLock<Mutex<Windows>> = LazyLock::new(Mutex::default);
pub(super) fn limit(id: &str, kind: Kind) -> Option<Response> {
    let (max, seconds) = match kind {
        Kind::Search => (100, 600),
        Kind::Like => (300, 3600),
        Kind::Comment => (120, 3600),
        Kind::Block => (100, 3600),
        Kind::Report => (20, 3600),
    };
    let Ok(mut windows) = WINDOWS.lock() else {
        return Some(Contract::Web.limited(5));
    };
    let now = Instant::now();
    let key = (id.to_string(), kind);
    if windows.len() >= 16384 && !windows.contains_key(&key) {
        windows.retain(|_, (end, _)| *end > now);
        if windows.len() >= 16384 {
            return Some(Contract::Web.limited(5));
        }
    }
    let fresh = (now + Duration::from_secs(seconds), 0);
    let window = windows.entry(key).or_insert(fresh);
    if window.0 <= now {
        *window = fresh;
    }
    if window.1 >= max {
        return Some(Contract::Web.limited((window.0 - now).as_secs() + 1));
    }
    window.1 += 1;
    None
}
