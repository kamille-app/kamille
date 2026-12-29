//! Pure gateway decisions and a restricted Todoist recipient lookup. These
//! routes have no writer pool, job queue or provider credentials.
use crate::{database::PREPARE, write_auth::WriteVerifier};
use axum::{
    Json, Router,
    extract::{Query, Request, State},
    http::{StatusCode, Uri},
    middleware::Next,
    response::Response,
    routing::{get, post, put},
};
use chrono::{Datelike, Days, NaiveDate, Weekday};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/integrations/github/available", get(available))
        .route("/api/integrations/strava/webhook/callback", get(verify))
        .route("/api/integrations/strava/webhook/callback", post(event))
        .route("/api/integrations/todoist/webhook", post(todoist))
        .route("/api/internal/summary-emails", post(schedule))
        .route("/api/notifications/summary", post(on_demand))
        .route("/api/notifications/fixture", get(fixture))
        .route("/api/nutrition/food-pictures/own", put(old_photo))
        .route("/api/recipes/{id}/photo", put(old_photo))
        .route("/api/integrations/connect/{provider}", post(unsupported))
        .route("/api/integrations/settings/{provider}", post(unsupported))
}

pub(crate) async fn authorize(
    State(verifier): State<WriteVerifier>,
    request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let (parts, body) = request.into_parts();
    let bytes = axum::body::to_bytes(body, 8192)
        .await
        .map_err(|_| StatusCode::PAYLOAD_TOO_LARGE)?;
    if !verifier.service(&parts, &bytes) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(next.run(Request::from_parts(parts, bytes.into())).await)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Facts {
    pub(crate) facts: String,
}
use crate::github_reads::available;

async fn fixture() -> Json<Value> {
    Json(json!({"status":404,"text":"Not found"}))
}
async fn old_photo() -> Json<Value> {
    Json(
        json!({"status":410,"body":{"error":"Kamille was updated. Reload the page, then add the photo again.","code":"reload"}}),
    )
}
async fn unsupported(uri: Uri) -> Json<Value> {
    let message = if uri.path().starts_with("/api/integrations/connect/") {
        "Connect flow not implemented yet"
    } else {
        "Settings update not implemented yet"
    };
    Json(json!({"status":501,"body":{"message":message}}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Challenge {
    configured: bool,
    token_matches: bool,
}
async fn verify(Query(input): Query<Facts>) -> Result<Json<Value>, StatusCode> {
    let facts: Challenge =
        serde_json::from_str(&input.facts).map_err(|_| StatusCode::BAD_REQUEST)?;
    Ok(Json(
        json!({"action":if !facts.configured {"disabled"} else if facts.token_matches {"echo"} else {"reject"}}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Event {
    subscription: String,
    expected: String,
    object: String,
    aspect: String,
    authorized: Value,
}
async fn event(Json(e): Json<Event>) -> Json<Value> {
    let revoke = e.subscription == e.expected
        && e.object == "athlete"
        && e.aspect == "update"
        && (e.authorized == false || e.authorized == "false");
    Json(json!({"revoke":revoke}))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Todoist {
    digest: String,
}
async fn todoist(
    State(pool): State<PgPool>,
    Json(e): Json<Todoist>,
) -> Result<Json<Value>, StatusCode> {
    if e.digest.len() != 64 || !e.digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let user_id = sqlx::query_scalar::<_, String>(
        "SELECT user_id FROM public.kamille_api_todoist_webhook WHERE external_digest=$1 LIMIT 1",
    )
    .bind(e.digest)
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({"userId":user_id})))
}

const PERIODS: [&str; 3] = ["daily", "weekly", "monthly"];
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Schedule {
    date: NaiveDate,
    hour: u8,
    enabled: [bool; 3],
    through: [Option<NaiveDate>; 3],
}
impl Schedule {
    fn due(&self) -> Option<Vec<Value>> {
        if self.hour > 23 {
            return None;
        }
        let mut result = Vec::new();
        if self.hour < 7 {
            return Some(result);
        }
        let end = self.date.pred_opt()?;
        for (i, cadence) in PERIODS.iter().enumerate() {
            if !self.enabled[i] || self.through[i].is_some_and(|d| d >= end) {
                continue;
            }
            let start = match i {
                0 => end,
                1 if self.date.weekday() == Weekday::Mon => end.checked_sub_days(Days::new(6))?,
                2 if self.date.day() == 1 => end.with_day(1)?,
                _ => continue,
            };
            result.push(json!({"cadence":cadence,"start":start.to_string(),"end":end.to_string()}));
        }
        Some(result)
    }
}
async fn schedule(Json(f): Json<Schedule>) -> Result<Json<Value>, StatusCode> {
    let due = f.due().ok_or(StatusCode::BAD_REQUEST)?;
    Ok(Json(json!({"due":due})))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Demand {
    requested: Option<String>,
    enabled: [bool; 3],
}
async fn on_demand(Json(input): Json<Demand>) -> Result<Json<Value>, StatusCode> {
    let cadence = if let Some(period) = input.requested.as_deref() {
        if !PERIODS.contains(&period) {
            return Err(StatusCode::BAD_REQUEST);
        }
        period
    } else {
        PERIODS[input.enabled.iter().position(|b| *b).unwrap_or(1)]
    };
    Ok(Json(json!({"cadence":cadence})))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn monday_first_and_sent_windows() {
        let mut plan = Schedule {
            date: NaiveDate::from_ymd_opt(2021, 3, 1).unwrap(),
            hour: 6,
            enabled: [true; 3],
            through: [None; 3],
        };
        assert_eq!(plan.due().unwrap().len(), 0);
        plan.hour = 7;
        let due = plan.due().unwrap();
        assert_eq!(due.len(), 3);
        assert_eq!(due[1]["start"], "2021-02-22");
        assert_eq!(due[2]["start"], "2021-02-01");
        plan.through[1] = plan.date.pred_opt();
        assert_eq!(plan.due().unwrap().len(), 2);
    }
}
