mod calendar;
mod oauth;
use super::{
    Writer,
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
        .route("/api/integrations/github/sharing", post(switch))
        .route("/api/integrations/spotify/feed", post(switch));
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

fn setting(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}
fn credentials_for(
    provider: &str,
    read: impl Fn(&str) -> Option<String>,
) -> Option<(String, String)> {
    let pair = |key: &str| {
        Some((
            read(&format!("{key}_CLIENT_ID"))?,
            read(&format!("{key}_CLIENT_SECRET"))?,
        ))
    };
    match provider {
        "github" => pair("GITHUB_APP"),
        "google-calendar" => pair("GOOGLE_CALENDAR").or_else(|| pair("GOOGLE")),
        "todoist" | "spotify" | "strava" | "whoop" | "hardcover" => pair(&provider.to_uppercase()),
        _ => None,
    }
}

fn credentials(provider: &str) -> Option<(String, String)> {
    credentials_for(provider, setting)
}

fn app_slug(read: impl Fn(&str) -> Option<String>) -> Option<String> {
    credentials_for("github", &read)?;
    read("GITHUB_APP_SLUG")
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| github_reads::valid_slug(s))
}

pub(super) fn github_slug() -> Option<String> {
    Key::load()?;
    app_slug(setting)
}

// Hevy takes a personal API key at connect time. All eight services encrypt
// the grant before handing it to a worker. Never send client settings to JS.
fn configured_with(slug: &str, has_key: bool, read: impl Fn(&str) -> Option<String>) -> bool {
    has_key
        && match slug {
            "hevy" => true,
            "github" => app_slug(read).is_some(),
            _ => credentials_for(slug, read).is_some(),
        }
}

