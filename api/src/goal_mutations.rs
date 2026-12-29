//! The web gateway resolves the viewer's Monday. Keep provider writes and
//! rendering the resulting goal history in Bun.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{patch, post},
};
use chrono::{Datelike, NaiveDate, Weekday};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{database::PREPARE, parse_uuid, write_auth::VerifiedWrite};

const WEEKLY: &str = "/api/weekly-goals";
const COUNTER: &str = "/api/training-week";

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/weekly-goals", patch(write))
        .route("/api/training-week", post(write))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Weekly {
    monday: String,
    data: Change,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Change {
    Target { goal: String, target: u8 },
    Toggle { goal: String, on: bool },
    Pause { week: String, paused: bool },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Counter {
    data: Entry,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Entry {
    action: String,
    request_id: String,
}

enum Command {
    Weekly(NaiveDate, Value),
    Counter(Entry),
}

fn command(path: &str, body: &[u8]) -> Option<Command> {
    // Struct deserialization rejects duplicate keys but can accept arrays.
    serde_json::from_slice::<Value>(body)
        .ok()?
        .get("data")?
        .as_object()?;
    match path {
        WEEKLY => {
            let Weekly { monday, data } = serde_json::from_slice(body).ok()?;
            let date = monday.parse::<NaiveDate>().ok()?;
            if date.weekday() != Weekday::Mon
                || monday != date.to_string()
                || !(1900..=2100).contains(&date.year())
            {
                return None;
            }
            let change = match data {
                Change::Target { goal, target }
                    if matches!(goal.as_str(), "food" | "workouts")
                        && (1..=7).contains(&target) =>
                {
                    json!({"goal":goal,"target":target})
                }
                Change::Toggle { goal, on }
                    if matches!(goal.as_str(), "food" | "workouts" | "tasks") =>
                {
                    json!({"goal":goal,"on":on})
                }
                Change::Pause { week, paused }
                    if week == monday || week == (date - chrono::Days::new(7)).to_string() =>
                {
                    json!({"week":week,"paused":paused})
                }
                _ => return None,
            };
            Some(Command::Weekly(date, change))
        }
        COUNTER => {
            let Counter { data } = serde_json::from_slice(body).ok()?;
            // Preserve spelling. The existing client request key is case sensitive.
            parse_uuid(&data.request_id)?;
            matches!(data.action.as_str(), "log" | "undo").then_some(Command::Counter(data))
        }
        _ => None,
    }
}

fn failure(state: Option<&str>) -> Response {
    let (status, code) = match state {
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        _ => {
            tracing::error!(
                sql_state = state.unwrap_or("unavailable"),
                "dashboard write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":code}))).into_response()
}

fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    let status = match cmd {
        _ if value == json!({"success":true}) => StatusCode::OK,
        Command::Weekly(..) if value == json!({"code":"unexecuted"}) => {
            return Some(
                (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response(),
            );
        }
        Command::Counter(_) if value == json!({"code":"not_found"}) => StatusCode::NOT_FOUND,
        Command::Counter(entry)
            if entry.action == "undo" && value == json!({"code":"conflict"}) =>
        {
            StatusCode::CONFLICT
        }
        _ => return None,
    };
    Some((status, Json(value)).into_response())
}

async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if headers.contains_key("x-kamille-write") {
        return failure(Some("22023"));
    }
    let Some(cmd) = command(uri.path(), &body) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let query = match &cmd {
        Command::Weekly(monday, change) => sqlx::query_scalar::<_, Value>(
            "SELECT public.kamille_api_write_weekly_goal($1, $2, $3, $4)",
        )
        .bind(&verified.user_id)
        .bind(verified.operation_id)
        .bind(monday)
        .bind(change),
        Command::Counter(entry) => sqlx::query_scalar::<_, Value>(
            "SELECT public.kamille_api_write_dashboard_counter($1, $2, $3, $4)",
        )
        .bind(&verified.user_id)
        .bind(verified.operation_id)
        .bind(&entry.action)
        .bind(&entry.request_id),
    };
    let result = query.persistent(*PREPARE).fetch_one(&mut *tx).await;
    let reply = match result {
        Ok(value) => checked_reply(&cmd, value),
        Err(error) => {
            let code = error.as_database_error().and_then(|e| e.code());
            if tx.rollback().await.is_err() {
                return failure(None);
            }
            return failure(code.as_deref());
        }
    };
    let Some(reply) = reply else {
        let _ = tx.rollback().await;
        return failure(None);
    };
    // Even a legacy preference handoff must retain its replay claim.
    if tx.commit().await.is_err() {
        return failure(None);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONDAY: &str = "2026-03-02";
    const ID: &str = "F2303C03-B110-4D37-A8B2-78E8C683FE44";

    fn weekly(data: Value) -> Option<Command> {
        command(
            WEEKLY,
            json!({"monday":MONDAY,"data":data}).to_string().as_bytes(),
        )
    }

    #[test]
    fn changes_are_single_and_week_bounded() {
        for data in [
            json!({"goal":"food","target":1}),
            json!({"goal":"workouts","target":7}),
            json!({"goal":"tasks","on":false}),
            json!({"week":"2026-02-23","paused":true}),
            json!({"week":MONDAY,"paused":false}),
        ] {
            let Some(Command::Weekly(_, change)) = weekly(data.clone()) else {
                panic!()
            };
            assert_eq!(change, data);
        }
        for invalid in [
            json!({"goal":"tasks","target":5}),
            json!({"goal":"food","target":8}),
            json!({"goal":"workouts","target":0}),
            json!({"goal":"food","target":2,"on":true}),
            json!({"goal":"food","on":null}),
            json!({"goal":"sleep","on":true}),
            json!({"week":"2026-02-24","paused":true}),
            json!(["food", 3]),
        ] {
            assert!(weekly(invalid).is_none());
        }
        for invalid in [
            r#"{"monday":"2026-03-02","data":{"goal":"food","on":true,"on":false}}"#,
            r#"{"monday":"2026-03-03","data":{"goal":"food","on":true}}"#,
            r#"{"monday":"2026-03-02","data":{"goal":"food","on":true},"key":null}"#,
        ] {
            assert!(command(WEEKLY, invalid.as_bytes()).is_none());
        }
    }

    #[test]
    fn counter_never_hands_off_or_returns_private_fields() {
        let raw = json!({"data":{"action":"undo","requestId":ID}}).to_string();
        let cmd = command(COUNTER, raw.as_bytes()).unwrap();
        assert!(matches!(&cmd,Command::Counter(e) if e.request_id == ID));
        assert!(command(WEEKLY, raw.as_bytes()).is_none());
        for bad in [
            json!({"data":{"action":"log","requestId":"invalid"}}),
            json!({"data":{"action":"edit","requestId":ID}}),
            json!({"data":{"action":"log","requestId":ID,"userId":"other"}}),
            json!({"data":["log",ID]}),
            json!({"data":{"action":"undo","requestId":ID},"hash":null}),
        ] {
            assert!(command(COUNTER, bad.to_string().as_bytes()).is_none());
        }
        assert!(checked_reply(&cmd, json!({"code":"unexecuted"})).is_none());
        assert!(checked_reply(&cmd, json!({"success":true,"id":ID})).is_none());
        assert_eq!(
            checked_reply(&cmd, json!({"code":"conflict"}))
                .unwrap()
                .status(),
            StatusCode::CONFLICT
        );
        let goal = weekly(json!({"goal":"tasks","on":true})).unwrap();
        assert!(checked_reply(&goal, json!({"code":"unexecuted","extra":null})).is_none());
        let handoff = checked_reply(&goal, json!({"code":"unexecuted"})).unwrap();
        assert_eq!(handoff.status(), StatusCode::NO_CONTENT);
        assert_eq!(handoff.headers()["x-kamille-write"], "unexecuted");
        assert_eq!(failure(Some("K0001")).status(), StatusCode::CONFLICT);
    }
}
