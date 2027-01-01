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
pub(super) use profiles::{address, profile};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::{HashMap, HashSet},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use url::Url;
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
        .layer(Extension(social_reads::Direct))
        .route("/api/feed", get(feed::page))
        .route("/api/social/reports", post(reports::report))
        .merge(writes::routes())
}

fn safe_image(s: &str, bell: bool) -> bool {
    if let Some(path) = s.strip_prefix("/api/files/") {
        return path
            .strip_suffix("/view")
            .or_else(|| {
                (!bell)
                    .then(|| path.strip_suffix("/view?variant=small"))
                    .flatten()
            })
            .and_then(crate::parse_uuid)
            .is_some();
    }
    if bell
        || s.contains("/users/")
        || std::env::var("S3_PUBLIC_BASE_URL")
            .is_ok_and(|base| !base.is_empty() && s.starts_with(&base))
    {
        return false;
    }
    let Ok(url) = Url::parse(s) else {
        return false;
    };
    let endpoint = std::env::var("S3_ENDPOINT").ok().and_then(|e| {
        if e.contains("://") {
            Url::parse(&e).ok()
        } else {
            Url::parse(&format!("https://{e}")).ok()
        }
    });
    matches!(url.scheme(), "https" | "http")
        && url.host_str().is_some()
        && url.host_str() != endpoint.as_ref().and_then(Url::host_str)
        && url.username().is_empty()
        && url.password().is_none()
}

pub(crate) async fn avatars(
    writer: &PgPool,
    viewer: &str,
    ids: &[String],
    notices: bool,
) -> Result<HashMap<String, String>, ApiError> {
    let mut result = HashMap::new();
    for batch in ids.chunks(500) {
        let map = sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_avatars($1,$2,$3)")
            .bind(viewer)
            .bind(batch)
            .bind(notices)
            .persistent(*PREPARE)
            .fetch_one(writer)
            .await
            .map_err(|e| ApiError::database(e, "Failed to load avatars"))?;
        for (id, url) in map.as_object().into_iter().flatten() {
            if let Some(s) = url.as_str().filter(|s| safe_image(s, notices)) {
                result.insert(id.to_owned(), s.to_owned());
            }
        }
    }
    Ok(result)
}

fn subject(item: &Value) -> Option<&str> {
    item["userId"]
        .as_str()
        .or_else(|| item["id"].as_str())
        .or_else(|| item["user"]["id"].as_str())
}

// Resolve the pictures of the selected page after authorization. The reads
// below return them only because this router mounts the Direct marker.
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
        return Ok(Contract::Web.repeat(response, Repeat::Safe));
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
        let map = avatars(
            writer.0.as_ref().ok_or_else(unavailable)?,
            &user.id,
            &ids,
            false,
        )
        .await
        .map_err(|e| e.repeat(Repeat::Safe))?;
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
