mod oauth;

// health
mod calendar;

use super::{
    Writer,
    app_connections::sync::Wait,
    contract::Repeat,
    crypto::Key,
    input::Input,
    lane::{self, Missed},
};
use crate::{ApiError, User, database::PREPARE, github_reads, integration_directory, sync_history};
use axum::body::to_bytes;
use axum::extract::{Path, Request};
use axum::routing::{delete, patch};
use axum::{
    Extension, Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
pub(crate) use kamille_platform::connections::{configured, github_slug};
use kamille_platform::{
    connections::{self, ConnectedService, ConnectionSwitch},
    database::Error,
    settings,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

const PROVIDERS: [&str; 8] = [
    "github",
    "google-calendar",
    "hardcover",
    "hevy",
    "spotify",
    "strava",
    "todoist",
    "whoop",
];

pub(super) fn routes() -> Router<PgPool> {
    let mut router = Router::new()
        .route("/api/calendar/events", get(calendar::events))
        .route(
            "/api/integrations/google-calendar/calendars",
            get(calendar::list).put(calendar::select),
        )
        .route(
            "/api/integrations/accounts",
            get(integration_directory::accounts),
        )
        .route("/api/integrations/providers", get(providers))
        .route(
            "/api/integrations/sync-history",
            get(sync_history::history::<false>),
        )
        .route("/api/integrations/github/activity", get(github_activity))
        .route("/api/integrations/github/available", get(github_available))
        .route("/api/integrations/github/setup", get(setup))
        .route("/api/integrations/settings/{provider}", post(retired))
        .route("/api/integrations/connect/{provider}", post(retired))
        .route("/api/integrations/disconnect/{provider}", post(unlink))
        .route("/api/integrations/spotify/disconnect", post(unlink))
        .route("/api/integrations/whoop/disconnect", post(unlink))
        .route("/api/integrations/apple-health", delete(unlink))
        .route("/api/integrations/hevy/connect", post(hevy))
        .route("/api/integrations/hevy/settings", patch(switch))
        .route("/api/integrations/github/sharing", post(switch));
    for provider in PROVIDERS {
        if provider != "hevy" {
            router = router
                .route(
                    &format!("/api/integrations/{provider}/connect"),
                    get(oauth::start),
                )
                .route(
                    &format!("/api/integrations/{provider}/callback"),
                    get(oauth::finish),
                );
        }
        router = router.route(&format!("/api/integrations/{provider}/sync"), post(sync));
    }
    router
}

pub(super) async fn available(pool: &PgPool, user: &str) -> Vec<String> {
    if Key::load().is_none() {
        return Vec::new();
    }
    let rows = sqlx::query_scalar::<_, String>(
        "SELECT slug FROM public.integration_providers WHERE enabled AND deleted_at IS NULL
         AND (slug <> 'google-calendar' OR EXISTS (SELECT FROM public.kamille_api_calendar_enabled WHERE user_id=$1))
         ORDER BY slug",
    ).bind(user).persistent(*PREPARE).fetch_all(pool).await;
    match rows {
        Ok(rows) => rows.into_iter().filter(|slug| configured(slug)).collect(),
        Err(_) => {
            tracing::warn!("Failed to load available integrations");
            Vec::new()
        }
    }
}

async fn providers(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    integration_directory::directory(pool, user, |slug, enabled| {
        (enabled && configured(slug)).then_some(true)
    })
    .await
}

async fn github_available(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Json<Value> {
    let enabled = available(&pool, &user.id)
        .await
        .iter()
        .any(|s| s == "github");
    Json(json!({"available":enabled}))
}

async fn github_activity(
    state: State<PgPool>,
    user: Extension<User>,
    uri: Uri,
) -> Result<Response, ApiError> {
    let mut h = HeaderMap::new();
    h.insert(
        "x-kamille-github",
        github_slug().as_deref().unwrap_or("-").parse().unwrap(),
    );
    github_reads::read(state, user, uri, h).await
}

async fn queue(db: &PgPool, id: &str, provider: &str, setup: bool) -> Result<Value, Missed> {
    let request = async move |db: &PgPool, id: &str, provider: &str| {
        sqlx::query_scalar("SELECT public.kamille_api_queue_sync($1,$2,$3,$4)")
            .bind(id)
            .bind(Uuid::new_v4())
            .bind(provider)
            .bind(setup)
            .persistent(*PREPARE)
            .fetch_one(db)
            .await
    };
    // Task changes keep hold of the connection to Todoist, so this waits for
    // them with the others.
    let result = if provider == "todoist" {
        let (db, owner) = (db.clone(), id.to_owned());
        lane::run(id, async move { request(&db, &owner, "todoist").await }).await?
    } else {
        request(db, id, provider).await
    };
    result.map_err(Missed::from)
}
async fn setup(Extension(writer): Extension<Writer>, Extension(user): Extension<User>) -> Response {
    if github_slug().is_some()
        && let Some(db) = &writer.0
    {
        let _ = queue(db, &user.id, "github", true).await;
    }
    (
        StatusCode::FOUND,
        [(header::LOCATION, "/dashboard/productivity?tab=github")],
    )
        .into_response()
}
async fn sync(
    State(pool): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
) -> Result<Response, ApiError> {
    let provider = uri.path().split('/').nth(3).unwrap_or_default();
    visible(&pool, &user.id, provider).await?;
    const UNAVAILABLE: ApiError =
        ApiError::Web(StatusCode::SERVICE_UNAVAILABLE, "Sync unavailable");
    let db = writer.0.as_ref().ok_or(UNAVAILABLE)?;
    let wait = Wait::of(db, &user.id, provider).await;
    let wait = wait.map_err(|e| ApiError::database(e, "Could not request sync"));
    if let Some(wait) = wait.map_err(|e| e.repeat(Repeat::Safe))? {
        return Ok(wait.web());
    }
    let result = match queue(db, &user.id, provider, false).await {
        Ok(result) => result,
        Err(Missed::Busy) => {
            return Ok(([(header::RETRY_AFTER, lane::WAIT)], UNAVAILABLE).into_response());
        }
        Err(Missed::Failed) => {
            return Err(ApiError::Web(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Could not request sync",
            ));
        }
    };
    match result["status"].as_str() {
        Some("hidden") => Err(ApiError::Web(StatusCode::NOT_FOUND, "Not found")),
        Some("missing") => Err(ApiError::Web(
            StatusCode::BAD_REQUEST,
            "Service not connected",
        )),
        Some("cooldown") => {
            let wait = result["delay"].as_u64().unwrap_or(60);
            Ok((StatusCode::TOO_MANY_REQUESTS,[(header::RETRY_AFTER,wait.to_string())],Json(json!({"retryAfter":wait,"error":format!("Synced moments ago. Try again in {wait} seconds.")}))).into_response())
        }
        Some("queued" | "running") => {
            Ok((StatusCode::ACCEPTED, Json(json!({"runId":result["runId"]}))).into_response())
        }
        _ => Err(UNAVAILABLE),
    }
}

fn unavailable() -> ApiError {
    ApiError::Web(
        StatusCode::SERVICE_UNAVAILABLE,
        "Service temporarily unavailable",
    )
}
fn invalid() -> ApiError {
    ApiError::Web(StatusCode::BAD_REQUEST, "Invalid request data")
}
fn missing() -> ApiError {
    ApiError::Web(StatusCode::NOT_FOUND, "Provider not found")
}
fn db(error: impl Into<Error>) -> ApiError {
    ApiError::database(error, "Could not update integration")
}
/// A change that the database took and answered in a way that nobody expects.
fn changed(error: Error) -> ApiError {
    match error {
        Error::Unusable => unavailable(),
        error => db(error),
    }
}
async fn visible(pool: &PgPool, user: &str, slug: &str) -> Result<(), ApiError> {
    provider_access(pool, user, slug, false).await
}

// Unlink remains possible after credentials are removed.
async fn provider_access(
    pool: &PgPool,
    user: &str,
    slug: &str,
    unlink: bool,
) -> Result<(), ApiError> {
    if !unlink && !configured(slug) {
        return Err(missing());
    }
    let ok=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM public.integration_providers WHERE slug=$1 AND (enabled OR $3) AND deleted_at IS NULL AND ($1<>'google-calendar' OR EXISTS(SELECT FROM public.kamille_api_calendar_enabled WHERE user_id=$2)))")
   .bind(slug).bind(user).bind(unlink).persistent(*PREPARE).fetch_one(pool).await.map_err(db)?;
    if ok { Ok(()) } else { Err(missing()) }
}

async fn retired(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(slug): Path<String>,
    req: Request,
) -> Result<Response, ApiError> {
    visible(&pool, &user.id, &slug).await?;
    let connect = req.uri().path().starts_with("/api/integrations/connect/");
    let bytes = to_bytes(req.into_body(), 1_048_576)
        .await
        .map_err(|_| invalid())?;
    if !connect || !bytes.trim_ascii().is_empty() {
        let payload: Value = serde_json::from_slice(&bytes)
            .map_err(|_| ApiError::Web(StatusCode::BAD_REQUEST, "Invalid JSON body"))?;
        if !payload.is_object()
            || (!connect || payload.get("settings").is_some()) && !payload["settings"].is_object()
        {
            return Err(invalid());
        }
    }
    let message = if connect {
        "Connect flow not implemented yet"
    } else {
        "Settings update not implemented yet"
    };
    Ok((
        StatusCode::NOT_IMPLEMENTED,
        Json(json!({"message":message})),
    )
        .into_response())
}

async fn hevy(
    State(pool): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    input: Input<false>,
) -> Result<Json<Value>, ApiError> {
    let key = input
        .fields
        .get("apiKey")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|k| !k.is_empty() && k.encode_utf16().count() <= 200)
        .ok_or_else(invalid)?;
    visible(&pool, &user.id, "hevy").await?;
    let result = connections::job(
        writer.0.as_ref().ok_or_else(unavailable)?,
        &user.id,
        ConnectedService::Hevy,
        "link",
        Some(json!({"code":key})),
    )
    .await?;
    match result["result"].as_str() {
        Some("ok") => Ok(Json(json!({"success":true}))),
        Some("invalid") => Err(ApiError::Web(
            StatusCode::BAD_REQUEST,
            "Hevy didn't accept that API key. Check it and try again.",
        )),
        _ => Err(ApiError::Web(
            StatusCode::BAD_GATEWAY,
            "Couldn't reach Hevy to check the key. Try again shortly.",
        )),
    }
}

async fn unlink(
    State(pool): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
) -> Result<Json<Value>, ApiError> {
    let writer = writer.0.as_ref().ok_or_else(unavailable)?;
    let slug = match uri.path() {
        "/api/integrations/apple-health" => "apple-health",
        "/api/integrations/whoop/disconnect" => "whoop",
        "/api/integrations/spotify/disconnect" => "spotify",
        path => {
            let slug = path.rsplit('/').next().ok_or_else(missing)?;
            provider_access(&pool, &user.id, slug, true).await?;
            if !PROVIDERS.contains(&slug) {
                return Err(invalid());
            }
            slug
        }
    };
    let response: Value = match slug {
        "apple-health" => sqlx::query_scalar("SELECT public.kamille_api_disconnect_health($1,$2)")
            .bind(&user.id)
            .bind(Uuid::new_v4())
            .persistent(*PREPARE)
            .fetch_one(writer)
            .await
            .map_err(db)?,
        "hevy" | "spotify" => {
            let service = ConnectedService::from_slug(slug).ok_or_else(missing)?;
            let done = connections::disconnect(writer, &user.id, service).await;
            json!({"disconnected":done.map_err(changed)?})
        }
        _ => {
            let service = ConnectedService::from_slug(slug).ok_or_else(missing)?;
            let out = connections::job(writer, &user.id, service, "unlink", None).await?;
            if out["result"] == "missing" {
                return Err(ApiError::Web(StatusCode::NOT_FOUND, "Not connected"));
            }
            if out["result"] != "ok" {
                return Err(unavailable());
            }
            if slug == "strava" {
                return Ok(Json(
                    json!({"disconnected":true,"erased":{"activities":out["activities"],"files":out["files"]}}),
                ));
            }
            if uri.path() == "/api/integrations/whoop/disconnect" {
                return Ok(Json(json!({"ok":true})));
            }
            json!({"disconnected":true})
        }
    };
    if response["disconnected"] == false {
        return Err(ApiError::Web(StatusCode::NOT_FOUND, "Not connected"));
    }
    if response["disconnected"] != true {
        return Err(unavailable());
    }
    Ok(Json(json!({"disconnected":true})))
}

async fn switch(
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
    input: Input<false>,
) -> Result<Response, ApiError> {
    let writer = writer.0.as_ref().ok_or_else(unavailable)?;
    let (kind, key) = match uri.path() {
        "/api/integrations/github/sharing" => (ConnectionSwitch::Github, "enabled"),
        _ => (ConnectionSwitch::Hevy, "sendWorkouts"),
    };
    let enabled = input
        .fields
        .get(key)
        .and_then(Value::as_bool)
        .ok_or_else(invalid)?;
    let saved = connections::switch(writer, &user.id, kind, enabled).await;
    if !saved.map_err(changed)? {
        return Err(if kind == ConnectionSwitch::Github {
            ApiError::Web(StatusCode::BAD_REQUEST, "GitHub is not connected")
        } else {
            ApiError::Web(StatusCode::NOT_FOUND, "Hevy is not connected")
        });
    }
    if kind == ConnectionSwitch::Hevy && enabled {
        if std::env::var("KAMILLE_RUST_JOBS").as_deref() == Ok("1") {
            let redis = std::env::var("REDIS_URL").map_err(|_| unavailable())?;
            if kamille_api::jobs::effects::hevy_drain(&user.id, &redis)
                .await
                .is_err()
            {
                tracing::warn!("Hevy export deferred to the next scheduled sync");
            }
        } else {
            connections::job(writer, &user.id, ConnectedService::Hevy, "drain", None).await?;
        }
    }
    Ok(Json(if kind == ConnectionSwitch::Hevy {
        json!({"sendWorkouts":enabled})
    } else {
        json!({"connected":true,"shareTotals":enabled})
    })
    .into_response())
}
