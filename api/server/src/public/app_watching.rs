//! Token-client films, shows, diary and Letterboxd imports.
pub(super) mod catalogue;
mod changes;
mod diary;
#[cfg(all(test, feature = "queue-rehearsal"))]
pub(super) mod rehearsal;
use kamille_api::jobs::catalogue::Catalogue;

use super::{
    Contract, Writer,
    effects::{self, AppInput},
};
use crate::{
    User,
    import_states::{current, detail},
    screen_titles,
};
use axum::{
    Extension, Router,
    body::Body,
    extract::{FromRequest, Path, Request, State},
    handler::Handler,
    http::{StatusCode, Uri},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{MethodFilter, MethodRouter, get, on},
};
use serde_json::json;
use sqlx::PgPool;
use std::collections::HashMap;

type Params = HashMap<String, String>;

pub(super) fn routes() -> Router<PgPool> {
    use MethodFilter as M;
    Router::new()
        .merge(crate::mobile_watching::routes())
        .merge(crate::media_reads::routes())
        .route(
            "/api/v1/watching/statistics",
            get(crate::media_stats::watching),
        )
        .route(
            "/api/v1/watching/search",
            operation::<false, false>(M::GET, "watching.search"),
        )
        .route(
            "/api/v1/watching/titles",
            stored(screen_titles::titles, "watching.titles")
                .merge(operation::<true, true>(M::POST, "watching.addTitle")),
        )
        .route(
            "/api/v1/watching/titles/{id}",
            stored(catalogue::detail, "watching.title")
                .merge(operation::<true, true>(M::PATCH, "watching.editTitle"))
                .merge(operation::<true, false>(M::DELETE, "watching.deleteTitle")),
        )
        .route(
            "/api/v1/watching/titles/{id}/status",
            operation::<true, true>(M::PUT, "watching.status"),
        )
        .route(
            "/api/v1/watching/titles/{id}/episode-marks",
            operation::<true, true>(M::POST, "watching.markEpisodes"),
        )
        .route(
            "/api/v1/watching/titles/{id}/seasons/{seasonNumber}",
            stored(catalogue::season, "watching.season"),
        )
        .route(
            "/api/v1/watching/titles/{id}/seasons/{seasonNumber}/rating",
            operation::<true, true>(M::PUT, "watching.rateSeason"),
        )
        .route(
            "/api/v1/watching/diary",
            operation::<true, true>(M::POST, "watching.log"),
        )
        .route(
            "/api/v1/watching/diary/{id}",
            operation::<true, true>(M::PATCH, "watching.editLog")
                .merge(operation::<true, false>(M::DELETE, "watching.deleteLog")),
        )
        .route(
            "/api/v1/watching/top-picks",
            stored(crate::top_picks::picks, "watching.picks"),
        )
        .route(
            "/api/v1/watching/top-picks/{kind}",
            operation::<true, true>(M::PUT, "watching.setPicks"),
        )
        .route(
            "/api/v1/watching/imports/uploads",
            operation::<true, true>(M::POST, "watching.upload"),
        )
        .route(
            "/api/v1/watching/imports",
            operation::<true, true>(M::POST, "watching.createImport"),
        )
        .route(
            "/api/v1/watching/imports/current",
            stored(current::<false>, "watching.currentImport"),
        )
        .route(
            "/api/v1/watching/imports/{id}",
            stored(detail::<false>, "watching.readImport")
                .merge(operation::<true, false>(M::DELETE, "watching.removeImport")),
        )
        .route(
            "/api/v1/watching/imports/{id}/rows",
            stored(crate::import_rows::rows::<false>, "watching.rows"),
        )
        .route(
            "/api/v1/watching/imports/{id}/rows/{rowId}",
            operation::<true, true>(M::PATCH, "watching.choose"),
        )
        // Starting an import is repeatable and takes neither a key nor JSON.
        .route(
            "/api/v1/watching/imports/{id}/start",
            operation::<false, false>(M::POST, "watching.startImport"),
        )
}

// Only these GETs can request a catalogue refresh or import maintenance.
// Keep the layer on the GET itself: a DELETE's 204 is a final answer.
fn stored<T: 'static>(
    reader: impl Handler<T, PgPool>,
    action: &'static str,
) -> MethodRouter<PgPool> {
    get(reader).route_layer(middleware::from_fn_with_state(action, finish_read))
}

async fn finish_read(
    State(action): State<&'static str>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    Path(params): Path<Params>,
    mut req: Request,
    next: Next,
) -> Response {
    if super::media::imports::enabled(false)
        && let Some(db) = writer.0.as_ref()
    {
        req.extensions_mut()
            .insert(crate::web_watching::Direct(db.clone()));
    }
    let (parts, body) = req.into_parts();
    let response = next.run(Request::from_parts(parts.clone(), body)).await;
    if response.status() != StatusCode::NO_CONTENT {
        return response;
    }
    if super::media::imports::enabled(false) {
        return catalogue::unavailable();
    }
    let Some(pool) = writer.0 else {
        return Contract::App.error(StatusCode::SERVICE_UNAVAILABLE);
    };
    let req = Request::from_parts(parts, Body::empty());
    match AppInput::<false, false>::from_request(req, &()).await {
        Ok(input) => effects::app(&pool, &user.id, action, json!(params), input).await,
        Err(error) => error.into_response(),
    }
}

