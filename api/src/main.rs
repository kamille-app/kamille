mod about;
mod account;
mod account_links;
mod activity_stats;
mod app_fitness;
mod area_reads;
mod auth;
mod block_mutations;
mod body_checks;
mod body_mutations;
mod book_connection;
mod book_details;
mod book_sync;
mod books_mutations;
mod calendar_reads;
mod calendar_selection;
mod catalog_search;
mod close_mutations;
mod comment_mutations;
mod comment_reads;
mod completions;
mod connection_details;
mod connection_reads;
mod consent_read;
mod consent_write;
mod copy_mutations;
mod custom_exercise_write;
mod custom_food_write;
mod dashboard;
mod database;
mod day_mutations;
mod delete_preflight;
mod deletion_status;
mod device_reads;
mod diary_mutations;
mod due_tasks;
mod edit_mutations;
mod entry_mutations;
mod entry_reads;
mod episode_mutations;
mod exercise_reads;
mod expenditure;
mod feed_comments;
mod feed_page;
mod feed_reactions;
mod file_reads;
mod file_visibility;
mod film_credits;
mod filter_mutations;
mod filter_reads;
mod fitness;
mod fitness_connections;
mod fitness_details;
mod fluid_mutations;
mod food_details;
mod food_lookup;
mod food_pictures;
mod food_search;
mod friend_mutations;
mod friends;
mod github_reads;
mod goal_mutations;
mod goodreads;
mod health_reads;
mod home_media;
mod import_rows;
mod import_states;
mod import_upload;
mod integration_directory;
mod label_mutations;
mod letterboxd;
mod like_mutations;
mod live_editor;
mod live_workout;
mod log_mutations;
mod manual_sync;
mod media_reads;
mod media_stats;
mod mobile;
mod mobile_account;
mod mobile_book_writes;
mod mobile_books;
mod mobile_custom_foods;
mod mobile_fitness;
mod mobile_home;
mod mobile_nutrition;
mod mobile_nutrition_writes;
mod mobile_settings;
mod mobile_social;
mod mobile_task_mutations;
mod mobile_tasks;
mod mobile_watching;
mod mobile_watching_mutations;
mod muse_capacity;
mod music_connection;
mod music_reads;
mod music_web;
mod mutations;
mod notice_reads;
mod notice_settings;
mod notice_write;
mod nutri_mutations;
mod nutrition;
mod nutrition_batch;
mod nutrition_day;
mod nutrition_photos;
mod nutrition_profile;
mod nutrition_stats;
mod oauth_redirect;
mod oauth_state;
mod pagination;
mod people_search;
mod picks_mutations;
mod place_search;
mod portion_mutations;
mod preference_mutations;
mod productivity;
mod profile_photo;
mod project_mutations;
mod provider_connection;
mod public;
mod quick_add;
mod reading;
mod reading_mutations;
mod recipe_delete_mutations;
mod recipe_editor;
mod recipe_photos;
mod recipe_preview;
mod recipe_reads;
mod removal_mutations;
mod remove_mutations;
mod routine_editor;
mod routine_mutations;
mod screen_titles;
mod season_mutations;
mod section_mutations;
mod service;
mod sessions_mutations;
mod settings;
mod settings_mutations;
mod sharing_mutations;
mod shelf_mutations;
mod social_reads;
mod staged_photo;
mod stored_reads;
mod structure_mutations;
mod switch_mutations;
mod sync_history;
mod task_activity;
mod task_bulk_mutations;
mod task_changes;
mod task_comments;
mod task_delete_mutations;
mod task_details;
mod task_duplicate_mutations;
mod task_index;
mod task_list_mutations;
mod task_lists;
mod task_mutations;
mod task_order_mutations;
mod task_reschedule_mutations;
mod task_sync;
mod task_undo_mutations;
mod task_views;
mod tasks;
mod telemetry;
mod top_picks;
mod training_reads;
mod training_week;
mod uploads;
mod view_mutations;
mod watch_delete;
mod watching;
mod water;
mod weather_mutations;
mod web_analytics;
mod web_health;
mod web_watching;
mod weekly_goals;
mod workout_delete;
mod workout_integrations;
mod workout_log;
mod workout_reads;
mod write_auth;
mod writer_db;

