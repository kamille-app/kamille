//! The shelf and the reading history of the app, and its connection to Hardcover.
mod shelf;
use super::{Contract, Repeat, Writer, contract, effects::AppInput};
use crate::User;
use axum::{
    Extension, Router,
    extract::{MatchedPath, Path, Request},
    http::StatusCode,
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{MethodFilter, MethodRouter, get, on},
};
use kamille_platform::catalogue::{self, Catalogue};
use serde_json::json;
use sqlx::PgPool;
use std::collections::HashMap;

pub(super) fn routes() -> Router<PgPool> {
    use MethodFilter as M;
    Router::new()
        .merge(crate::book_connection::routes())
        .route("/api/v1/books/search", get(shelf::search))
        .route_layer(middleware::from_fn(complete_read))
        .route(
            "/api/v1/books/syncs",
            get(|state, user, params| {
                crate::sync_history::service_history(state, user, params, "hardcover")
            }),
        )
        .merge(crate::book_details::routes())
        .merge(crate::mobile_books::routes())
        .route("/api/v1/books/statistics", get(crate::book_stats::books))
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
}

type Params = HashMap<String, String>;

fn unavailable() -> Response {
    Contract::App.error(StatusCode::SERVICE_UNAVAILABLE)
}

/// The same for a failed step, unless the database was only busy.
fn unread(e: Response) -> Response {
    match contract::busy(&e) {
        Some(_) => Contract::App.busy(Repeat::Safe),
        None => unavailable(),
    }
}

// A read answers 204 when it cannot finish without provider access.
async fn complete_read(route: MatchedPath, mut req: Request, next: Next) -> Response {
    if matches!(
        route.as_str(),
        "/api/v1/books/connection" | "/api/v1/books/search"
    ) {
        req.extensions_mut().insert(super::media::books::context());
    }
    let response = next.run(req).await;
    if response.status() == StatusCode::NO_CONTENT {
        return unavailable();
    }
    response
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
              native: Option<Extension<Catalogue>>,
              input: AppInput<KEY, BODY>| async move {
            let Some(writer) = writer else {
                return unavailable();
            };
            if action == "books.sync" {
                use super::app_connections::sync;
                return sync::run(reader, writer, user, "hardcover", sync::Surface::Books).await;
            }
            if catalogue::enabled(true) && shelf::handles(action) {
                let Some(Extension(native)) = native else {
                    return unavailable();
                };
                return shelf::run(&reader, &writer, &user, &native, action, &params, input)
                    .await
                    .unwrap_or_else(|r| r);
            }
            unavailable()
        },
    )
    .route_layer(middleware::map_response(
        move |reply: Response| async move {
            // A sync says it itself, because a repeat asks for another one. The rest
            // has an `Idempotency-Key`.
            if action == "books.sync" {
                reply
            } else {
                Contract::App.repeat(reply, Repeat::Safe)
            }
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::AppSession;
    use axum::body::{Body, to_bytes};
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
            .layer(Extension(AppSession::for_tests()))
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
        ] {
            let (status, body) = send(&app, "GET", path, false).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{path}");
            assert_eq!(body["error"]["issues"][0]["path"], field);
        }
        let (status, body) = send(&app, "GET", "/01", false).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"]["message"], "Book not found.");
        let path = format!("/syncs?cursor={}", "A".repeat(84));
        let (status, body) = send(&app, "GET", &path, false).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["error"]["issues"][0]["path"], "cursor");
    }

    #[tokio::test]
    async fn shelf_receipts_are_required_before_dispatch() {
        let app = offline().await;
        for (method, path) in [
            ("PUT", "/12/status"),
            ("PUT", "/12/progress"),
            ("PATCH", "/12"),
            ("DELETE", "/12?version=2"),
            ("POST", "/12/reads"),
            ("PATCH", "/12/reads/read"),
            ("DELETE", "/12/reads/read?version=1"),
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
        let (status, _) = send(&app, "POST", "/sync", false).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    }
}
