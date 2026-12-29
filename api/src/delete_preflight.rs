//! Re-check the current proof requirement and admin protection before
//! starting provider disconnects. The gateway retains password verification,
//! revocation, file cleanup and the erasure transaction.
use crate::{database::PREPARE, write_auth::VerifiedWrite};
use axum::{Extension, Json, Router, extract::State, http::StatusCode, routing::post};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/account/delete", post(preflight))
        .route("/api/v1/settings/account-deletion", post(preflight))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, tag = "proof", rename_all = "snake_case")]
enum Proof {
    Password,
    Recent { until: i64 },
}

async fn preflight(
    State(pool): State<PgPool>,
    Extension(actor): Extension<VerifiedWrite>,
    Json(proof): Json<Proof>,
) -> Result<Json<Value>, StatusCode> {
    let row = sqlx::query_as::<_, (Option<bool>, bool)>(
        "SELECT has_password,last_admin FROM public.kamille_api_deletion_status WHERE user_id=$1",
    )
    .bind(actor.user_id)
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let result = match (row, proof) {
        (None, _) => "not_found",
        (Some((Some(false), _)), Proof::Recent { until })
            if until <= Utc::now().timestamp_millis() =>
        {
            "reauth_required"
        }
        (Some((Some(false), admin)), Proof::Recent { .. })
        | (Some((Some(true), admin)), Proof::Password) => {
            if admin {
                "last_admin"
            } else {
                "allow"
            }
        }
        _ => "reauth_required",
    };
    Ok(Json(json!({"result":result})))
}
