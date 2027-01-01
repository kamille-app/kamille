//! The app's new diary entries, which carry an idempotency key. One SQL
//! function claims the operation, checks the key and runs the website's own
//! writer.
use axum::{
    Extension, Json,
    body::Bytes,
    extract::State,
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    database::{BUSY, PREPARE, state},
    diary_mutations::valid_field,
    mobile_key, parse_uuid,
    write_auth::VerifiedWrite,
};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    data: T,
    key: String,
    hash: String,
}

/// `watchedOn` and `review` are always sent, also as null, so that a day is
/// never lost by accident. The other optional fields are left out when unused.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Log {
    id: String,
    title_id: String,
    watched_on: Option<String>,
    review: Option<String>,
    tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rating: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rewatch: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    liked: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    season_number: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expected_version: Option<i32>,
}

struct Command {
    action: &'static str,
    id: Uuid,
    data: Value,
    key: Uuid,
    hash: String,
}

/// Rejects repeated fields, positional records, a nullable field that was
/// left out and an optional one sent as null: none of them survives the
/// round trip unchanged.
fn decode<T: DeserializeOwned + Serialize>(body: &[u8]) -> Option<(T, Value, Uuid, String)> {
    let sent: Envelope<T> = serde_json::from_slice(body).ok()?;
    let data = serde_json::to_value(&sent).ok()?;
    if data != serde_json::from_slice::<Value>(body).ok()? {
        return None;
    }
    let key = mobile_key(&sent.key, &sent.hash)?;
    Some((sent.data, data["data"].clone(), key, sent.hash))
}

fn version(value: Option<i32>) -> bool {
    matches!(value, None | Some(1..))
}

