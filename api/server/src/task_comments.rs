//! Todoist's own goal settings. The caller sends them to Todoist, so this
//! only checks the values and claims the operation for the connected account.
use crate::{database::PREPARE, parse_uuid, write_auth::VerifiedWrite};
use axum::{
    Extension, Json,
    body::Bytes,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) fn goals(body: &[u8]) -> Option<Value> {
    let fields = serde_json::from_slice::<serde_json::Map<String, Value>>(body).ok()?;
    let mut args = json!({});
    for (name, value) in fields {
        match name.as_str() {
            "dailyGoal" if value.as_u64()? <= 1000 => args["daily_goal"] = value,
            "weeklyGoal" if value.as_u64()? <= 10000 => args["weekly_goal"] = value,
            "vacationMode" => args["vacation_mode"] = json!(u8::from(value.as_bool()?)),
            "karmaDisabled" => args["karma_disabled"] = json!(u8::from(value.as_bool()?)),
            "daysOff" => {
                let mut days = Vec::<u8>::deserialize(value).ok()?;
                if days.len() > 7 || days.iter().any(|d| !(1..=7).contains(d)) {
                    return None;
                }
                days.sort_unstable();
                days.dedup();
                args["ignore_days"] = json!(days);
            }
            _ => return None,
        }
    }
    Some(args)
}

fn error(status: StatusCode, code: &str) -> Response {
    (status, Json(json!({"code":code}))).into_response()
}

fn receipt(args: &Value, result: Value) -> Option<Response> {
    if result.as_object()?.len() != 1 {
        return None;
    }
    if let Some(code) = result.get("code") {
        return (code == "not_connected").then(|| error(StatusCode::CONFLICT, "not_connected"));
    }
    let account = parse_uuid(result["accountId"].as_str()?)?;
    if args.as_object()?.is_empty() {
        return Some(error(StatusCode::BAD_REQUEST, "empty"));
    }
    Some(Json(json!({"accountId":account,"args":args})).into_response())
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(v): Extension<VerifiedWrite>,
    body: Bytes,
) -> Response {
    let Some(args) = goals(&body) else {
        return error(StatusCode::BAD_REQUEST, "bad_request");
    };
    let failed = || error(StatusCode::INTERNAL_SERVER_ERROR, "internal_error");
    let Ok(mut tx) = pool.begin().await else {
        return failed();
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_task_comments($1,$2,$3,$4,$5,$6)",
    )
    .bind(v.user_id)
    .bind(v.operation_id)
    .bind("karma")
    .bind(None::<Uuid>)
    .bind(None::<Uuid>)
    .bind(json!({"phase":"admit"}))
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;
    let reply = match result {
        Ok(value) => receipt(&args, value),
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
    fn prepares_only_supplied_goal_settings() {
        assert_eq!(
            goals(
                br#"{"daysOff":[7,1,7],"dailyGoal":0,"karmaDisabled":false,"vacationMode":true}"#
            ),
            Some(json!({"ignore_days":[1,7],"daily_goal":0,"karma_disabled":0,"vacation_mode":1}))
        );
        for body in [
            r#"{"daysOff":[0]}"#,
            r#"{"weeklyGoal":10001}"#,
            r#"{"userId":"other"}"#,
        ] {
            assert!(goals(body.as_bytes()).is_none());
        }
    }
}