use auth::User;
use axum::{
    Json,
    extract::{MatchedPath, Request},
    http::{HeaderValue, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::json;
use sqlx::{
    ConnectOptions, PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::{
    env,
    str::FromStr,
    time::{Duration, Instant},
};
use tokio::{net::TcpListener, signal};

pub(crate) fn parse_uuid(value: &str) -> Option<uuid::Uuid> {
    use uuid::{Uuid, Variant};
    if value.len() == 36
        && let Ok(id) = Uuid::parse_str(value)
        && (id.is_nil()
            || id.is_max()
            || (id.get_variant() == Variant::RFC4122 && (1..=8).contains(&id.get_version_num())))
    {
        return Some(id);
    }
    None
}

// Bun's Response.json() includes the charset. Preserve it on those routes.
fn web_json(data: serde_json::Value) -> Response {
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "application/json;charset=utf-8",
        )],
        Json(data),
    )
        .into_response()
}

enum ApiError {
    Web(StatusCode, &'static str),
    Mobile,
}

impl ApiError {
    fn not_found(message: &'static str) -> Self {
        Self::Web(StatusCode::NOT_FOUND, message)
    }

    fn mobile(error: sqlx::Error) -> Self {
        Self::log_database_error(error);
        Self::Mobile
    }

    fn database(error: sqlx::Error, message: &'static str) -> Self {
        Self::log_database_error(error);
        Self::Web(StatusCode::INTERNAL_SERVER_ERROR, message)
    }

    fn log_database_error(error: sqlx::Error) {
        // No SQL, bind values or connection details in logs or responses.
        let code = error.as_database_error().and_then(|e| e.code());
        tracing::error!(
            sql_state = code.as_deref().unwrap_or("unavailable"),
            "database read failed"
        );
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        match self {
            Self::Web(status, message) => {
                (status, Json(json!({ "error": message }))).into_response()
            }
            Self::Mobile => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error": {
                    "code": "internal_error", "message": "Something went wrong. Try again."
                }})),
            )
                .into_response(),
        }
    }
}

async fn observe(request: Request, next: Next) -> Response {
    let path = request.extensions().get::<MatchedPath>().cloned();
    let start = Instant::now();
    let mut response = next.run(request).await;
    // A newer gateway may know a static route that this binary would match
    // as a detail. Return only the router template, never the request URL.
    if let Some(route) = &path
        && let Ok(value) = HeaderValue::from_str(route.as_str())
    {
        response.headers_mut().insert("x-kamille-route", value);
    }
    tracing::info!(
        route = path.as_ref().map_or("unknown", MatchedPath::as_str),
        status = response.status().as_u16(),
        duration_ms = start.elapsed().as_millis() as u64,
        "request"
    );
    response
}

async fn shutdown() {
    #[cfg(unix)]
    {
        let mut term =
            signal::unix::signal(signal::unix::SignalKind::terminate()).expect("register SIGTERM");
        tokio::select! {
            _ = signal::ctrl_c() => {},
            _ = term.recv() => {},
        }
    }
    #[cfg(not(unix))]
    let _ = signal::ctrl_c().await;
}

// There is one mode. Deployments may still set the variable that selected it.
fn accept_mode(value: Result<String, env::VarError>) -> Result<(), &'static str> {
    match value.as_deref() {
        Err(env::VarError::NotPresent) | Ok("public") => Ok(()),
        _ => Err("KAMILLE_API_MODE must be unset or public"),
    }
}

fn writer_paused(value: Result<String, env::VarError>) -> Result<bool, &'static str> {
    match value.as_deref() {
        Err(env::VarError::NotPresent) | Ok("0") => Ok(false),
        Ok("1") => Ok(true),
        _ => Err("KAMILLE_API_WRITER_PAUSED must be 0 or 1"),
    }
}

