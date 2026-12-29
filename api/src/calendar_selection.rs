//! Change the calendar selection under the same account lock as sync. Only
//! a committed, checked receipt can ask the gateway to start a provider run.
use crate::{calendar_reads::Choice, database::PREPARE, parse_uuid, write_auth::VerifiedWrite};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::put,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashSet;

pub(crate) const LIMIT: usize = 40960;
pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/integrations/google-calendar/calendars", put(select))
        .layer(DefaultBodyLimit::max(LIMIT))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Input {
    calendar_ids: Vec<String>,
}
pub(crate) fn selection(body: &[u8]) -> Option<Vec<String>> {
    let Input { calendar_ids } = serde_json::from_slice(body).ok()?;
    (calendar_ids.len() <= 1000 && calendar_ids.iter().all(|s| parse_uuid(s).is_some()))
        .then_some(calendar_ids)
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Receipt {
    choices: Vec<Choice>,
    needs_sync: bool,
}
fn error(status: StatusCode, code: &str) -> Response {
    (status, Json(json!({"code":code}))).into_response()
}
fn response(ids: &[String], value: Value) -> Option<Response> {
    if let Some(code) = value.get("code").and_then(Value::as_str) {
        if value != json!({"code":code}) {
            return None;
        }
        let status = match code {
            "hidden" | "disconnected" => StatusCode::NOT_FOUND,
            "unknown_calendar" => StatusCode::BAD_REQUEST,
            _ => return None,
        };
        return Some(error(status, code));
    }
    let receipt: Receipt = serde_json::from_value(value).ok()?;
    let mut seen = HashSet::new();
    let mut remaining: HashSet<_> = ids.iter().cloned().collect();
    for choice in &receipt.choices {
        if !seen.insert(choice.id) || choice.selected != remaining.remove(&choice.id.to_string()) {
            return None;
        }
    }
    if !remaining.is_empty() || (receipt.needs_sync && ids.is_empty()) {
        return None;
    }
    Some(Json(receipt).into_response())
}
async fn select(
    State(pool): State<PgPool>,
    Extension(user): Extension<VerifiedWrite>,
    body: Bytes,
) -> Response {
    let Some(ids) = selection(&body) else {
        return error(StatusCode::BAD_REQUEST, "bad_request");
    };
    let failed = || error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error");
    let Ok(mut tx) = pool.begin().await else {
        return failed();
    };
    let result =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_select_calendars($1,$2,$3)")
            .bind(user.user_id)
            .bind(user.operation_id)
            .bind(&ids)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await;
    let reply = match result {
        Ok(value) => response(&ids, value),
        Err(e) if e.as_database_error().and_then(|e| e.code()).as_deref() == Some("K0001") => {
            return error(StatusCode::CONFLICT, "replay");
        }
        Err(_) => None,
    };
    let Some(reply) = reply else { return failed() };
    if tx.commit().await.is_err() {
        return failed();
    }
    reply
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_only_the_requested_selection() {
        let id = "a0689a67-fc81-4dbc-950b-91a69d8c2ab2";
        let input = json!({"calendarIds":[id,id]});
        let ids = selection(input.to_string().as_bytes()).unwrap();
        let value = json!({"choices":[{"id":id,"primary":false,"selected":true}],"needsSync":true});
        assert!(response(&ids, value.clone()).is_some());
        assert!(response(&[], value).is_none());
        assert!(selection(json!({"calendarIds":vec![id;1001]}).to_string().as_bytes()).is_none());
        assert!(selection(br#"{"calendarIds":[],"userId":"other"}"#).is_none());
        assert!(response(&[], json!({"code":"disconnected","name":"secret"})).is_none());
    }
}
