//! Web episode progress. Catalogue refreshes and resolving the account's
//! default watched-on day happen in Bun, before the signed transaction.
use crate::{database::PREPARE, parse_uuid, write_auth::VerifiedWrite};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::post,
};
use chrono::{DateTime, Datelike, NaiveDate, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/watching/entries/{id}/episodes", post(write))
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Mark {
    title_id: String,
    ended: bool,
    now: String,
    watched: bool,
    watched_on: Option<String>,
    explicit_date: bool,
    through: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    episode_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    season_number: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    episode_number: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expected_version: Option<i32>,
}

fn command(uri: &Uri, body: &[u8]) -> Option<(Uuid, Value)> {
    let id = parse_uuid(
        uri.path()
            .strip_prefix("/api/watching/entries/")?
            .strip_suffix("/episodes")?,
    )?;
    // Decode the original bytes for duplicate fields and strict scalar types.
    let mark: Mark = serde_json::from_slice(body).ok()?;
    let data = serde_json::to_value(&mark).ok()?;
    // watchedOn must be present even for explicit null. Every other
    // optional field is omitted when unused, and arrays are never accepted.
    if data != serde_json::from_slice::<Value>(body).ok()?
        || (!mark.explicit_date && mark.watched_on.is_none())
        || mark.expected_version.is_some_and(|v| v <= 0)
    {
        return None;
    }
    parse_uuid(&mark.title_id)?;
    let now = mark.now.parse::<DateTime<Utc>>().ok()?;
    if now.to_rfc3339_opts(SecondsFormat::Millis, true) != mark.now {
        return None;
    }
    if let Some(day) = mark.watched_on {
        let date = day.parse::<NaiveDate>().ok()?;
        if date.year() < 100 || date.to_string() != day {
            return None;
        }
    }
    match (
        mark.episode_id,
        mark.season_number,
        mark.episode_number,
        mark.through,
    ) {
        (Some(raw), None, None, false) => {
            parse_uuid(&raw)?;
        }
        (None, Some(0..=1000), None, false) | (None, Some(0..=1000), Some(1..=10000), _) => {}
        _ => return None,
    }
    Some((id, data))
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "private episode write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

fn checked_status(id: Uuid, data: &Value, reply: &Value) -> Option<StatusCode> {
    match reply.get("code").and_then(Value::as_str) {
        None if reply == &json!({"id":id}) && data["expectedVersion"] != i32::MAX => {
            Some(StatusCode::OK)
        }
        Some(code) if reply == &json!({"code":code}) => match code {
            "not_found" | "episode_missing" => Some(StatusCode::NOT_FOUND),
            "not_aired" => Some(StatusCode::BAD_REQUEST),
            "version_conflict" if data.get("expectedVersion").is_some() => {
                Some(StatusCode::CONFLICT)
            }
            _ => None,
        },
        _ => None,
    }
}

async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some((id, data)) = command(&uri, &body) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_mark_episodes($1,$2,$3,$4)")
            .bind(verified.user_id)
            .bind(verified.operation_id)
            .bind(id)
            .bind(&data)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await;
    let reply = match result {
        Ok(value) => value,
        Err(error) => {
            let code = error.as_database_error().and_then(|e| e.code());
            return failure(code.as_deref());
        }
    };
    let Some(status) = checked_status(id, &data, &reply) else {
        return failure(None);
    };
    if tx.commit().await.is_err() {
        return failure(None);
    }
    (status, Json(reply)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "ae2166cd-2ed3-44d7-bbe6-a5bf4f238bf7";
    fn payload(fields: Value) -> Value {
        let mut body = json!({"titleId":ID,"ended":true,"now":"2026-02-12T14:03:11.987Z",
           "watched":true,"watchedOn":"2024-02-29","explicitDate":false,"through":false});
        body.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        body
    }

    #[test]
    fn validates_each_selector_and_the_distinct_dates() {
        let uri = format!("/api/watching/entries/{ID}/episodes")
            .parse()
            .unwrap();
        let valid =
            |fields| command(&uri, &serde_json::to_vec(&payload(fields)).unwrap()).is_some();
        for fields in [
            json!({"episodeId":ID}),
            json!({"seasonNumber":0}),
            json!({"seasonNumber":1000,"episodeNumber":10000}),
            json!({"seasonNumber":1,"episodeNumber":1,"through":true,"watchedOn":null,"explicitDate":true}),
        ] {
            assert!(valid(fields));
        }
        for fields in [
            json!({}),
            json!({"episodeId":ID,"seasonNumber":1}),
            json!({"seasonNumber":1,"through":true}),
            json!({"episodeNumber":1}),
            json!({"seasonNumber":1001}),
            json!({"seasonNumber":0,"episodeNumber":0}),
            json!({"seasonNumber":1,"userId":"other"}),
            json!({"episodeId":"invalid"}),
            json!({"episodeId":ID,"watchedOn":null}),
            json!({"episodeId":ID,"watchedOn":"2023-02-29"}),
            json!({"seasonNumber":1,"expectedVersion":null}),
            json!({"seasonNumber":1,"expectedVersion":0}),
            json!({"seasonNumber":1,"now":"2026-02-12"}),
        ] {
            assert!(!valid(fields));
        }
        let body =
            payload(json!({"seasonNumber":1}))
                .to_string()
                .replacen('{', r#"{"watched":false,"#, 1);
        assert!(command(&uri, body.as_bytes()).is_none());
    }

    #[test]
    fn binds_receipts_to_entry_and_version() {
        let id = parse_uuid(ID).unwrap();
        let conflict = json!({"code":"version_conflict"});
        assert_eq!(
            checked_status(id, &json!({"expectedVersion":1}), &conflict),
            Some(StatusCode::CONFLICT)
        );
        assert_eq!(checked_status(id, &json!({}), &conflict), None);
        for reply in [
            json!({"id":Uuid::nil()}),
            json!({"id":id,"tokens":[]}),
            json!({"code":"not_aired","extra":true}),
        ] {
            assert_eq!(checked_status(id, &json!({}), &reply), None);
        }
    }
}
