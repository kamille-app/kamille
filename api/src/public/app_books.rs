//! Token-client shelf, reading history, Hardcover and Goodreads imports.
mod shelf;
use super::{
    Contract, Writer,
    effects::{self, AppInput},
};
use crate::{User, import_states};
use axum::{
    Extension, Router,
    body::Body,
    extract::{FromRequest, MatchedPath, Path, Request},
    http::StatusCode,
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{MethodFilter, MethodRouter, get, on},
};
use kamille_api::jobs::catalogue::Catalogue;
use serde_json::json;
use sqlx::PgPool;
use std::collections::HashMap;

pub(super) fn routes() -> Router<PgPool> {
    use MethodFilter as M;
    Router::new()
        .merge(crate::book_connection::routes())
        .route("/api/v1/books/search", get(shelf::search))
        .route(
            "/api/v1/books/imports/current",
            get(import_states::current::<true>),
        )
        .route(
            "/api/v1/books/imports/{id}",
            get(import_states::detail::<true>),
        )
        .route(
            "/api/v1/books/imports/{id}/rows",
            get(crate::import_rows::rows::<true>),
        )
        .route_layer(middleware::from_fn(complete_read))
        .route(
            "/api/v1/books/syncs",
            get(|state, user, params| {
                crate::sync_history::service_history(state, user, params, "hardcover")
            }),
        )
        .merge(crate::book_details::routes())
        .merge(crate::mobile_books::routes())
        .route("/api/v1/books/statistics", get(crate::media_stats::books))
        .route(
            "/api/v1/books/{id}/status",
            change::<true, true>(M::PUT, "books.status"),
        )
        .route(
            "/api/v1/books/{id}/progress",
            change::<true, true>(M::PUT, "books.progress"),
        )
        .route(
            "/api/v1/books/{id}",
            change::<true, true>(M::PATCH, "books.edit")
                .merge(change::<true, false>(M::DELETE, "books.remove")),
        )
        .route(
            "/api/v1/books/{id}/reads",
            change::<true, true>(M::POST, "books.addRead"),
        )
        .route(
            "/api/v1/books/{id}/reads/{readId}",
            change::<true, true>(M::PATCH, "books.editRead")
                .merge(change::<true, false>(M::DELETE, "books.removeRead")),
        )
        .route(
            "/api/v1/books/sync",
            change::<false, false>(M::POST, "books.sync"),
        )
        .route(
            "/api/v1/books/imports/uploads",
            change::<true, true>(M::POST, "books.upload"),
        )
        .route(
            "/api/v1/books/imports",
            change::<true, true>(M::POST, "books.createImport"),
        )
        .route(
            "/api/v1/books/imports/{id}/start",
            change::<false, false>(M::POST, "books.startImport"),
        )
        .route(
            "/api/v1/books/imports/{id}",
            change::<true, false>(M::DELETE, "books.removeImport"),
        )
        .route(
            "/api/v1/books/imports/{id}/rows/{rowId}",
            change::<true, true>(M::PATCH, "books.matchRow"),
        )
}

type Params = HashMap<String, String>;

fn unavailable() -> Response {
    Contract::App.error(StatusCode::SERVICE_UNAVAILABLE)
}

// Remaining handoffs cover provider access,
// sync error presentation or import maintenance. Never retry an actual error.
async fn complete_read(
    Extension(Writer(writer)): Extension<Writer>,
    Extension(user): Extension<User>,
    route: MatchedPath,
    Path(params): Path<Params>,
    mut req: Request,
    next: Next,
) -> Response {
    let action = match route.as_str() {
        "/api/v1/books/connection" => "books.connection",
        "/api/v1/books/search" => "books.search",
        "/api/v1/books/imports/current" => "books.currentImport",
        "/api/v1/books/imports/{id}" => "books.import",
        "/api/v1/books/imports/{id}/rows" => "books.rows",
        _ => return unavailable(),
    };
    if matches!(action, "books.connection" | "books.search") {
        req.extensions_mut().insert(super::media::context());
    }
    let (parts, body) = req.into_parts();
    let response = next.run(Request::from_parts(parts.clone(), body)).await;
    if response.status() != StatusCode::NO_CONTENT {
        return response;
    }
    if super::media::imports::enabled(true) {
        return unavailable();
    }
    let Some(writer) = writer else {
        return unavailable();
    };
    match AppInput::<false, false>::from_request(Request::from_parts(parts, Body::empty()), &())
        .await
    {
        Ok(input) => effects::app(&writer, &user.id, action, json!(params), input).await,
        Err(error) => error.into_response(),
    }
}

