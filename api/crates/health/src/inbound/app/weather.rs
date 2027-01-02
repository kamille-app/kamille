//! The place for the weather, in the app. A change has a key.
use crate::{
    core::{
        places::{app_places, search_text},
        weather::{Spot, tenths},
    },
    outbound::{
        places,
        weather::{self, Change},
    },
};
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::{HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, put},
};
use kamille_platform::{
    contract::{Contract, Repeat},
    database::Error,
    input::{AppInput, app_zone, invalid},
    limits::{Bucket, Limits},
    reply::ApiError,
    request::Writer,
};
use kamille_shared::{auth::User, pagination::param, text::js_trim};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::sync::Arc;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/settings/weather/place", put(save).delete(clear))
        .route("/api/v1/settings/weather/places", get(search))
}

/// A repeat is always safe: these routes read, or a change has a key.
fn failure(error: Error) -> ApiError {
    ApiError::mobile(error).repeat(Repeat::Safe)
}
fn unavailable() -> Response {
    Contract::App.error(StatusCode::SERVICE_UNAVAILABLE)
}
fn problem(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({"error":{"code":code,"message":message}})),
    )
        .into_response()
}

/// Whether the change was saved before, or the answer that says why it is not saved.
fn replayed(change: Result<Change, Error>) -> Result<bool, Response> {
    match change {
        Ok(Change::Saved) => Ok(false),
        Ok(Change::Replayed) => Ok(true),
        Ok(Change::KeyReused) => Err(problem(
            StatusCode::CONFLICT,
            "idempotency_key_reused",
            "This Idempotency-Key belongs to another request.",
        )),
        Err(error) => Err(failure(error).into_response()),
    }
}
fn marked(mut response: Response, replayed: bool) -> Response {
    if replayed {
        let yes = HeaderValue::from_static("true");
        response.headers_mut().insert("idempotency-replayed", yes);
    }
    response
}

async fn search(
    Extension(limits): Extension<Arc<Limits>>,
    Extension(user): Extension<User>,
    Query(query): Query<Vec<(String, String)>>,
) -> Response {
    let Some(q) = param(&query, "q").filter(|s| !s.contains('\0')) else {
        return invalid(true, "q", "q is needed");
    };
    if js_trim(q).encode_utf16().count() >= 2
        && let Some(wait) = limits.hit(Bucket::Places(user.id))
    {
        return Contract::App.limited(wait);
    }
    let Some(text) = search_text(q) else {
        return Json(app_places(&[])).into_response();
    };
    if let Some(found) = places::search(&text).await {
        return Json(app_places(&found)).into_response();
    }
    // A second try would wait for the same provider past the time that the
    // public connection stays open.
    problem(
        StatusCode::SERVICE_UNAVAILABLE,
        "unavailable",
        "The place search did not answer.",
    )
}

async fn save(
    State(reader): State<PgPool>,
    Extension(Writer(writer)): Extension<Writer>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
    input: AppInput<true, true>,
) -> Response {
    let (Some(writer), Some(receipt)) = (writer, input.receipt) else {
        return unavailable();
    };
    let Some(name) = input
        .fields
        .get("name")
        .and_then(Value::as_str)
        .map(js_trim)
        .filter(|s| !s.is_empty() && s.encode_utf16().count() <= 200)
    else {
        return invalid(true, "name", "Enter a place name of up to 200 characters.");
    };
    let degrees = |key: &str, max| {
        let degrees = input.fields.get(key).and_then(Value::as_f64);
        degrees.and_then(|n| tenths(n, max))
    };
    let Some(lat) = degrees("latitude", 90.0) else {
        return invalid(true, "latitude", "Expected a latitude from -90 to 90.");
    };
    let Some(lon) = degrees("longitude", 180.0) else {
        return invalid(true, "longitude", "Expected a longitude from -180 to 180.");
    };
    let zone = match app_zone(&reader, &user.id, &params).await {
        Ok(zone) => zone,
        Err(response) => return Contract::App.repeat(response, Repeat::Safe),
    };
    let spot = Spot { lat, lon };
    let change = weather::save_once(&writer, &user.id, name, spot, &zone, receipt).await;
    let replayed = match replayed(change) {
        Ok(replayed) => replayed,
        Err(response) => return response,
    };
    match weather::place(&reader, &user.id).await {
        Ok(place) => marked(Json(json!({"place":place})).into_response(), replayed),
        Err(error) => failure(error).into_response(),
    }
}

async fn clear(
    Extension(Writer(writer)): Extension<Writer>,
    Extension(user): Extension<User>,
    input: AppInput<true, false>,
) -> Response {
    let (Some(writer), Some(receipt)) = (writer, input.receipt) else {
        return unavailable();
    };
    match replayed(weather::clear_once(&writer, &user.id, receipt).await) {
        Ok(replayed) => marked(StatusCode::NO_CONTENT.into_response(), replayed),
        Err(response) => response,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        extract::Request,
    };
    use kamille_platform::request::AppSession;
    use tower::ServiceExt;

    #[tokio::test]
    async fn a_search_needs_text_and_a_change_needs_a_key() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes()
            .with_state(pool)
            .layer(Extension(Writer(None)))
            .layer(Extension(User { id: "sam".into() }))
            .layer(Extension(AppSession::for_tests()))
            .layer(Extension(Arc::new(Limits::default())));
        for (method, path, status, issue) in [
            ("PUT", "place", 422, Some("Idempotency-Key")),
            ("DELETE", "place", 422, Some("Idempotency-Key")),
            ("GET", "places", 422, Some("q")),
            ("GET", "places?q=Os%00lo", 422, Some("q")),
            ("GET", "places?q=a", 200, None),
            // The first one counts.
            ("GET", "places?q=a&q=Os%00lo", 200, None),
            ("GET", "places?q=Os%00lo&q=a", 422, Some("q")),
        ] {
            let request = Request::builder()
                .method(method)
                .uri(format!("/api/v1/settings/weather/{path}"))
                .header("content-type", "application/json")
                .body(Body::from("{}"))
                .unwrap();
            let reply = app.clone().oneshot(request).await.unwrap();
            assert_eq!(reply.status(), status, "{method} {path}");
            let body = to_bytes(reply.into_body(), 4096).await.unwrap();
            let body: Value = serde_json::from_slice(&body).unwrap();
            let found = body.pointer("/error/issues/0/path").and_then(Value::as_str);
            assert_eq!(found, issue, "{method} {path}");
        }
    }

    #[tokio::test]
    async fn the_limit_follows_the_account_and_one_letter_is_free() {
        let limits = Arc::new(Limits::default());
        for _ in 0..30 {
            assert!(limits.hit(Bucket::Places("sam".into())).is_none());
        }
        let user = User { id: "sam".into() };
        for (text, status) in [("o", 200), ("oslo", 429)] {
            let response = search(
                Extension(limits.clone()),
                Extension(user.clone()),
                Query(vec![("q".into(), text.into())]),
            )
            .await;
            assert_eq!(response.status(), status);
        }
    }
}