async fn writer_pool(url: &str) -> Result<PgPool, &'static str> {
    let options = PgConnectOptions::from_str(url)
        .map_err(|_| "invalid writer URL")?
        .application_name("kamille-api-writer")
        // Mobile idempotency locks use a five-second deadline in both stacks.
        .options([("timezone", "UTC"), ("statement_timeout", "5300")])
        .disable_statement_logging();
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .acquire_timeout(Duration::from_millis(500))
        .connect_with(options)
        .await
        .map_err(|_| "writer unavailable")?;
    if !writer_db::ready(&pool, true).await {
        return Err("unsafe writer permissions or unavailable schema");
    }
    Ok(pool)
}

#[tokio::main]
async fn main() -> Result<(), &'static str> {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .init();
    accept_mode(env::var("KAMILLE_API_MODE"))?;
    kamille_api::origin::validate()?;
    kamille_api::identity::validate_mail()?;
    let port: u16 = env::var("PORT")
        .unwrap_or_else(|_| "8080".into())
        .parse()
        .map_err(|_| "invalid PORT")?;
    let options =
        PgConnectOptions::from_str(&env::var("DATABASE_URL").map_err(|_| "missing DATABASE_URL")?)
            .map_err(|_| "invalid DATABASE_URL")?
            .application_name("kamille-api")
            .options([
                ("timezone", "UTC"),
                ("plan_cache_mode", "force_custom_plan"),
                ("statement_timeout", "3500"),
                ("default_transaction_read_only", "on"),
            ])
            .disable_statement_logging();
    let pool = PgPoolOptions::new()
        .max_connections(3)
        .acquire_timeout(Duration::from_secs(2))
        .connect_with(options)
        .await
        .map_err(|_| "database unavailable")?;
    if !database::ready(&pool).await {
        return Err("database reader permissions or schema unavailable");
    }
    let identity = kamille_api::identity::public_identity().await?;
    let writer = if writer_paused(env::var("KAMILLE_API_WRITER_PAUSED"))? {
        None
    } else {
        match env::var("KAMILLE_API_WRITE_DATABASE_URL") {
            Ok(url) => Some(writer_pool(&url).await?),
            Err(env::VarError::NotPresent) => None,
            _ => return Err("invalid writer URL"),
        }
    };
    let router = public::router(pool.clone(), writer.clone(), identity)?;
    tracing::info!(writes = writer.is_some(), "direct public API enabled");
    let host = env::var("KAMILLE_API_BIND").unwrap_or_else(|_| "127.0.0.1".into());
    let listener = TcpListener::bind((host.as_str(), port))
        .await
        .map_err(|_| "cannot bind PORT")?;
    let jobs = kamille_api::jobs::start(
        writer
            .clone()
            .map(|w| expenditure::plan_reads::WorkerPlans(pool.clone(), w)),
        public::FileStore,
    )
    .await?;
    let push = kamille_api::jobs::push::start(writer.is_some()).await?;
    let pictures =
        kamille_api::jobs::start_pictures(jobs.is_some(), public::food_picture_work).await?;
    if let Some(jobs) = &jobs {
        public::register_workers(jobs, pictures.as_ref(), push.as_ref());
    }
    telemetry::start();
    let router = if let Some(runtime) = &jobs {
        router.layer(axum::Extension(runtime.catalogue()))
    } else {
        router
    };
    tracing::info!(port, "listening");
    let server = axum::serve(
        listener,
        router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    );
    let result = {
        // Stop claiming work as soon as HTTP stops accepting new requests.
        // If serving fails before a signal, dropping the sender also drains jobs.
        let (stop, stopping) = tokio::sync::oneshot::channel();
        let http = async move {
            server
                .with_graceful_shutdown(async move {
                    shutdown().await;
                    let _ = stop.send(());
                })
                .await
        };
        let drain = async move {
            let _ = stopping.await;
            let finish = |runtime: Option<kamille_api::jobs::Runtime>| async move {
                if let Some(runtime) = runtime {
                    runtime.stop().await;
                }
            };
            tokio::join!(finish(jobs), finish(push), finish(pictures));
        };
        tokio::join!(http, drain).0
    };
    if let Some(writer) = writer {
        writer.close().await;
    }
    pool.close().await;
    result.map_err(|_| "server stopped unexpectedly")
}

#[cfg(test)]
mod tests;
