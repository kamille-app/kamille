//! Dashboard initialization uses only the session's own projected account.
use super::contract;
use crate::{User, database::PREPARE, pagination::param};
use axum::{
    Extension, Json,
    extract::Request,
    extract::{Query, State},
    http::{HeaderValue, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use sqlx::PgPool;

#[derive(Clone)]
pub(super) struct Account(pub Value);

pub(super) async fn guard(request: Request, next: Next) -> Response {
    let h = request.headers();
    let web = kamille_api::origin::public();
    let sibling = web != kamille_api::origin::api() && super::browser::allowed(h, web);
    let forbidden = h.get_all("sec-fetch-site").iter().count() > 1
        || h.get("sec-fetch-site")
            .is_some_and(|v| v != "same-origin" && !sibling)
        || h.get_all(header::ORIGIN).iter().count() > 1
        || h.get(header::ORIGIN).is_some_and(|v| {
            !v.to_str()
                .is_ok_and(|v| kamille_api::origin::accepts(kamille_api::origin::public(), v))
        });
    let mut response = if forbidden {
        (StatusCode::FORBIDDEN, Json(json!({"error":"Forbidden"}))).into_response()
    } else {
        let r = next.run(request).await;
        match r.status() {
            StatusCode::UNAUTHORIZED => (r.status(), Json(json!({"user":null}))).into_response(),
            // A busy database says that itself. The page then keeps the account it shows.
            StatusCode::SERVICE_UNAVAILABLE if contract::busy(&r).is_none() => {
                (r.status(), Json(json!({"error":"Session unavailable"}))).into_response()
            }
            _ => r,
        }
    };
    response.headers_mut().insert(
        "cross-origin-resource-policy",
        HeaderValue::from_static("same-origin"),
    );
    response
        .headers_mut()
        .insert(header::VARY, HeaderValue::from_static("Cookie"));
    response
}

pub(super) async fn get(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(Account(mut account)): Extension<Account>,
    Query(params): Query<Vec<(String, String)>>,
) -> Response {
    let Some(fields) = account.as_object_mut() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    fields.retain(|k, _| {
        matches!(
            k.as_str(),
            "id" | "name"
                | "email"
                | "firstName"
                | "lastName"
                | "username"
                | "image"
                | "accountType"
        )
    });
    let providers = kamille_connections::available(&pool, &user.id).await;
    let mut result = json!({"user":account,"availableProviders":providers});
    if param(&params, "timeZone") != Some("0") {
        match sqlx::query_scalar::<_, String>(
            "SELECT preferences->>'timezone' FROM public.user_preferences
            WHERE user_id=$1 AND jsonb_typeof(preferences->'timezone')='string'",
        )
        .bind(&user.id)
        .persistent(*PREPARE)
        .fetch_optional(&pool)
        .await
        {
            Ok(zone) => result["storedTimeZone"] = json!(zone),
            Err(_) => tracing::warn!("Failed to load stored time zone"),
        }
    }
    Json(result).into_response()
}