pub(crate) fn configured(slug: &str) -> bool {
    configured_with(slug, Key::load().is_some(), setting)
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
        Ok(rows) => rows
            .into_iter()
            .filter(|slug| configured_with(slug, true, setting))
            .collect(),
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
fn db(error: sqlx::Error) -> ApiError {
    ApiError::database(error, "Could not update integration")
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

pub(super) async fn provider_job(
    pool: &PgPool,
    user: &str,
    provider: &str,
    operation: &str,
    data: Option<Value>,
) -> Result<Value, ApiError> {
    let id = Uuid::new_v4();
    let payload = if let Some(data) = data {
        let packet =
            json!({"user":user,"id":id,"provider":provider,"operation":operation,"data":data});
        let (cipher, nonce) = Key::load()
            .and_then(|k| k.seal(&packet.to_string()))
            .ok_or_else(unavailable)?;
        json!({"cipher":cipher,"nonce":nonce})
    } else {
        json!({})
    };
    let submit = |action: &str, body: Value| {
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_provider_job($1,$2,$3,$4,$5)")
            .bind(user)
            .bind(id)
            .bind(provider)
            .bind(action.to_owned())
            .bind(body)
            .persistent(*PREPARE)
            .fetch_one(pool)
    };
    let mut result = submit(operation, payload).await.map_err(db)?;
    let until = std::time::Instant::now() + std::time::Duration::from_secs(33);
    let mut delay = 100;
    while result["result"] == "pending" && operation != "drain" {
        if std::time::Instant::now() > until {
            return Err(unavailable());
        }
        tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
        delay = (delay * 2).min(1000);
        result = submit("result", json!({})).await.map_err(db)?;
    }
    match result["result"].as_str() {
        Some("busy") => Err(ApiError::Web(
            StatusCode::CONFLICT,
            "Another connection change is in progress",
        )),
        Some("hidden") => Err(missing()),
        Some("failed" | "gone") | None => Err(unavailable()),
        _ => Ok(result),
    }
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
    let result = provider_job(
        writer.0.as_ref().ok_or_else(unavailable)?,
        &user.id,
        "hevy",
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
    let op = Uuid::new_v4();
    let response: Value = match slug {
        "apple-health" => sqlx::query_scalar("SELECT public.kamille_api_disconnect_health($1,$2)")
            .bind(&user.id)
            .bind(op)
            .persistent(*PREPARE)
            .fetch_one(writer)
            .await
            .map_err(db)?,
        "hevy" | "spotify" => {
            sqlx::query_scalar("SELECT public.kamille_api_disconnect_provider($1,$2,$3)")
                .bind(&user.id)
                .bind(op)
                .bind(slug)
                .persistent(*PREPARE)
                .fetch_one(writer)
                .await
                .map_err(db)?
        }
        _ => {
            let out = provider_job(writer, &user.id, slug, "unlink", None).await?;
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
    State(pool): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
    input: Input<false>,
) -> Result<Response, ApiError> {
    let writer = writer.0.as_ref().ok_or_else(unavailable)?;
    let (kind, key) = match uri.path() {
        "/api/integrations/github/sharing" => ("github", "enabled"),
        "/api/integrations/hevy/settings" => ("hevy", "sendWorkouts"),
        _ => {
            let mut data = json!({});
            for k in ["enabled", "likedSongsEnabled"] {
                if let Some(value) = input.fields.get(k) {
                    data[k] = json!(value.as_bool().ok_or_else(invalid)?);
                }
            }
            if data == json!({}) {
                return Err(invalid());
            }
            let result = change_feed(
                writer,
                &user.id,
                data["enabled"].as_bool(),
                data["likedSongsEnabled"].as_bool(),
                None,
            )
            .await
            .map_err(|e| ApiError::database(e, "Failed to update Spotify sharing"))?;
            if result.is_none() {
                return Err(ApiError::Web(
                    StatusCode::BAD_REQUEST,
                    "Spotify is not connected.",
                ));
            }
            return crate::connection_details::spotify_feed(State(pool), Extension(user)).await;
        }
    };
    let enabled = input
        .fields
        .get(key)
        .and_then(Value::as_bool)
        .ok_or_else(invalid)?;
    let saved = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_integration_switch($1,$2,$3,$4)",
    )
    .bind(&user.id)
    .bind(Uuid::new_v4())
    .bind(kind)
    .bind(enabled)
    .persistent(*PREPARE)
    .fetch_one(writer)
    .await
    .map_err(db)?;
    if saved["code"] == "not_connected" {
        return Err(if kind == "github" {
            ApiError::Web(StatusCode::BAD_REQUEST, "GitHub is not connected")
        } else {
            ApiError::Web(StatusCode::NOT_FOUND, "Hevy is not connected")
        });
    }
    if saved["enabled"] != enabled {
        return Err(unavailable());
    }
    if kind == "hevy" && enabled {
        if std::env::var("KAMILLE_RUST_JOBS").as_deref() == Ok("1") {
            let redis = std::env::var("REDIS_URL").map_err(|_| unavailable())?;
            if kamille_api::jobs::effects::hevy_drain(&user.id, &redis)
                .await
                .is_err()
            {
                tracing::warn!("Hevy export deferred to the next scheduled sync");
            }
        } else {
            provider_job(writer, &user.id, kind, "drain", None).await?;
        }
    }
    Ok(Json(if kind == "hevy" {
        json!({"sendWorkouts":enabled})
    } else {
        json!({"connected":true,"shareTotals":enabled})
    })
    .into_response())
}

// The mobile receipt covers both switches. Only the first command claims it,
// and a replay must never reapply the second change.
pub(super) async fn change_feed(
    pool: &PgPool,
    user: &str,
    playlists: Option<bool>,
    liked: Option<bool>,
    mut receipt: Option<(Uuid, String)>,
) -> Result<Option<bool>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    for (kind, enabled) in [("playlist", playlists), ("liked", liked)] {
        let Some(enabled) = enabled else { continue };
        let reply: Value = if let Some((key, hash)) = receipt.take() {
            let command = if enabled {
                kind.to_owned()
            } else {
                format!("{kind}-off")
            };
            sqlx::query_scalar("SELECT public.kamille_api_mobile_music_sharing($1,$2,$3,$4,$5)")
                .bind(user)
                .bind(Uuid::new_v4())
                .bind(command)
                .bind(key)
                .bind(hash)
                .persistent(*PREPARE)
                .fetch_one(&mut *tx)
                .await?
        } else {
            sqlx::query_scalar("SELECT public.kamille_api_write_integration_switch($1,$2,$3,$4)")
                .bind(user)
                .bind(Uuid::new_v4())
                .bind(kind)
                .bind(enabled)
                .persistent(*PREPARE)
                .fetch_one(&mut *tx)
                .await?
        };
        if reply["replayed"] == true {
            tx.commit().await?;
            return Ok(Some(true));
        }
        if reply.get("code").is_some() {
            tx.rollback().await?;
            return Ok(None);
        }
    }
    tx.commit().await?;
    Ok(Some(false))
}

#[cfg(test)]
mod availability_tests {
    use super::*;

    #[test]
    fn missing_key_unknown_provider_and_partial_configuration_stay_hidden() {
        let all = |_: &str| Some(String::from("example"));
        for slug in PROVIDERS {
            assert!(!configured_with(slug, false, all));
            assert!(configured_with(slug, true, all));
            assert_eq!(configured_with(slug, true, |_| None), slug == "hevy");
        }
        assert!(!configured_with("other", true, all));
        assert!(!configured_with("spotify", true, |k| (k
            == "SPOTIFY_CLIENT_ID")
            .then(|| "id".into())));
        assert!(!configured_with("github", true, |k| (k
            != "GITHUB_APP_SLUG")
            .then(|| "value".into())));
        assert!(!configured_with("github", true, |_| Some(
            "invalid slug".into()
        )));
        assert!(!configured_with("google-calendar", true, |k| matches!(
            k,
            "GOOGLE_CALENDAR_CLIENT_ID" | "GOOGLE_CLIENT_SECRET"
        )
        .then(|| "value".into())));
        assert!(configured_with("google-calendar", true, |k| matches!(
            k,
            "GOOGLE_CLIENT_ID" | "GOOGLE_CLIENT_SECRET"
        )
        .then(|| "value".into())));
    }
}
