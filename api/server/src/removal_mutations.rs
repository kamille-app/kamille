//! Web import and access removal. Targets are bound to signed paths or bodies.
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use uuid::Uuid;

pub(crate) fn checked_reply(kind: &str, id: Uuid, value: Value) -> Option<Response> {
    if value == json!({"code":"not_found"}) {
        return Some((StatusCode::NOT_FOUND, Json(value)).into_response());
    }
    if matches!(kind, "reading" | "watching") && value == json!({"code":"import_running"}) {
        return Some((StatusCode::CONFLICT, Json(value)).into_response());
    }
    let expected = if kind == "muse" {
        let time = value["revokedAt"].as_str()?;
        if time.len() != 24
            || !time.ends_with('Z')
            || chrono::DateTime::parse_from_rfc3339(time).is_err()
        {
            return None;
        }
        json!({"id":id,"revokedAt":time})
    } else {
        json!({"id":id})
    };
    (value == expected).then(|| Json(value).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unexpected_results_never_authorize_fallback() {
        let id = Uuid::nil();
        assert!(checked_reply("oauth", id, json!({"code":"unexecuted"})).is_none());
        assert!(checked_reply("muse", id, json!({"id":id,"revokedAt":"bad"})).is_none());
    }
}
