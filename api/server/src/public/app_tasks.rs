//! Token clients get their own task projections and keyed commands. Internal
//! receipts, operation IDs and handoff markers never go on the wire.
pub(super) mod quick;
mod writes;
use super::{
    Contract, Writer, contract,
    effects::AppInput,
    lane::{self, Missed},
    task_reads, task_routes,
};
use crate::{User, pagination::param};
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::json;
use sqlx::PgPool;
use std::collections::HashMap;

pub(super) fn routes() -> Router<PgPool> {
    // Only the pure v1 read routers are merged. Shared modules also have
    // website functions, so choose their v1 functions explicitly.
    Router::new()
        .route("/api/v1/tasks/today", get(crate::due_tasks::today))
        .route("/api/v1/tasks/upcoming", get(crate::due_tasks::upcoming))
        .merge(crate::task_details::routes())
        .route("/api/v1/tasks/quick-add", get(quick::get))
        .route("/api/v1/tasks/sync", get(sync))
        .route("/api/v1/tasks/inbox", get(inbox))
        .route("/api/v1/tasks/overview", get(overview))
        .route("/api/v1/tasks/changes", get(changes))
        .route("/api/v1/tasks/history", get(task_routes::history::get))
        .route(
            "/api/v1/tasks/{id}/comments",
            get(task_routes::comments::get),
        )
        .route("/api/v1/tasks/search", get(crate::mobile_tasks::search))
        .route("/api/v1/tasks/completions", get(crate::completions::mobile))
        .route("/api/v1/tasks/completed", get(crate::task_lists::completed))
        .route(
            "/api/v1/tasks/filters/{id}",
            get(crate::filter_reads::mobile),
        )
        .route(
            "/api/v1/tasks/statistics",
            get(crate::activity_stats::stats::<false>),
        )
        .route("/api/v1/tasks/productivity", get(task_routes::karma::get))
        .route("/api/v1/tasks/view-options", get(view_options))
        .merge(writes::routes())
}

type Params = HashMap<String, String>;
type QueryPairs = Vec<(String, String)>;

fn unavailable() -> Response {
    Contract::App.error(StatusCode::SERVICE_UNAVAILABLE)
}

/// For a read that the website shares. A busy database keeps its own answer.
fn unread(e: crate::ApiError, otherwise: StatusCode) -> Response {
    match contract::busy(&e.into_response()) {
        Some(repeat) => Contract::App.busy(repeat),
        None => Contract::App.error(otherwise),
    }
}

async fn sync(
    pool: State<PgPool>,
    user: Extension<User>,
    writer: Extension<Writer>,
    Query(params): Query<QueryPairs>,
) -> Response {
    let Some(db) = writer.0.0.as_ref() else {
        return unavailable();
    };
    match crate::task_sync::direct(&pool, db, &user.id, &params).await {
        Ok((response, schedule)) => {
            if schedule {
                let _ = task_routes::changes(pool, user, writer).await;
            }
            response
        }
        Err(e) => e.into_response(),
    }
}

async fn changes(
    pool: State<PgPool>,
    user: Extension<User>,
    writer: Extension<Writer>,
    Query(query): Query<QueryPairs>,
) -> Response {
    let id = user.id.clone();
    let Json(state) = match task_routes::changes(pool, user, writer).await {
        Ok(state) => state,
        Err(e) => return unread(e, StatusCode::INTERNAL_SERVER_ERROR),
    };
    let Some(revision) = state["revision"]
        .as_i64()
        .and_then(|v| i32::try_from(v).ok())
    else {
        return Contract::App.error(StatusCode::INTERNAL_SERVER_ERROR);
    };
    Json(crate::task_changes::mobile_changes(
        &id,
        revision,
        param(&query, "cursor"),
    ))
    .into_response()
}

async fn inbox(
    pool: State<PgPool>,
    user: Extension<User>,
    Extension(writer): Extension<Writer>,
) -> Response {
    let response = crate::task_lists::inbox(pool.clone(), user.clone())
        .await
        .into_response();
    if response.status() != StatusCode::NO_CONTENT {
        return response;
    }
    let id = match task_reads::ensure_inbox(writer, &user).await {
        Ok(id) => id,
        Err(e) => return unread(e, StatusCode::SERVICE_UNAVAILABLE),
    };
    crate::task_details::project(pool, user, Path(id.to_string()))
        .await
        .into_response()
}

async fn view_options(
    pool: State<PgPool>,
    user: Extension<User>,
    Extension(writer): Extension<Writer>,
) -> Response {
    let response = crate::task_views::view_options(pool.clone(), user.clone())
        .await
        .into_response();
    if response.status() != StatusCode::NO_CONTENT {
        return response;
    }
    if let Err(e) = task_reads::ensure_inbox(writer, &user).await {
        return unread(e, StatusCode::SERVICE_UNAVAILABLE);
    }
    crate::task_views::view_options(pool, user)
        .await
        .into_response()
}

async fn overview(
    pool: State<PgPool>,
    user: Extension<User>,
    Extension(writer): Extension<Writer>,
    q: Query<QueryPairs>,
) -> Response {
    let response = crate::task_index::overview(pool.clone(), user.clone(), q.clone())
        .await
        .into_response();
    if response.status() != StatusCode::NO_CONTENT {
        return response;
    }
    if let Err(e) = task_reads::ensure_inbox(writer, &user).await {
        return unread(e, StatusCode::SERVICE_UNAVAILABLE);
    }
    crate::task_index::overview(pool, user, q)
        .await
        .into_response()
}
