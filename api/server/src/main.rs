// Modules by the feature that they move with, in the order of docs/architecture.md.
// Keep the names and the empty lines, so that two moves do not meet in one place.

// The server itself, or several features
mod area_reads;
mod chart_period;
mod file_reads;
mod home_media;
mod mobile;
mod mobile_home;
mod mobile_settings;
mod notice_reads;
mod notice_settings;
mod preference_mutations;
mod public;
mod settings;
mod telemetry;
mod training_week;
mod weekly_goals;
mod writer_db;

// connections
mod connection_reads;
mod integration_directory;
mod oauth_redirect;

// books
mod book_connection;
mod book_details;
mod book_stats;
mod catalog_search;
mod mobile_books;
mod reading;

// watching
mod film_credits;
mod refreshes;
mod screen_search;
mod screen_titles;
mod title_page;
mod title_summary;
mod top_picks;
mod web_watching;

// imports
mod import_rows;
mod import_states;

// social
mod comment_reads;
mod feed_comments;
mod feed_page;
mod feed_reactions;
mod friends;
mod mobile_social;
mod people_search;
mod social_reads;

// health
mod calendar_selection;

// fitness
mod activity_stats;
mod app_fitness;
mod body_checks;
mod custom_exercise_write;
mod exercise_reads;
mod fitness;
mod fitness_details;
mod fitness_receipt;
mod live_editor;
mod live_workout;
mod mobile_fitness;
mod routine_editor;
mod routine_mutations;
mod stored_reads;
mod training_reads;
mod web_analytics;
mod workout_delete;
mod workout_log;
mod workout_reads;

// nutrition
mod copy_mutations;
mod custom_food_write;
mod day_mutations;
mod entry_mutations;
mod entry_reads;
mod expenditure;
mod fluid_mutations;
mod food_details;
mod food_lookup;
mod food_search;
mod mobile_custom_foods;
mod mobile_nutrition;
mod mobile_nutrition_writes;
mod mutations;
mod nutri_mutations;
mod nutrition;
mod nutrition_check_ins;
mod nutrition_day;
#[cfg(all(test, feature = "queue-rehearsal"))]
mod nutrition_jobs;
mod nutrition_macros;
mod nutrition_photos;
mod nutrition_profile;
mod nutrition_stats;
mod recipe_delete_mutations;
mod recipe_editor;
mod recipe_photos;
mod recipe_preview;
mod recipe_reads;
mod recipe_sharing;
mod remove_mutations;
mod sharing_mutations;
mod staged_photo;
mod water;

// productivity
mod completions;
mod due_tasks;
mod filter_reads;
mod github_reads;
mod mobile_tasks;
mod productivity;
mod task_activity;
mod task_changes;
mod task_comments;
mod task_details;
mod task_index;
mod task_list_mutations;
mod task_lists;
mod task_order_mutations;
mod task_stats;
mod task_sync;
mod task_views;
mod tasks;

// identity
mod about;
mod account;
mod account_links;
mod deletion_status;
mod removal_mutations;

// Every module reaches these through the crate root.
pub(crate) use kamille_platform::{
    database,
    input::{app_zone, day_for, mobile_day, stats_range, stats_year},
    reply::{ApiError, not_found, web_json},
    zones::{mobile_zone, viewer_zone},
};
pub(crate) use kamille_shared::{
    auth::User,
    dates::{calendar_date, iso, time_filter, web_date, zone_shape},
    ids::{mobile_key, parse_uuid},
    json, stats_period,
    text::{js_trim, picture_id, query_number},
    write_auth,
};
mod pagination {
    pub(crate) use kamille_platform::reply::invalid;
    pub(crate) use kamille_shared::pagination::{
        cursor_issue, decode_cursor, decode_text_cursor, encode_cursor, is_timestamp, limit,
        page_value, param,
    };
}

use kamille_api::start::Start;
use sqlx::{
    ConnectOptions, PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::{env, str::FromStr, time::Duration};
use tokio::{net::TcpListener, signal};
use tracing_subscriber::{filter::Targets, layer::SubscriberExt, util::SubscriberInitExt};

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

fn writer_connections(value: Result<String, env::VarError>) -> Result<u32, &'static str> {
    match value {
        // One account's task changes take one of these at a time.
        Err(env::VarError::NotPresent) => Some(5),
        Ok(n) => n.parse().ok().filter(|n| (1..=100).contains(n)),
        _ => None,
    }
    .ok_or("KAMILLE_API_WRITER_CONNECTIONS must be a number from 1 to 100")
}

