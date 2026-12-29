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
#[cfg(feature = "native-auth")]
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
#[cfg(feature = "native-auth")]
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

use auth::{User, Verifier};
use axum::{
    Json, Router,
    extract::{MatchedPath, Request, State},
    http::{HeaderValue, StatusCode, header::CACHE_CONTROL},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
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
use tower_http::{set_header::SetResponseHeaderLayer, timeout::TimeoutLayer};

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

async fn ready(
    State(pool): State<PgPool>,
    axum::Extension(writer): axum::Extension<Option<PgPool>>,
) -> StatusCode {
    let writable = match writer {
        Some(pool) => writer_db::ready(&pool, false).await,
        None => true,
    };
    if writable && database::ready(&pool).await {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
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

type Writer = (PgPool, write_auth::WriteVerifier);

async fn require_write(
    State(verifier): State<write_auth::WriteVerifier>,
    request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let (mut parts, body) = request.into_parts();
    // Raise the pre-authentication limit only for these exact operations.
    // A routine may contain forty notes of up to 4000 UTF-16 units each.
    let limit = match parts.uri.path() {
        "/api/reading/imports" | "/api/v1/books/imports"
            if parts.method == axum::http::Method::POST =>
        {
            goodreads::MAX_BODY
        }
        "/api/watching/imports" | "/api/v1/watching/imports"
            if parts.method == axum::http::Method::POST =>
        {
            letterboxd::MAX_BODY
        }
        "/api/nutrition/entries/batch" if parts.method == axum::http::Method::POST => {
            nutrition_batch::MAX_BODY
        }
        path if workout_log::action(&parts.method, path).is_some() => workout_log::MAX_BODY,
        path if recipe_editor::whole(&parts.method, path) => recipe_editor::MAX_BODY,
        path if parts.method == axum::http::Method::PATCH
            && path
                .strip_prefix("/api/fitness/live/")
                .and_then(parse_uuid)
                .is_some() =>
        {
            live_editor::MAX_BODY
        }
        "/api/fitness/routines" if parts.method == axum::http::Method::POST => {
            routine_editor::MAX_BODY
        }
        path if parts.method == axum::http::Method::PATCH
            && path
                .strip_prefix("/api/fitness/routines/")
                .and_then(parse_uuid)
                .is_some() =>
        {
            routine_editor::MAX_BODY
        }
        path if parts.method == axum::http::Method::POST
            && path
                .strip_prefix("/api/feed/updates/")
                .and_then(|s| s.strip_suffix("/comments"))
                .and_then(feed_reactions::update_key)
                .is_some() =>
        {
            feed_reactions::COMMENT_LIMIT
        }
        "/api/nutrition/entries/copy" | "/api/v1/nutrition/entries/copy" => 16_384,
        "/api/social/reports" | "/api/v1/reports" => 32_768,
        path if path.starts_with("/api/tasks/") && path.contains("/comments") => {
            task_comments::LIMIT
        }
        path if path.starts_with("/api/v1/tasks/") && path.contains("/comments") => {
            task_comments::LIMIT
        }
        "/api/v1/tasks/reorder" => mobile_task_mutations::LIMIT,
        "/api/v1/tasks/reorder-day" | "/api/v1/tasks/reschedule-overdue" => 20_480,
        "/api/integrations/google-calendar/calendars"
            if parts.method == axum::http::Method::PUT =>
        {
            calendar_selection::LIMIT
        }
        "/api/tasks/reorder" => 40_960,
        "/api/tasks/bulk" if parts.method == axum::http::Method::POST => 20_480,
        "/api/tasks/reschedule" => 20_480,
        path if app_fitness::has_long_body(&parts.method, path) => app_fitness::MAX_BODY,
        _ => 8192,
    };
    let bytes = axum::body::to_bytes(body, limit)
        .await
        .map_err(|_| StatusCode::PAYLOAD_TOO_LARGE)?;
    let write = verifier
        .verify(&parts, &bytes)
        .ok_or(StatusCode::UNAUTHORIZED)?;
    parts.extensions.insert(write);
    Ok(next.run(Request::from_parts(parts, bytes.into())).await)
}

fn app(pool: PgPool, verifier: Verifier, writer: Option<Writer>) -> Router {
    let reads = tasks::routes()
        .merge(media_reads::routes())
        .merge(task_views::routes())
        .merge(exercise_reads::routes())
        .merge(recipe_reads::routes())
        .merge(task_activity::routes())
        .merge(task_changes::routes())
        .merge(workout_reads::routes())
        .merge(entry_reads::routes())
        .merge(training_reads::routes())
        .merge(training_week::routes())
        .merge(account_links::routes())
        .merge(connection_details::routes())
        .merge(consent_read::routes())
        .merge(sync_history::routes())
        .merge(about::routes())
        .merge(deletion_status::routes())
        .merge(media_stats::routes())
        .merge(github_reads::routes())
        .merge(web_health::routes())
        .merge(notice_reads::routes())
        .merge(notice_settings::routes())
        .merge(import_states::routes())
        .merge(food_lookup::routes())
        .merge(food_search::routes())
        .merge(place_search::routes())
        .merge(calendar_reads::routes())
        .merge(feed_page::routes())
        .merge(mobile_social::routes())
        .merge(file_reads::routes())
        .merge(filter_reads::routes())
        .merge(film_credits::routes())
        .merge(expenditure::routes())
        .merge(expenditure::plan_reads::routes())
        .merge(book_sync::routes())
        .merge(book_connection::routes())
        .merge(catalog_search::routes())
        .merge(device_reads::routes())
        .merge(music_reads::routes())
        .merge(music_web::routes())
        .merge(music_connection::routes())
        .merge(area_reads::routes())
        .merge(friends::routes())
        .merge(top_picks::routes())
        .merge(import_rows::routes())
        .merge(web_analytics::routes())
        .merge(nutrition_day::routes())
        .merge(home_media::routes())
        .merge(weekly_goals::routes())
        .merge(screen_titles::routes())
        .merge(integration_directory::routes())
        .merge(connection_reads::routes())
        .merge(productivity::routes())
        .merge(web_watching::routes())
        .merge(due_tasks::routes())
        .merge(task_index::routes())
        .merge(task_lists::routes())
        .merge(stored_reads::routes())
        .merge(health_reads::routes())
        .merge(activity_stats::routes())
        .merge(nutrition_stats::routes())
        .merge(feed_comments::routes())
        .merge(comment_reads::routes())
        .merge(people_search::routes())
        .merge(dashboard::routes())
        .merge(social_reads::routes())
        .merge(live_workout::routes())
        .merge(nutrition_profile::routes())
        .merge(body_checks::routes())
        .merge(book_details::routes())
        .merge(task_details::routes())
        .merge(food_details::routes())
        .merge(fitness_details::routes())
        .merge(mobile_custom_foods::routes())
        .merge(water::routes())
        .merge(completions::routes())
        .merge(settings::routes())
        .merge(mobile_settings::routes())
        .merge(mobile_watching::routes())
        .merge(mobile_tasks::routes())
        .merge(quick_add::routes())
        .merge(task_sync::routes())
        .merge(mobile_fitness::routes())
        .merge(mobile_home::routes())
        .merge(fitness::routes())
        .merge(fitness_connections::routes())
        .merge(watching::routes())
        .merge(reading::routes())
        .merge(nutrition::routes())
        .merge(mobile_books::routes())
        .merge(mobile_nutrition::routes())
        .merge(mobile::routes())
        .merge(account::routes())
        .route_layer(middleware::from_fn_with_state(verifier, auth::require_user))
        .route("/healthz", get(|| async { StatusCode::OK }))
        .route(
            "/readyz",
            get(ready).layer(axum::Extension(writer.as_ref().map(|(p, _)| p.clone()))),
        )
        .with_state(pool.clone());
    let decisions = service::routes().with_state(pool.clone());
    let preview = recipe_preview::routes()
        .merge(delete_preflight::routes())
        .with_state(pool);
    let routes = match writer {
        None => reads,
        Some((pool, verifier)) => reads
            .merge(decisions.route_layer(middleware::from_fn_with_state(
                verifier.clone(),
                service::authorize,
            )))
            .merge(
                notice_write::routes()
                    .merge(mutations::routes())
                    .merge(label_mutations::routes())
                    .merge(feed_reactions::routes())
                    .merge(like_mutations::routes())
                    .merge(preference_mutations::routes())
                    .merge(entry_mutations::routes())
                    .merge(section_mutations::routes())
                    .merge(view_mutations::routes())
                    .merge(day_mutations::routes())
                    .merge(task_mutations::routes())
                    .merge(sharing_mutations::routes())
                    .merge(project_mutations::routes())
                    .merge(watch_delete::routes())
                    .merge(portion_mutations::routes())
                    .merge(workout_integrations::routes())
                    .merge(workout_log::routes())
                    .merge(app_fitness::routes())
                    .merge(workout_delete::routes())
                    .merge(friend_mutations::routes())
                    .merge(block_mutations::routes())
                    .merge(comment_mutations::routes())
                    .merge(recipe_delete_mutations::routes())
                    .merge(recipe_editor::routes())
                    .merge(recipe_photos::routes())
                    .merge(preview)
                    .merge(goodreads::routes())
                    .merge(mobile_book_writes::routes())
                    .merge(nutrition_batch::routes())
                    .merge(task_delete_mutations::routes())
                    .merge(shelf_mutations::routes())
                    .merge(remove_mutations::routes())
                    .merge(close_mutations::routes())
                    .merge(sessions_mutations::routes())
                    .merge(books_mutations::routes())
                    .merge(structure_mutations::routes())
                    .merge(settings_mutations::routes())
                    .merge(removal_mutations::routes())
                    .merge(switch_mutations::routes())
                    .merge(goal_mutations::routes())
                    .merge(nutri_mutations::routes())
                    .merge(nutrition_photos::routes())
                    .merge(mobile_nutrition_writes::routes())
                    .merge(uploads::routes())
                    .merge(calendar_selection::routes())
                    .merge(provider_connection::routes())
                    .merge(manual_sync::routes())
                    .merge(consent_write::routes())
                    .merge(muse_capacity::routes())
                    .merge(task_order_mutations::routes())
                    .merge(task_comments::routes())
                    .merge(task_undo_mutations::routes())
                    .merge(task_duplicate_mutations::routes())
                    .merge(task_bulk_mutations::routes())
                    .merge(task_reschedule_mutations::routes())
                    .merge(mobile_task_mutations::routes())
                    .merge(letterboxd::routes())
                    .merge(mobile_watching_mutations::routes())
                    .merge(live_editor::routes())
                    .merge(oauth_state::routes())
                    .merge(routine_editor::routes())
                    .merge(routine_mutations::routes())
                    .merge(copy_mutations::routes())
                    .merge(episode_mutations::routes())
                    .merge(season_mutations::routes())
                    .merge(weather_mutations::routes())
                    .merge(diary_mutations::routes())
                    .merge(reading_mutations::routes())
                    .merge(picks_mutations::routes())
                    .merge(edit_mutations::routes())
                    .merge(log_mutations::routes())
                    .merge(body_mutations::routes())
                    .merge(fluid_mutations::routes())
                    .merge(file_visibility::routes())
                    .merge(profile_photo::routes())
                    .merge(mobile_account::routes())
                    .merge(food_pictures::routes())
                    .merge(filter_mutations::routes())
                    .merge(custom_food_write::routes())
                    .merge(custom_exercise_write::routes())
                    .route_layer(middleware::from_fn_with_state(verifier, require_write))
                    .with_state(pool),
            ),
    };
    routes
        .layer(TimeoutLayer::with_status_code(
            StatusCode::GATEWAY_TIMEOUT,
            Duration::from_secs(6),
        ))
        .layer(middleware::from_fn(observe))
        .layer(SetResponseHeaderLayer::overriding(
            CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        ))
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

fn writer_paused(value: Result<String, env::VarError>) -> Result<bool, &'static str> {
    match value.as_deref() {
        Err(env::VarError::NotPresent) | Ok("0") => Ok(false),
        Ok("1") => Ok(true),
        _ => Err("KAMILLE_API_WRITER_PAUSED must be 0 or 1"),
    }
}

async fn writer(read_secret: &str) -> Result<Option<Writer>, &'static str> {
    if writer_paused(env::var("KAMILLE_API_WRITER_PAUSED"))? {
        return Ok(None);
    }
    let (url, secret) = match (
        env::var("KAMILLE_API_WRITE_DATABASE_URL"),
        env::var("KAMILLE_API_WRITE_SECRET"),
    ) {
        (Err(env::VarError::NotPresent), Err(env::VarError::NotPresent)) => return Ok(None),
        (Ok(url), Ok(secret)) if !url.trim().is_empty() && secret != read_secret => (url, secret),
        _ => return Err("configure an independent write secret and database together"),
    };
    let verifier = write_auth::WriteVerifier::new(&secret)?;
    Ok(Some((writer_pool(&url, false).await?, verifier)))
}

async fn writer_pool(url: &str, direct: bool) -> Result<PgPool, &'static str> {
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
    if !writer_db::ready(&pool, direct).await {
        return Err("unsafe writer permissions or unavailable schema");
    }
    Ok(pool)
}

#[tokio::main]
async fn main() -> Result<(), &'static str> {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .init();
    kamille_api::origin::validate()?;
    #[cfg(feature = "native-auth")]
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
    let mode = env::var("KAMILLE_API_MODE");
    let (router, writer) = match mode.as_deref() {
        Ok("private") | Err(env::VarError::NotPresent) => {
            let secret =
                env::var("KAMILLE_API_SECRET").map_err(|_| "missing KAMILLE_API_SECRET")?;
            let verifier = Verifier::new(&secret)?;
            let writer = writer(&secret).await?;
            let router = app(pool.clone(), verifier, writer.clone());
            #[cfg(feature = "native-auth")]
            let router = kamille_api::identity::mount(router, &secret).await?;
            (router, writer.map(|(pool, _)| pool))
        }
        #[cfg(feature = "native-auth")]
        Ok("public") => {
            let identity = kamille_api::identity::public_identity().await?;
            let writer = if writer_paused(env::var("KAMILLE_API_WRITER_PAUSED"))? {
                None
            } else {
                match env::var("KAMILLE_API_WRITE_DATABASE_URL") {
                    Ok(url) => Some(writer_pool(&url, true).await?),
                    Err(env::VarError::NotPresent) => None,
                    _ => return Err("invalid writer URL"),
                }
            };
            let router = public::router(pool.clone(), writer.clone(), identity)?;
            tracing::info!(writes = writer.is_some(), "direct public API enabled");
            (router, writer)
        }
        _ => return Err("invalid or unsupported KAMILLE_API_MODE"),
    };
    let host = env::var("KAMILLE_API_BIND").unwrap_or_else(|_| "127.0.0.1".into());
    let listener = TcpListener::bind((host.as_str(), port))
        .await
        .map_err(|_| "cannot bind PORT")?;
    #[cfg(feature = "native-auth")]
    let jobs = kamille_api::jobs::start(
        writer
            .clone()
            .map(|w| expenditure::plan_reads::WorkerPlans(pool.clone(), w)),
        public::FileStore,
    )
    .await?;
    #[cfg(feature = "native-auth")]
    let push = kamille_api::jobs::push::start(writer.is_some()).await?;
    #[cfg(feature = "native-auth")]
    let pictures =
        kamille_api::jobs::start_pictures(jobs.is_some(), public::food_picture_work).await?;
    #[cfg(feature = "native-auth")]
    if let Some(jobs) = &jobs {
        public::register_workers(jobs, pictures.as_ref(), push.as_ref());
    }
    #[cfg(feature = "native-auth")]
    if mode.as_deref() == Ok("public") {
        telemetry::start();
    }
    #[cfg(feature = "native-auth")]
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
    #[cfg(not(feature = "native-auth"))]
    let result = server.with_graceful_shutdown(shutdown()).await;
    #[cfg(feature = "native-auth")]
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
