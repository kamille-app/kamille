//! The app's changes to films, shows, the diary and a Letterboxd import that
//! carry an idempotency key. The gateway resolves titles and episodes with
//! TMDB, signs uploads and presents the answer. One SQL function claims the
//! operation, checks the key and runs the website's own writer.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{delete, patch, post, put},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    database::PREPARE, diary_mutations::valid_field, mutations::mobile_key, parse_uuid,
    write_auth::VerifiedWrite,
};

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/watching/diary", post(write))
        .route("/api/v1/watching/titles", post(write))
        .route("/api/v1/watching/titles/{id}/status", put(write))
        .route("/api/v1/watching/titles/{id}/episode-marks", post(write))
        .route("/api/v1/watching/imports/uploads", post(write))
        .route("/api/v1/watching/imports/{id}", delete(write))
        .route("/api/v1/watching/imports/{id}/rows/{rowId}", patch(write))
        .layer(DefaultBodyLimit::max(8192))
}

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

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Add {
    title_id: String,
    status: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Status {
    status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    expected_version: Option<i32>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Mark {
    season_number: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    episode_number: Option<u16>,
    through: bool,
    watched: bool,
    watched_on: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expected_version: Option<i32>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Choice {
    title_id: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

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

fn status(value: &str) -> bool {
    matches!(
        value,
        "watchlist" | "watched" | "watching" | "finished" | "paused" | "dropped"
    )
}

fn command(method: &Method, uri: &Uri, body: &[u8]) -> Option<Command> {
    // Read the signed path without percent-decoding or rewriting the UUID.
    let path = uri.path().strip_prefix("/api/v1/watching/")?;
    let parts: Vec<&str> = path.split('/').collect();
    let (action, id, data, key, hash) = match (method, parts.as_slice()) {
        (&Method::POST, ["diary"]) => {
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
            ("log", parse_uuid(&log.title_id)?, data, key, hash)
        }
        (&Method::POST, ["titles"]) => {
            let (add, _, key, hash) = decode::<Add>(body)?;
            if !status(&add.status) {
                return None;
            }
            let data = json!({"status":add.status});
            ("add", parse_uuid(&add.title_id)?, data, key, hash)
        }
        (&Method::PUT, ["titles", id, "status"]) => {
            let (change, data, key, hash) = decode::<Status>(body)?;
            if !status(&change.status) || !version(change.expected_version) {
                return None;
            }
            ("status", parse_uuid(id)?, data, key, hash)
        }
        (&Method::POST, ["titles", id, "episode-marks"]) => {
            let (mark, data, key, hash) = decode::<Mark>(body)?;
            if mark.season_number > 1000
                || !matches!(mark.episode_number, None | Some(1..=10_000))
                || (mark.through && mark.episode_number.is_none())
                || (!mark.watched && mark.watched_on.is_some())
                || !version(mark.expected_version)
                || !valid_field("watchedOn", &data["watchedOn"])
            {
                return None;
            }
            ("episodes", parse_uuid(id)?, data, key, hash)
        }
        (&Method::POST, ["imports", "uploads"]) => {
            let (_, data, key, hash) = decode::<Value>(body)?;
            let mut data = crate::import_upload::upload(&serde_json::to_vec(&data).ok()?)?;
            let id = data.as_object_mut()?.remove("id")?;
            ("upload", parse_uuid(id.as_str()?)?, data, key, hash)
        }
        (&Method::DELETE, ["imports", id]) => {
            let (_, data, key, hash) = decode::<Nothing>(body)?;
            ("remove", parse_uuid(id)?, data, key, hash)
        }
        (&Method::PATCH, ["imports", id, "rows", row]) => {
            let (choice, mut data, key, hash) = decode::<Choice>(body)?;
            let position = row
                .parse::<u32>()
                .ok()
                .filter(|n| *n <= 1_000_000 && n.to_string() == *row)?;
            if let Some(title) = choice.title_id {
                parse_uuid(&title).filter(|id| id.to_string() == title)?;
            }
            data["position"] = json!(position);
            ("choose", parse_uuid(id)?, data, key, hash)
        }
        _ => return None,
    };
    Some(Command {
        action,
        id,
        data,
        key,
        hash,
    })
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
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
        let status = match (code, cmd.action) {
            ("unexecuted", "log" | "add" | "status" | "upload" | "choose") => {
                return Some(
                    (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response(),
                );
            }
            ("idempotency_key_reused", _) => StatusCode::CONFLICT,
            ("not_found", action) if action != "upload" => StatusCode::NOT_FOUND,
            ("not_added", "episodes") | ("id_taken", "log") | ("not_aired", "episodes") => {
                StatusCode::CONFLICT
            }
            ("not_added" | "version_conflict", "log" | "status" | "episodes") if has_version => {
                StatusCode::CONFLICT
            }
            ("episode_missing", "episodes") => StatusCode::NOT_FOUND,
            ("row_not_found" | "film_not_found", "choose") => StatusCode::NOT_FOUND,
            ("closed", "choose") | ("import_running", "remove") => StatusCode::CONFLICT,
            ("title_not_found", "choose") if !cmd.data["titleId"].is_null() => {
                StatusCode::NOT_FOUND
            }
            _ => return None,
        };
        return Some((status, Json(value)).into_response());
    }
    let replayed = value["replayed"].as_bool()?;
    let status = value["status"].as_u64()?;
    let allowed: &[u64] = match cmd.action {
        "log" | "upload" => &[201],
        "add" | "status" => &[200, 201],
        "remove" => &[204],
        _ => &[200],
    };
    let result = match cmd.action {
        "add" => json!({"id":cmd.id}),
        // Each attempt reserves an ID of its own. A repeat gets the first one.
        "upload" if replayed => {
            json!({"id":parse_uuid(value["result"]["id"].as_str()?)?})
        }
        "upload" => json!({"id":cmd.id}),
        _ => Value::Null,
    };
    if !allowed.contains(&status)
        || value != json!({"status":status,"result":result,"replayed":replayed})
    {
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
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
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
    fn each_path_takes_its_own_method_and_fields() {
        let title = format!("titles/{ID}");
        let import = format!("imports/{ID}");
        let mark = json!({"seasonNumber":1,"through":false,"watched":true,"watchedOn":null});
        let upload = json!({"id":ID,"sizeBytes":5,"day":"2026/01/02","bucket":"b","region":"r","httpBase":"https://s.example/","cdnBase":null});
        for (method, path, data, action) in [
            (
                Method::POST,
                "titles".to_owned(),
                json!({"titleId":ID,"status":"paused"}),
                "add",
            ),
            (
                Method::PUT,
                format!("{title}/status"),
                json!({"status":"paused","expectedVersion":3}),
                "status",
            ),
            (
                Method::POST,
                format!("{title}/episode-marks"),
                mark.clone(),
                "episodes",
            ),
            (Method::POST, "imports/uploads".to_owned(), upload, "upload"),
            (Method::DELETE, import.clone(), json!({}), "remove"),
            (
                Method::PATCH,
                format!("{import}/rows/0"),
                json!({"titleId":null}),
                "choose",
            ),
        ] {
            let cmd = parse(method, &path, data.clone()).unwrap();
            assert_eq!((cmd.action, cmd.id.to_string()), (action, ID.to_owned()));
            let mut extra = data;
            extra["userId"] = json!("other");
            for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
                assert!(parse(method, &path, extra.clone()).is_none(), "{path}");
            }
        }
        for row in ["01", "-1", "1000001", "x", ""] {
            let path = format!("{import}/rows/{row}");
            assert!(parse(Method::PATCH, &path, json!({"titleId":null})).is_none());
        }
        for fields in [
            json!({"through":true}),
            json!({"watched":false,"watchedOn":"2024-01-01"}),
            json!({"episodeNumber":0}),
        ] {
            let mut bad = mark.clone();
            bad.as_object_mut()
                .unwrap()
                .extend(fields.as_object().unwrap().clone());
            assert!(parse(Method::POST, &format!("{title}/episode-marks"), bad).is_none());
        }
    }

    #[test]
    fn only_this_commands_receipts_and_refusals_are_accepted() {
        let ok = |cmd: &Command, value: Value| checked_reply(cmd, value).map(|r| r.status());
        let receipt = |status: u16, result: Value, replayed: bool| json!({"status":status,"result":result,"replayed":replayed});
        let add = parse(
            Method::POST,
            "titles",
            json!({"titleId":ID,"status":"watched"}),
        )
        .unwrap();
        for status in [200, 201] {
            assert!(ok(&add, receipt(status, json!({"id":ID}), false)).is_some());
        }
        assert!(ok(&add, receipt(201, json!({"id":NEW.to_lowercase()}), true)).is_none());
        assert!(ok(&add, receipt(204, json!({"id":ID}), false)).is_none());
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
}