// The local path commits each change, its receipt and its Hardcover dispatch together.
fn change<const KEY: bool, const BODY: bool>(
    method: MethodFilter,
    action: &'static str,
) -> MethodRouter<PgPool> {
    on(
        method,
        move |axum::extract::State(reader): axum::extract::State<PgPool>,
              Extension(Writer(writer)): Extension<Writer>,
              Extension(user): Extension<User>,
              Path(params): Path<Params>,
              catalogue: Option<Extension<Catalogue>>,
              input: AppInput<KEY, BODY>| async move {
            let Some(writer) = writer else {
                return unavailable();
            };
            if super::app_imports::enabled(action, true) {
                return super::app_imports::run(
                    &reader, &writer, &user.id, true, action, &params, input,
                )
                .await
                .unwrap_or_else(|r| r);
            }
            if action == "books.sync" {
                use super::app_connections::sync;
                return sync::run(reader, writer, user, "hardcover", sync::Surface::Books).await;
            }
            if super::media::imports::enabled(true) && shelf::handles(action) {
                let Some(Extension(catalogue)) = catalogue else {
                    return unavailable();
                };
                return shelf::run(&reader, &writer, &user, &catalogue, action, &params, input)
                    .await
                    .unwrap_or_else(|r| r);
            }
            effects::app(&writer, &user.id, action, json!(params), input).await
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::AppSession;
    use axum::body::to_bytes;
    use serde_json::Value;
    use tower::ServiceExt;

    async fn offline() -> Router {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        routes()
            .layer(Extension(Writer(None)))
            .layer(Extension(User {
                id: "reader".into(),
            }))
            .layer(Extension(AppSession {
                id: "session".into(),
                signed_in_at: 1,
            }))
            .with_state(pool)
    }

    async fn send(app: &Router, method: &str, path: &str, keyed: bool) -> (StatusCode, Value) {
        let mut req = Request::builder()
            .method(method)
            .uri(format!("/api/v1/books{path}"));
        if keyed {
            req = req.header("idempotency-key", "438c220f-9f3c-419a-a530-ccccac55c42d");
        }
        let reply = app
            .clone()
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = reply.status();
        let body = to_bytes(reply.into_body(), 4096).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    #[tokio::test]
    async fn native_errors_include_malformed_sync_cursors() {
        let app = offline().await;
        for (path, field) in [
            ("?status=ignored", "status"),
            ("/syncs?include=unknown", "include"),
            ("/stats?year=1800", "year"),
            ("/statistics?interval=hour", "interval"),
            ("/imports/bad/rows?state=invalid", "state"),
        ] {
            let (status, body) = send(&app, "GET", path, false).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{path}");
            assert_eq!(body["error"]["issues"][0]["path"], field);
        }
        for (path, message) in [
            ("/01", "Book not found."),
            ("/imports/bad", "Import not found."),
        ] {
            let (status, body) = send(&app, "GET", path, false).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(body["error"]["message"], message);
        }
        let path = format!("/syncs?cursor={}", "A".repeat(84));
        let (status, body) = send(&app, "GET", &path, false).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["error"]["issues"][0]["path"], "cursor");
    }

    #[tokio::test]
    async fn shelf_and_import_receipts_are_required_before_dispatch() {
        let app = offline().await;
        for (method, path) in [
            ("PUT", "/12/status"),
            ("PUT", "/12/progress"),
            ("PATCH", "/12"),
            ("DELETE", "/12?version=2"),
            ("POST", "/12/reads"),
            ("PATCH", "/12/reads/read"),
            ("DELETE", "/12/reads/read?version=1"),
            ("POST", "/imports/uploads"),
            ("POST", "/imports"),
            ("DELETE", "/imports/id"),
            ("PATCH", "/imports/id/rows/4"),
        ] {
            let (status, body) = send(&app, method, path, false).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{path}");
            assert_eq!(body["error"]["issues"][0]["path"], "Idempotency-Key");
            let (status, body) = send(&app, method, path, true).await;
            if method == "DELETE" {
                assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
            } else {
                assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
                assert_eq!(body["error"]["issues"][0]["path"], "Content-Type");
            }
        }
        for path in ["/sync", "/imports/id/start"] {
            let (status, _) = send(&app, "POST", path, false).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{path}");
        }
    }
}