async fn writer_pool(url: &str, connections: u32) -> Result<PgPool, &'static str> {
    let options = PgConnectOptions::from_str(url)
        .map_err(|_| "invalid writer URL")?
        .application_name("kamille-api-writer")
        // Mobile idempotency locks use a five-second deadline in both stacks.
        .options([("timezone", "UTC"), ("statement_timeout", "5300")])
        .disable_statement_logging();
    if !database::first_login("writer", &options, async |db| writer_db::ready(db).await)
        .await
        .ok_or("writer unavailable")?
    {
        return Err("unsafe writer permissions or unavailable schema");
    }
    Ok(PgPoolOptions::new()
        .max_connections(connections)
        .acquire_timeout(Duration::from_millis(500))
        .connect_lazy_with(options))
}

/// What reaches the log. The HTML parser would write a line for each misplaced
/// element of a page.
fn logged() -> Targets {
    Targets::new()
        .with_default(tracing::Level::INFO)
        .with_target("html5ever", tracing::Level::ERROR)
}

#[tokio::main]
async fn main() -> Result<(), &'static str> {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .finish()
        .with(logged())
        .init();
    #[cfg(feature = "queue-rehearsal")]
    tracing::warn!(
        "This is a rehearsal build. Connected services get nothing from it, their requests go to {}",
        kamille_platform::outside::stand_in()
    );
    let ignored = kamille_api::start::ignored();
    if !ignored.is_empty() {
        tracing::info!(
            "These settings no longer have any effect: {}. A server that can save always runs its jobs. Going back to an older version needs all eight again, each as 1, so remove them only after that is no longer an option.",
            ignored.join(", ")
        );
    }
    accept_mode(env::var("KAMILLE_API_MODE"))?;
    kamille_api::origin::validate()?;
    // Nothing can send mail before this. Keep it ahead of the routes and workers.
    kamille_api::identity::validate_mail()?;
    let mail = kamille_api::identity::mail_enabled();
    tracing::info!("outgoing mail: {}", if mail { "on" } else { "off" });
    kamille_platform::settings::spotify_retention_days()?;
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
    let start = kamille_api::start::decide()?;
    if !database::first_login("reader", &options, async |db| database::ready(db).await)
        .await
        .ok_or("database unavailable")?
    {
        return Err("database reader permissions or schema unavailable");
    }
    let pool = PgPoolOptions::new()
        .max_connections(3)
        .acquire_timeout(Duration::from_secs(2))
        .connect_lazy_with(options);
    let identity = kamille_api::identity::public_identity().await?;
    let writer = match start {
        Start::ReadOnly => {
            tracing::warn!("KAMILLE_API_WRITER_PAUSED is 1, so nothing is saved and no job runs");
            None
        }
        Start::Full { .. } => {
            let url =
                env::var("KAMILLE_API_WRITE_DATABASE_URL").map_err(|_| "invalid writer URL")?;
            let connections = writer_connections(env::var("KAMILLE_API_WRITER_CONNECTIONS"))?;
            Some(writer_pool(&url, connections).await?)
        }
    };
    if let Some(writer) = &writer {
        kamille_api::todoist_refresh::claim_through(writer.clone());
    }
    let router = public::router(pool.clone(), writer.clone(), identity)?;
    tracing::info!(writes = writer.is_some(), "direct public API enabled");
    let host = env::var("KAMILLE_API_BIND").unwrap_or_else(|_| "127.0.0.1".into());
    let listener = TcpListener::bind((host.as_str(), port))
        .await
        .map_err(|_| "cannot bind PORT")?;
    let (mut jobs, mut push, mut pictures) = (None, None, None);
    if let (
        Start::Full {
            push: send,
            pictures: look,
        },
        Some(writer),
    ) = (start, &writer)
    {
        let push_login = kamille_api::jobs::push::connect().await?;
        let plans = expenditure::plan_reads::WorkerPlans(pool.clone(), writer.clone());
        let store = kamille_platform::files::FileStore;
        jobs = Some(kamille_api::jobs::start(plans, store).await?);
        push = Some(kamille_api::jobs::push::start(push_login, send).await?);
        if look {
            pictures = Some(kamille_api::jobs::start_pictures(public::food_picture_work).await?);
        }
    }
    let router = if let Some(runtime) = &jobs {
        public::register_workers(runtime, pictures.as_ref(), push.as_ref());
        telemetry::start();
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