fn command(method: &Method, uri: &Uri, body: &[u8]) -> Option<Command> {
    if method != Method::POST || uri.path() != "/api/v1/watching/diary" {
        return None;
    }
    let (log, mut data, key, hash) = decode::<Log>(body)?;
    let fields = data.as_object_mut()?;
    fields.remove("titleId");
    if parse_uuid(&log.id)?.get_version_num() != 4
        || !version(log.expected_version)
        || !matches!(log.season_number, None | Some(0..=1000))
        || !["watchedOn", "review", "tags", "rating"]
            .iter()
            .all(|name| fields.get(*name).is_none_or(|v| valid_field(name, v)))
    {
        return None;
    }
    Some(Command {
        action: "log",
        id: parse_uuid(&log.title_id)?,
        data,
        key,
        hash,
    })
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some(BUSY) => (StatusCode::SERVICE_UNAVAILABLE, BUSY),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "mobile watching write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

/// Only a receipt or a refusal that belongs to this very command may commit.
fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    if let Some(code) = value.get("code").and_then(Value::as_str) {
        if value != json!({"code":code}) {
            return None;
        }
        let has_version = cmd.data.get("expectedVersion").is_some();
        let status = match code {
            "unexecuted" => {
                return Some(
                    (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response(),
                );
            }
            "idempotency_key_reused" | "id_taken" => StatusCode::CONFLICT,
            "not_found" => StatusCode::NOT_FOUND,
            "not_added" | "version_conflict" if has_version => StatusCode::CONFLICT,
            _ => return None,
        };
        return Some((status, Json(value)).into_response());
    }
    let replayed = value["replayed"].as_bool()?;
    if value != json!({"status":201,"result":null,"replayed":replayed}) {
        return None;
    }
    Some(Json(value).into_response())
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&method, &uri, &body) else {
        return failure(Some("22023"));
    };
    let mut tx = match pool.begin().await {
        Ok(tx) => tx,
        Err(e) => return failure(state(&e).as_deref()),
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_mobile_watching($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.action)
    .bind(cmd.id)
    .bind(&cmd.data)
    .bind(cmd.key)
    .bind(&cmd.hash)
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;
    let reply = match result {
        Ok(value) => checked_reply(&cmd, value),
        Err(error) => {
            let code = state(&error);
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
    // A refusal and a handoff commit too, so that the claim is kept.
    if tx.commit().await.is_err() {
        return failure(None);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "4b33259b-afaa-41c3-a67d-ecdb2ce37838";
    const NEW: &str = "C57D9B77-7DF3-402E-8B90-D1FA5DD28EDF";

    fn parse(method: Method, path: &str, data: Value) -> Option<Command> {
        let uri = format!("/api/v1/watching/{path}?version=9")
            .parse()
            .unwrap();
        let body = json!({"data":data,"key":NEW,"hash":"a9".repeat(32)});
        command(&method, &uri, body.to_string().as_bytes())
    }

    fn log(fields: Value) -> Option<Command> {
        let mut data = json!({"id":NEW,"titleId":ID,"watchedOn":null,"review":null,"tags":[]});
        data.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        parse(Method::POST, "diary", data)
    }

    #[test]
    fn a_diary_entry_needs_its_day_and_names_its_title_once() {
        let cmd = log(json!({"watchedOn":"2024-02-29","rating":9,"seasonNumber":0})).unwrap();
        assert_eq!((cmd.action, cmd.id.to_string()), ("log", ID.to_owned()));
        assert_eq!(
            cmd.data,
            json!({"id":NEW,"watchedOn":"2024-02-29","review":null,"tags":[],"rating":9,"seasonNumber":0})
        );
        for fields in [
            json!({"watchedOn":"2023-02-29"}),
            json!({"rating":null}),
            json!({"rating":11}),
            json!({"seasonNumber":1001}),
            json!({"expectedVersion":0}),
            json!({"review":" padded"}),
            json!({"tags":[""]}),
            json!({"liked":null}),
            json!({"target":"show"}),
            json!({"userId":"other"}),
            json!({"id":"c57d9b77-7df3-502e-8b90-d1fa5dd28edf"}),
        ] {
            assert!(log(fields.clone()).is_none(), "{fields}");
        }
        let without = json!({"id":NEW,"titleId":ID,"review":null,"tags":[]});
        assert!(parse(Method::POST, "diary", without).is_none());
    }

    #[test]
    fn only_this_commands_receipts_and_refusals_are_accepted() {
        let ok = |cmd: &Command, value: Value| checked_reply(cmd, value).map(|r| r.status());
        let receipt = |status: u16, result: Value, replayed: bool| json!({"status":status,"result":result,"replayed":replayed});
        let mut entry = log(json!({})).unwrap();
        assert!(ok(&entry, receipt(201, Value::Null, true)).is_some());
        assert!(ok(&entry, receipt(200, Value::Null, false)).is_none());
        // A stale version can only be refused when one was sent.
        let conflict = json!({"code":"version_conflict"});
        assert!(ok(&entry, conflict.clone()).is_none());
        entry = log(json!({"expectedVersion":1})).unwrap();
        assert_eq!(ok(&entry, conflict), Some(StatusCode::CONFLICT));
        assert_eq!(
            ok(&entry, json!({"code":"unexecuted"})),
            Some(StatusCode::NO_CONTENT)
        );
        assert!(ok(&entry, json!({"code":"id_taken","id":ID})).is_none());
        assert!(ok(&entry, json!({"code":"import_running"})).is_none());
    }

    #[tokio::test]
    async fn no_free_connection_is_busy() {
        // Nothing listens there, so the wait for a connection ends without one.
        let pool = sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(std::time::Duration::from_millis(50))
            .connect_lazy("postgres://127.0.0.1:1/busy")
            .unwrap();
        let verified = Extension(VerifiedWrite {
            user_id: "fixture".into(),
            operation_id: Uuid::new_v4(),
        });
        let data = json!({"id":NEW,"titleId":ID,"watchedOn":null,"review":null,"tags":[]});
        let body = json!({"data":data,"key":NEW,"hash":"a9".repeat(32)}).to_string();
        let uri = Uri::from_static("/api/v1/watching/diary?version=9");
        let reply = write(State(pool), verified, Method::POST, uri, body.into()).await;
        assert_eq!(reply.status(), StatusCode::SERVICE_UNAVAILABLE);
    }
}
