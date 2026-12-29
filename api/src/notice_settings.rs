//! Website only. Bun supplies the account from the verified session and
//! owns first-use inserts and comparisons against a stored mailbox digest.
use axum::{
    Extension, Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{ApiError, User};

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/settings/notifications", get(settings))
}

async fn settings(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    // A string address (including a stale one) needs the verified email.
    // Filter in Postgres so the digest never enters the private service.
    let row = sqlx::query_scalar::<_, Value>(
        "SELECT CASE WHEN jsonb_typeof(preferences -> 'notifications') = 'object'
                     THEN (preferences -> 'notifications') - 'summaryTrouble'
                     ELSE '{}'::jsonb END
           FROM public.user_preferences
          WHERE user_id = $1
            AND jsonb_typeof(preferences #> '{notifications,summaryTrouble,address}')
                IS DISTINCT FROM 'string'",
    )
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to fetch notification preferences"))?;

    Ok(match row {
        Some(value) => Json(preferences(&value)).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

pub(crate) fn preferences(stored: &Value) -> Value {
    let email = |key: &str| stored[key] != false;
    let bell = |key: &str| stored["inApp"][key] != false;
    // Even a null or malformed summaries field supersedes the legacy select.
    let enabled = |period: &str| match stored.get("summaries") {
        Some(flags) => flags[period] == true,
        None => stored["summary"] == period,
    };
    let daily = enabled("daily");
    let weekly = enabled("weekly");
    let monthly = enabled("monthly");
    let summary = match (daily, weekly, monthly) {
        (true, false, false) => "daily",
        (false, true, false) => "weekly",
        (false, false, true) => "monthly",
        _ => "off",
    };
    json!({
        "follows": email("follows"),
        "likes": email("likes"),
        "comments": email("comments"),
        "syncFailures": email("syncFailures"),
        "checkInReady": email("checkInReady"),
        "inApp": {
            "follows": bell("follows"),
            "likes": bell("likes"),
            "comments": bell("comments"),
            "syncFailures": bell("syncFailures"),
            "followRequests": bell("followRequests"),
            "reconnectNeeded": bell("reconnectNeeded"),
            "importFinished": bell("importFinished"),
            "checkInReady": bell("checkInReady"),
        },
        "summary": summary,
        "summaries": { "daily": daily, "weekly": weekly, "monthly": monthly },
        "summaryTrouble": null,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_false_opts_out_and_only_public_switches_are_returned() {
        let result = preferences(&json!({
            "likes": false, "comments": "false", "syncFailures": 0,
            "account": {}, "summarySentThrough": "2026-01-01",
            "inApp": {"comments":false, "followRequests":false, "moderation":false}
        }));
        assert_eq!(
            result,
            json!({
                "follows":true, "likes":false, "comments":true, "syncFailures":true,
                "checkInReady":true, "summary":"off", "summaryTrouble":null,
                "summaries":{"daily":false, "weekly":false, "monthly":false},
                "inApp":{
                    "follows":true, "likes":true, "comments":false, "syncFailures":true,
                    "followRequests":false, "reconnectNeeded":true, "importFinished":true,
                    "checkInReady":true
                }
            })
        );
    }

    #[test]
    fn summaries_override_legacy_even_when_malformed_or_multiple() {
        let legacy = preferences(&json!({"summary":"weekly"}));
        assert_eq!(legacy["summary"], "weekly");
        assert_eq!(legacy["summaries"]["weekly"], true);
        for flags in [
            json!(null),
            json!([]),
            json!({"daily":"true"}),
            json!({"weekly":false}),
        ] {
            assert_eq!(
                preferences(&json!({"summary":"weekly", "summaries":flags})),
                preferences(&json!({}))
            );
        }
        let multiple = preferences(&json!({"summaries":{"daily":true,"monthly":true}}));
        assert_eq!(multiple["summary"], "off");
        assert_eq!(
            multiple["summaries"],
            json!({"daily":true, "weekly":false, "monthly":true})
        );
    }
}