// The matched method fixes the operation and its key and body requirements.
// Only path captures become params, never values from the JSON or query.
fn operation<const KEY: bool, const BODY: bool>(
    method: MethodFilter,
    action: &'static str,
) -> MethodRouter<PgPool> {
    on(
        method,
        move |State(reader): State<PgPool>,
              Extension(writer): Extension<Writer>,
              Extension(user): Extension<User>,
              Path(params): Path<Params>,
              native: Option<Extension<Catalogue>>,
              uri: Uri,
              input: AppInput<KEY, BODY>| async move {
            let Some(pool) = writer.0 else {
                return Contract::App.error(StatusCode::SERVICE_UNAVAILABLE);
            };
            if super::media::imports::enabled(false) && action == "watching.search" {
                let Some(Extension(native)) = native else {
                    return catalogue::unavailable();
                };
                return catalogue::search(reader, pool, user, &native, &input.query)
                    .await
                    .unwrap_or_else(|r| r);
            }
            if super::app_imports::enabled(action, false) {
                return super::app_imports::run(
                    &reader, &pool, &user.id, false, action, &params, input,
                )
                .await
                .unwrap_or_else(|r| r);
            }
            if super::media::imports::enabled(false) {
                let Some(Extension(native)) = native else {
                    return catalogue::unavailable();
                };
                return changes::run(&reader, &pool, &user, &native, action, &params, input)
                    .await
                    .unwrap_or_else(|r| r);
            }
            if let Some(receipt) = &input.receipt
                && !uri.path().contains('%')
                && let Some(change) = diary::prepare(action, &params, &input.fields, &input.query)
                && let Some(answer) = change.execute(&pool, &reader, &user, uri, receipt).await
            {
                return answer;
            }
            effects::app(&pool, &user.id, action, json!(params), input).await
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
                id: "viewer".into(),
            }))
            .layer(Extension(AppSession {
                id: "session".into(),
                signed_in_at: 1,
            }))
            .with_state(pool)
    }

    async fn send(app: &Router, method: &str, path: &str, key: bool) -> (StatusCode, Value) {
        let mut req = Request::builder()
            .method(method)
            .uri(format!("/api/v1/watching/{path}"));
        if key {
            req = req.header("idempotency-key", "ede8e5e3-be64-4ff2-961c-c553ec47cd0a");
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
    async fn stored_read_errors_are_final_without_a_worker() {
        let app = offline().await;
        for (path, field) in [
            ("titles?isFavorite=false", "isFavorite"),
            ("stats?year=1899", "year"),
            ("statistics?interval=hour", "interval"),
            ("diary?from=2026-02-29", "from"),
            ("imports/bad/rows?state=x", "state"),
        ] {
            let (status, body) = send(&app, "GET", path, false).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{path}");
            assert_eq!(body["error"]["issues"][0]["path"], field);
        }
        for (path, message) in [
            ("titles/bad", "Title not found."),
            ("titles/bad/seasons/01", "Season not found."),
            ("diary/bad", "Diary entry not found."),
            ("imports/bad", "Import not found."),
        ] {
            let (status, body) = send(&app, "GET", path, false).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            assert_eq!(body["error"]["message"], message);
        }
        assert_eq!(
            send(&app, "GET", "search?q=test", false).await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    #[tokio::test]
    async fn a_private_read_handoff_is_never_a_public_empty_success() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = Router::new()
            .route(
                "/test",
                stored(|| async { StatusCode::NO_CONTENT }, "watching.title")
                    .delete(|| async { StatusCode::NO_CONTENT }),
            )
            .layer(Extension(Writer(None)))
            .layer(Extension(User {
                id: "viewer".into(),
            }))
            .with_state(pool);
        for (method, expected) in [
            ("GET", StatusCode::SERVICE_UNAVAILABLE),
            ("DELETE", StatusCode::NO_CONTENT),
        ] {
            let req = Request::builder()
                .method(method)
                .uri("/test")
                .body(Body::empty())
                .unwrap();
            assert_eq!(app.clone().oneshot(req).await.unwrap().status(), expected);
        }
    }

    #[tokio::test]
    async fn only_starting_an_import_is_keyless() {
        let app = offline().await;
        for (method, path) in [
            ("POST", "titles"),
            ("PATCH", "titles/id"),
            ("DELETE", "titles/id"),
            ("PUT", "titles/id/status"),
            ("POST", "titles/id/episode-marks"),
            ("PUT", "titles/id/seasons/0/rating"),
            ("PUT", "top-picks/tv"),
            ("POST", "diary"),
            ("PATCH", "diary/id"),
            ("DELETE", "diary/id"),
            ("POST", "imports/uploads"),
            ("POST", "imports"),
            ("DELETE", "imports/id"),
            ("PATCH", "imports/id/rows/0"),
        ] {
            let (status, body) = send(&app, method, path, false).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{method} {path}");
            assert_eq!(body["error"]["issues"][0]["path"], "Idempotency-Key");
            let (status, body) = send(&app, method, path, true).await;
            if method == "DELETE" {
                assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
            } else {
                assert_eq!(body["error"]["issues"][0]["path"], "Content-Type");
            }
        }
        assert_eq!(
            send(&app, "POST", "imports/id/start", false).await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
    }
}
