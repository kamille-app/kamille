//! Bun checks the browser origin and session and adds the allowed account
//! fields. The private response contains only the optional preference read.
use axum::{
    Extension, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::json;
use sqlx::PgPool;

use crate::{ApiError, User, database::PREPARE, pagination::param};

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/dashboard/bootstrap", get(bootstrap))
}

async fn bootstrap(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    // A refresh needs only the session Bun already has.
    if param(&params, "timeZone") == Some("0") {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }

    // Match timeZoneFromStored exactly. Keep strings as written and never
    // turn a number, boolean or object into a zone via the ->> operator.
    let zone = sqlx::query_scalar::<_, String>(
        "SELECT preferences ->> 'timezone'
           FROM public.user_preferences
          WHERE user_id = $1 AND jsonb_typeof(preferences -> 'timezone') = 'string'",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to load stored time zone"))?;

    Ok(crate::web_json(json!({ "storedTimeZone": zone })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    #[tokio::test]
    async fn refresh_defers_before_reading_preferences_and_uses_the_first_value() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes()
            .with_state(pool)
            .layer(Extension(User { id: "owner".into() }));
        for query in ["timeZone=0", "timeZone=%30&timeZone=1"] {
            let request = Request::get(format!("/api/dashboard/bootstrap?{query}"))
                .body(Body::empty())
                .unwrap();
            let reply = app.clone().oneshot(request).await.unwrap();
            assert_eq!(reply.status(), StatusCode::NO_CONTENT);
        }

        // A failed read must trigger local fallback, never an unset zone.
        let request = Request::get("/api/dashboard/bootstrap?timeZone=1&timeZone=0")
            .body(Body::empty())
            .unwrap();
        let reply = app.oneshot(request).await.unwrap();
        assert_eq!(reply.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }
}
