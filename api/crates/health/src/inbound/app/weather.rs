//! The place for the weather, in the app. A change has a key and runs as one statement.
use crate::inbound::places;
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::{HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, put},
};
use kamille_platform::{
    contract::{Contract, Repeat},
    database::scalar,
    input::{AppInput, app_zone, invalid},
    limits::{Bucket, Limits},
    reply::ApiError,
    request::Writer,
};
use kamille_shared::{auth::User, pagination::param, text::js_trim};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, postgres::PgArguments, query::QueryScalar};
use std::sync::Arc;
use uuid::Uuid;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/settings/weather/place", put(save).delete(clear))
        .route("/api/v1/settings/weather/places", get(search))
}

fn unavailable() -> Response {
    Contract::App.error(StatusCode::SERVICE_UNAVAILABLE)
}

fn replay(mut response: Response, replayed: bool) -> Response {
    if replayed && response.status().is_success() {
        response
            .headers_mut()
            .insert("idempotency-replayed", HeaderValue::from_static("true"));
    }
    response
}

fn receipt(value: &Value, status: u16) -> Option<bool> {
    let replayed = value["replayed"].as_bool()?;
    (*value == json!({"status":status,"result":null,"replayed":replayed})).then_some(replayed)
}

/// Checks the receipt before the change is committed.
async fn commit(
    pool: &PgPool,
    query: QueryScalar<'_, Postgres, Value, PgArguments>,
    status: u16,
) -> Result<bool, Response> {
    let failed = |e| ApiError::mobile(e).into_response();
    let mut tx = pool.begin().await.map_err(failed)?;
    let value = query.fetch_one(&mut *tx).await.map_err(|e| {
        if e.as_database_error().and_then(|db| db.code()).as_deref() != Some("K0002") {
            return failed(e);
        }
        (
            StatusCode::CONFLICT,
            Json(json!({"error":{
                "code":"idempotency_key_reused",
                "message":"This Idempotency-Key belongs to another request.",
            }})),
        )
            .into_response()
    })?;
    let replayed = receipt(&value, status)
        .ok_or_else(|| Contract::App.error(StatusCode::INTERNAL_SERVER_ERROR))?;
    tx.commit().await.map_err(failed)?;
    Ok(replayed)
}

async fn search(
    Extension(limits): Extension<Arc<Limits>>,
    Extension(user): Extension<User>,
    query: Query<Vec<(String, String)>>,
) -> Response {
    let Some(q) = param(&query, "q").filter(|s| !s.contains('\0')) else {
        return invalid(true, "q", "q is needed");
    };
    if js_trim(q).encode_utf16().count() >= 2
        && let Some(wait) = limits.hit(Bucket::Places(user.id))
    {
        return Contract::App.limited(wait);
    }
    places::mobile_places(query).await
}

async fn save(
    State(reader): State<PgPool>,
    Extension(Writer(writer)): Extension<Writer>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
    input: AppInput<true, true>,
) -> Response {
    let (Some(writer), Some((key, hash))) = (writer, input.receipt) else {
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
    let coord = |field: &str, max: f64| {
        input
            .fields
            .get(field)
            .and_then(Value::as_f64)
            .filter(|n| n.abs() <= max)
            .map(|n| (n * 10.0 + 0.5).floor() as i32)
    };
    let Some(lat) = coord("latitude", 90.0) else {
        return invalid(true, "latitude", "Expected a latitude from -90 to 90.");
    };
    let Some(lon) = coord("longitude", 180.0) else {
        return invalid(true, "longitude", "Expected a longitude from -180 to 180.");
    };
    let zone = match app_zone(&reader, &user.id, &params).await {
        Ok(z) => z,
        Err(r) => return Contract::App.repeat(r, Repeat::Safe),
    };
    let query=scalar("SELECT public.kamille_api_save_weather_place($1,$2,(statement_timestamp() AT TIME ZONE $3)::date,$4,$5,$6,$7,$8)")
        .bind(&user.id).bind(Uuid::new_v4()).bind(zone).bind(name).bind(lat).bind(lon).bind(key).bind(hash);
    let replayed = match commit(&writer, query, 200).await {
        Ok(r) => r,
        Err(r) => return Contract::App.repeat(r, Repeat::Safe),
    };
    let row=scalar::<Value>("SELECT jsonb_build_object('name',name,'since',effective_from) FROM public.weather_locations WHERE user_id=$1 ORDER BY effective_from DESC LIMIT 1")
        .bind(&user.id).fetch_optional(&reader).await;
    match row {
        Ok(place) => replay(Json(json!({"place":place})).into_response(), replayed),
        Err(e) => ApiError::mobile(e).repeat(Repeat::Safe).into_response(),
    }
}

async fn clear(
    Extension(Writer(writer)): Extension<Writer>,
    Extension(user): Extension<User>,
    input: AppInput<true, false>,
) -> Response {
    let (Some(writer), Some((key, hash))) = (writer, input.receipt) else {
        return unavailable();
    };
    let query = scalar("SELECT public.kamille_api_clear_weather($1,$2,$3,$4)")
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .bind(key)
        .bind(hash);
    match commit(&writer, query, 204).await {
        Ok(replayed) => replay(StatusCode::NO_CONTENT.into_response(), replayed),
        Err(response) => Contract::App.repeat(response, Repeat::Safe),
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
            ("GET", "places?q=a", 200, None),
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

    #[test]
    fn checks_receipt_and_marks_successful_replays_only() {
        let value = json!({"status":204,"result":null,"replayed":true});
        assert_eq!(receipt(&value, 204), Some(true));
        assert_eq!(receipt(&value, 200), None);
        let other = json!({"status":204,"result":{"id":"x"},"replayed":true});
        assert_eq!(receipt(&other, 204), None);
        for (status, repeated, expected) in
            [(204, true, true), (200, false, false), (503, true, false)]
        {
            let response = StatusCode::from_u16(status).unwrap().into_response();
            let marked = replay(response, repeated);
            assert_eq!(
                marked.headers().contains_key("idempotency-replayed"),
                expected
            );
        }
    }
}
