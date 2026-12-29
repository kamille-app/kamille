//! Start or delete a reading session. Bun normalizes dates and versions before
//! signing, then presents the book and schedules sync after a confirmed write.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{delete, post},
};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::{Uuid, Version};

use crate::{database::PREPARE, mutations::mobile_key, parse_uuid, write_auth::VerifiedWrite};

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/reading/entries/{id}/sessions", post(write))
        .route("/api/reading/sessions/{id}", delete(write))
        .route("/api/v1/books/{id}/reads", post(write))
        .route("/api/v1/books/{id}/reads/{readId}", delete(write))
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    data: Fields,
    key: Option<String>,
    hash: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Fields {
    id: Option<String>,
    started_on: Option<String>,
    finished_on: Option<String>,
    edition_id: Option<i32>,
    expected_version: Option<i32>,
}

struct Command {
    entry_id: Option<Uuid>,
    book_id: Option<i32>,
    // Only deletes target an existing session. A new mobile ID stays in data.
    session_id: Option<Uuid>,
    data: Value,
    key: Option<Uuid>,
    hash: Option<String>,
}

impl Command {
    fn action(&self) -> &'static str {
        if self.session_id.is_some() {
            "delete"
        } else {
            "create"
        }
    }
}

fn book_id(raw: &str) -> Option<i32> {
    let id = raw.parse::<i32>().ok()?;
    (id > 0 && id.to_string() == raw).then_some(id)
}

fn valid_day(day: &str, mobile: bool) -> bool {
    let range = if mobile {
        "1900-01-01"..="2100-12-31"
    } else {
        "0100-01-01"..="9999-12-31"
    };
    day.len() == 10
        && range.contains(&day)
        && day
            .parse::<NaiveDate>()
            .is_ok_and(|date| date.to_string() == day)
}

fn command(method: &Method, uri: &Uri, body: &[u8]) -> Option<Command> {
    // Use the signed segments verbatim. Bun already normalized the query version.
    let parts = uri.path().split('/').collect::<Vec<_>>();
    let (entry_id, book_id, session_id) = match (method, parts.as_slice()) {
        (&Method::POST, ["", "api", "reading", "entries", id, "sessions"]) => {
            (Some(parse_uuid(id)?), None, None)
        }
        (&Method::DELETE, ["", "api", "reading", "sessions", id]) => {
            (None, None, Some(parse_uuid(id)?))
        }
        (&Method::POST, ["", "api", "v1", "books", id, "reads"]) => {
            (None, Some(book_id(id)?), None)
        }
        (&Method::DELETE, ["", "api", "v1", "books", id, "reads", read]) => {
            (None, Some(book_id(id)?), Some(parse_uuid(read)?))
        }
        _ => return None,
    };

    // Typed decoding rejects duplicate keys and non-integer numbers. Keep the
    // exact object for SQL and distinguish omitted fields from explicit nulls.
    let Envelope {
        data: fields,
        key,
        hash,
    } = serde_json::from_slice(body).ok()?;
    let mut raw: Value = serde_json::from_slice(body).ok()?;
    if raw.as_object()?.values().any(Value::is_null) {
        return None;
    }
    let data = raw.get_mut("data")?.take();
    let obj = data.as_object()?;
    let mobile = book_id.is_some();
    let key = match (mobile, key, hash.as_deref()) {
        (false, None, None) => None,
        (true, Some(key), Some(hash)) => Some(mobile_key(&key, hash)?),
        _ => return None,
    };

    if obj.contains_key("expectedVersion") && !matches!(fields.expected_version, Some(1..)) {
        return None;
    }
    if session_id.is_some() {
        if obj.keys().any(|k| k != "expectedVersion") {
            return None;
        }
    } else {
        if !obj.contains_key("startedOn")
            || !obj.contains_key("finishedOn")
            || fields
                .started_on
                .as_deref()
                .is_some_and(|s| !valid_day(s, mobile))
            || fields
                .finished_on
                .as_deref()
                .is_some_and(|s| !valid_day(s, mobile))
        {
            return None;
        }
        if mobile {
            let raw_id = fields.id?;
            let id = parse_uuid(&raw_id)?;
            if obj.contains_key("editionId")
                || id.get_version() != Some(Version::Random)
                || id.to_string() != raw_id
            {
                return None;
            }
        } else if obj.contains_key("id")
            || (fields.started_on.is_none() && fields.finished_on.is_none())
            || (obj.contains_key("editionId") && !matches!(fields.edition_id, Some(1..)))
        {
            return None;
        }
    }
    Some(Command {
        entry_id,
        book_id,
        session_id,
        data,
        key,
        hash,
    })
}

fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    // Retain refusals so a later shelf edit cannot make the same assertion valid.
    if (cmd.book_id.is_some() && value == json!({"code":"idempotency_key_reused"}))
        || (cmd.session_id.is_none() && value == json!({"code":"id_taken"}))
    {
        return Some((StatusCode::CONFLICT, Json(value)).into_response());
    }
    if value == json!({"code":"not_found"})
        || (cmd.book_id.is_some()
            && cmd.session_id.is_some()
            && value == json!({"code":"read_not_found"}))
    {
        return Some((StatusCode::NOT_FOUND, Json(value)).into_response());
    }
    if cmd.book_id.is_some()
        && cmd.session_id.is_none()
        && cmd.data["finishedOn"].is_null()
        && value == json!({"code":"read_in_progress"})
    {
        return Some((StatusCode::CONFLICT, Json(value)).into_response());
    }
    if value == json!({"code":"unexecuted"}) {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    if cmd.data.get("expectedVersion").is_some() && value == json!({"code":"version_conflict"}) {
        return Some((StatusCode::CONFLICT, Json(value)).into_response());
    }

    let deleting = cmd.session_id.is_some();
    let replayed = if cmd.book_id.is_some() {
        let replayed = value.get("replayed")?.as_bool()?;
        let status = if deleting { 204 } else { 201 };
        if value != json!({"status":status,"result":null,"replayed":replayed}) {
            return None;
        }
        replayed
    } else {
        let id = cmd.entry_id.or(cmd.session_id)?;
        if value != json!({"id":id}) {
            return None;
        }
        false
    };
    // A fresh delete always increments the session version. Replay precedes
    // that check, and creation can leave the entry version unchanged.
    if deleting && !replayed && cmd.data["expectedVersion"] == i32::MAX {
        return None;
    }
    Some(Json(value).into_response())
}

fn failure(state: Option<&str>, cmd: &Command) -> Response {
    let mobile = cmd.book_id.is_some();
    let creating = cmd.session_id.is_none();
    let (status, code) = match state {
        Some("22023") => (StatusCode::BAD_REQUEST, "invalid"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") if mobile => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0003") if creating => (StatusCode::CONFLICT, "id_taken"),
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("K0006") if mobile && !creating => (StatusCode::NOT_FOUND, "read_not_found"),
        Some("K0008") if mobile && creating && cmd.data["finishedOn"].is_null() => {
            (StatusCode::CONFLICT, "read_in_progress")
        }
        _ => {
            tracing::error!(
                sql_state = state.unwrap_or("unavailable"),
                "private reading session write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":code}))).into_response()
}

async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&method, &uri, &body) else {
        return (StatusCode::BAD_REQUEST, Json(json!({"code":"invalid"}))).into_response();
    };
    // Writer readiness requires READ COMMITTED.
    let Ok(mut tx) = pool.begin().await else {
        return failure(None, &cmd);
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_reading_session($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.action())
    .bind(cmd.entry_id)
    .bind(cmd.book_id)
    .bind(cmd.session_id)
    .bind(&cmd.data)
    .bind(cmd.key)
    .bind(cmd.hash.as_deref())
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;

    let reply = match result {
        Ok(value) => checked_reply(&cmd, value),
        Err(error) => {
            let state = error.as_database_error().and_then(|e| e.code());
            if tx.rollback().await.is_err() {
                return failure(None, &cmd);
            }
            return failure(state.as_deref(), &cmd);
        }
    };
    let Some(reply) = reply else {
        let _ = tx.rollback().await;
        return failure(None, &cmd);
    };
    // Version refusals and handoffs retain the assertion claim without a
    // receipt. Never let Bun continue on an ambiguous commit.
    if tx.commit().await.is_err() {
        return failure(None, &cmd);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use tower::ServiceExt;

    const ENTRY: &str = "7B99E94A-E9FD-5412-A882-9719E66841CE";
    const READ: &str = "C57D9B77-7DF3-402E-8B90-D1FA5DD28EDF";
    const NEW: &str = "a54b8078-cfd0-4b42-93e5-d9eb86813b2d";
    const KEY: &str = "FF697A08-2161-509C-B385-EB8BD2B5D294";

    fn route(mobile: bool, delete: bool) -> (Method, Uri) {
        let (method, path) = match (mobile, delete) {
            (false, false) => (
                Method::POST,
                format!("/api/reading/entries/{ENTRY}/sessions"),
            ),
            (false, true) => (
                Method::DELETE,
                format!("/api/reading/sessions/{READ}?version=99"),
            ),
            (true, false) => (Method::POST, "/api/v1/books/2147483647/reads".into()),
            (true, true) => (
                Method::DELETE,
                format!("/api/v1/books/1/reads/{READ}?version=99"),
            ),
        };
        (method, path.parse().unwrap())
    }

    fn envelope(mobile: bool, data: Value) -> Value {
        if mobile {
            json!({"data":data,"key":KEY,"hash":"09af".repeat(16)})
        } else {
            json!({"data":data})
        }
    }

    fn fields(mobile: bool, delete: bool) -> Value {
        if delete {
            json!({})
        } else if mobile {
            json!({"id":NEW,"startedOn":null,"finishedOn":null})
        } else {
            json!({"startedOn":"2024-02-29","finishedOn":null})
        }
    }

    fn parse(mobile: bool, delete: bool, data: Value) -> Option<Command> {
        let (method, uri) = route(mobile, delete);
        command(&method, &uri, envelope(mobile, data).to_string().as_bytes())
    }

    #[test]
    fn signed_targets_and_sparse_data_match_the_sql_arguments() {
        for mobile in [false, true] {
            for delete in [false, true] {
                let mut data = fields(mobile, delete);
                let cmd = parse(mobile, delete, data.clone()).unwrap();
                assert_eq!(cmd.action(), if delete { "delete" } else { "create" });
                assert_eq!(
                    cmd.entry_id,
                    if !mobile && !delete {
                        parse_uuid(ENTRY)
                    } else {
                        None
                    }
                );
                assert_eq!(cmd.session_id, if delete { parse_uuid(READ) } else { None });
                assert_eq!(
                    cmd.book_id,
                    mobile.then_some(if delete { 1 } else { i32::MAX })
                );
                assert_eq!(cmd.key, if mobile { parse_uuid(KEY) } else { None });
                assert_eq!(cmd.hash, mobile.then(|| "09af".repeat(16)));
                assert_eq!(cmd.data, data);
                for version in [1, i32::MAX] {
                    data["expectedVersion"] = json!(version);
                    assert_eq!(parse(mobile, delete, data.clone()).unwrap().data, data);
                }
                for bad in [
                    json!(null),
                    json!(0),
                    json!(-1),
                    json!("1"),
                    json!(1.0),
                    json!(2147483648_i64),
                ] {
                    data["expectedVersion"] = bad;
                    assert!(parse(mobile, delete, data.clone()).is_none());
                }
            }
        }
    }

    #[test]
    fn requires_both_dates_and_applies_the_clients_calendar_bounds() {
        for mobile in [false, true] {
            for name in ["startedOn", "finishedOn"] {
                let mut data = fields(mobile, false);
                data.as_object_mut().unwrap().remove(name);
                assert!(parse(mobile, false, data.clone()).is_none());
                for day in ["1900-01-01", "2000-02-29", "2100-12-31"] {
                    data[name] = json!(day);
                    assert_eq!(parse(mobile, false, data.clone()).unwrap().data, data);
                }
                for day in ["0100-01-01", "1899-12-31", "2101-01-01", "9999-12-31"] {
                    data[name] = json!(day);
                    assert_eq!(parse(mobile, false, data.clone()).is_some(), !mobile);
                }
                for day in [
                    "0099-12-31",
                    "0000-01-01",
                    "10000-01-01",
                    "1900-02-29",
                    "2100-02-29",
                    "2024-04-31",
                    "2024-1-01",
                    "2024-01-01T00:00:00Z",
                    "",
                ] {
                    data[name] = json!(day);
                    assert!(parse(mobile, false, data.clone()).is_none(), "{day}");
                }
            }
            let mut data = fields(mobile, false);
            data["startedOn"] = Value::Null;
            assert_eq!(parse(mobile, false, data.clone()).is_some(), mobile);
            data["finishedOn"] = json!("2001-01-01");
            assert!(parse(mobile, false, data.clone()).is_some());
            data["startedOn"] = json!("2099-12-31");
            assert!(parse(mobile, false, data).is_some());
        }
    }

    #[test]
    fn only_mobile_creates_supply_a_lowercase_v4_and_only_web_can_select_an_edition() {
        let mut phone = fields(true, false);
        phone.as_object_mut().unwrap().remove("id");
        assert!(parse(true, false, phone.clone()).is_none());
        for id in [
            json!(null),
            json!(NEW.to_uppercase()),
            json!(ENTRY.to_lowercase()),
            json!(NEW.replace('-', "")),
            json!("a54b8078-cfd0-4b42-13e5-d9eb86813b2d"),
        ] {
            phone["id"] = id;
            assert!(parse(true, false, phone.clone()).is_none());
        }
        let mut web = fields(false, false);
        for id in [json!(null), json!(NEW)] {
            web["id"] = id;
            assert!(parse(false, false, web.clone()).is_none());
        }
        for mobile in [false, true] {
            let mut data = fields(mobile, false);
            for n in [1, i32::MAX] {
                data["editionId"] = json!(n);
                assert_eq!(parse(mobile, false, data.clone()).is_some(), !mobile);
            }
            for n in [
                json!(null),
                json!(0),
                json!(-1),
                json!(1.5),
                json!("1"),
                json!(2147483648_i64),
            ] {
                data["editionId"] = n;
                assert!(parse(mobile, false, data.clone()).is_none());
            }
        }
    }

    #[test]
    fn rejects_mixed_fields_duplicate_keys_and_positional_structs() {
        for mobile in [false, true] {
            for name in [
                "startedOn",
                "finishedOn",
                "id",
                "editionId",
                "bookVersion",
                "progressPages",
                "userId",
            ] {
                let mut data = json!({});
                data[name] = Value::Null;
                assert!(parse(mobile, true, data).is_none());
            }
            for name in ["progressSeconds", "bookVersion", "pausedOn", "userId"] {
                let mut data = fields(mobile, false);
                data[name] = json!(1);
                assert!(parse(mobile, false, data).is_none());
            }
            for delete in [false, true] {
                let (method, uri) = route(mobile, delete);
                let data = fields(mobile, delete);
                let wrong = envelope(!mobile, data.clone());
                assert!(command(&method, &uri, wrong.to_string().as_bytes()).is_none());
                for (name, bad) in [
                    ("key", json!(null)),
                    ("hash", json!(null)),
                    ("key", json!("bad")),
                    ("hash", json!("AB".repeat(32))),
                    ("hash", json!("0".repeat(63))),
                    ("extra", json!(1)),
                ] {
                    let mut body = envelope(mobile, data.clone());
                    body[name] = bad;
                    assert!(command(&method, &uri, body.to_string().as_bytes()).is_none());
                }
                for name in ["key", "hash"] {
                    let mut body = envelope(true, data.clone());
                    body.as_object_mut().unwrap().remove(name);
                    assert!(command(&method, &uri, body.to_string().as_bytes()).is_none());
                }
            }
        }
        for (delete, body) in [
            (true, r#"{"data":{},"data":{}}"#),
            (
                true,
                r#"{"data":{"expectedVersion":1,"expectedVersion":2}}"#,
            ),
            (true, r#"[{},null,null]"#),
            (true, r#"{"data":[null,null,null,null,1]}"#),
            (
                false,
                r#"{"data":{"startedOn":null,"startedOn":"2021-01-01","finishedOn":null}}"#,
            ),
            (
                false,
                r#"{"data":{"startedOn":"2021-01-01","finishedOn":false}}"#,
            ),
            (false, "{"),
        ] {
            let (method, uri) = route(false, delete);
            assert!(command(&method, &uri, body.as_bytes()).is_none(), "{body}");
        }
    }

    #[test]
    fn rejects_noncanonical_or_encoded_path_ids() {
        for delete in [false, true] {
            let (method, uri) = route(true, delete);
            let body = envelope(true, fields(true, delete)).to_string();
            for book in ["0", "-1", "+1", "01", "1.0", "2147483648", "%31"] {
                let path = uri.to_string().replacen(
                    if delete { "/1/" } else { "/2147483647/" },
                    &format!("/{book}/"),
                    1,
                );
                assert!(
                    command(&method, &path.parse().unwrap(), body.as_bytes()).is_none(),
                    "{path}"
                );
            }
        }
        for (mobile, delete, id) in [
            (false, false, ENTRY),
            (false, true, READ),
            (true, true, READ),
        ] {
            let (method, uri) = route(mobile, delete);
            let body = envelope(mobile, fields(mobile, delete)).to_string();
            for bad in [
                id.replace('-', ""),
                id.replacen('-', "%2D", 1),
                "bad".into(),
            ] {
                let path = uri.to_string().replace(id, &bad).parse().unwrap();
                assert!(command(&method, &path, body.as_bytes()).is_none());
            }
        }
    }

    async fn expect_json(reply: Response, status: u16, expected: Value) {
        assert_eq!(reply.status(), status);
        assert!(!reply.headers().contains_key("x-kamille-write"));
        let bytes = to_bytes(reply.into_body(), 8192).await.unwrap();
        assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), expected);
    }

    #[tokio::test]
    async fn web_echoes_only_the_entry_on_create_and_session_on_delete() {
        for (delete, raw) in [(false, ENTRY), (true, READ)] {
            let cmd = parse(false, delete, fields(false, delete)).unwrap();
            let expected = json!({"id":raw.to_lowercase()});
            expect_json(
                checked_reply(&cmd, expected.clone()).unwrap(),
                200,
                expected,
            )
            .await;
            for bad in [
                json!({"id":raw}),
                json!({"id":NEW}),
                json!({"id":raw.to_lowercase(),"extra":null}),
                json!({"status":201,"result":null,"replayed":false}),
            ] {
                assert!(checked_reply(&cmd, bad).is_none());
            }
        }
    }

    #[tokio::test]
    async fn mobile_receipts_require_the_exact_status_null_result_and_replay_flag() {
        for (delete, status) in [(false, 201), (true, 204)] {
            let cmd = parse(true, delete, fields(true, delete)).unwrap();
            for replayed in [false, true] {
                let expected = json!({"status":status,"result":null,"replayed":replayed});
                expect_json(
                    checked_reply(&cmd, expected.clone()).unwrap(),
                    200,
                    expected,
                )
                .await;
            }
            let other = if delete { 201 } else { 204 };
            for bad in [
                json!({"status":other,"result":null,"replayed":false}),
                json!({"status":status,"result":{"id":NEW},"replayed":true}),
                json!({"status":status,"result":null,"replayed":0}),
                json!({"status":status,"result":null}),
                json!({"status":status,"replayed":false}),
                json!({"status":status,"result":null,"replayed":false,"id":NEW}),
                json!({"id":READ.to_lowercase()}),
            ] {
                assert!(checked_reply(&cmd, bad).is_none());
            }
        }
    }

    #[tokio::test]
    async fn only_exact_retained_markers_allow_handoff_or_version_conflict() {
        for mobile in [false, true] {
            for delete in [false, true] {
                let mut data = fields(mobile, delete);
                let conflict = json!({"code":"version_conflict"});
                let cmd = parse(mobile, delete, data.clone()).unwrap();
                assert!(checked_reply(&cmd, conflict.clone()).is_none());
                data["expectedVersion"] = json!(i32::MAX);
                let versioned = parse(mobile, delete, data).unwrap();
                expect_json(
                    checked_reply(&versioned, conflict.clone()).unwrap(),
                    409,
                    conflict,
                )
                .await;
                for target in [&cmd, &versioned] {
                    let reply = checked_reply(target, json!({"code":"unexecuted"})).unwrap();
                    assert_eq!(reply.status(), 204);
                    assert_eq!(reply.headers()["x-kamille-write"], "unexecuted");
                    assert!(to_bytes(reply.into_body(), 0).await.unwrap().is_empty());
                    for (code, status, accepted) in [
                        ("id_taken", 409, !delete),
                        ("idempotency_key_reused", 409, mobile),
                        ("not_found", 404, true),
                        ("read_in_progress", 409, mobile && !delete),
                        ("read_not_found", 404, mobile && delete),
                    ] {
                        let value = json!({"code":code});
                        let reply = checked_reply(target, value.clone());
                        if accepted {
                            expect_json(reply.unwrap(), status, value).await;
                        } else {
                            assert!(reply.is_none());
                        }
                    }
                    for bad in [
                        json!({"code":"unexecuted","result":null}),
                        json!({"code":"version_conflict","current":{}}),
                        json!({"code":"read_in_progress","extra":false}),
                        json!({"code":"id_taken","extra":false}),
                        Value::Null,
                    ] {
                        assert!(checked_reply(target, bad).is_none());
                    }
                }
                let status = if delete { 204 } else { 201 };
                let fresh = if mobile {
                    json!({"status":status,"result":null,"replayed":false})
                } else {
                    json!({"id":if delete { READ.to_lowercase() } else { ENTRY.to_lowercase() }})
                };
                assert_eq!(checked_reply(&versioned, fresh).is_some(), !delete);
                if mobile {
                    let replay = json!({"status":status,"result":null,"replayed":true});
                    assert!(checked_reply(&versioned, replay).is_some());
                }
            }
        }
    }

    #[tokio::test]
    async fn database_errors_never_permit_a_second_write() {
        for mobile in [false, true] {
            for delete in [false, true] {
                let cmd = parse(mobile, delete, fields(mobile, delete)).unwrap();
                for (state, status, code, allowed) in [
                    ("22023", 400, "invalid", true),
                    ("K0001", 409, "replay", true),
                    ("K0002", 409, "idempotency_key_reused", mobile),
                    ("K0003", 409, "id_taken", !delete),
                    ("K0004", 404, "not_found", true),
                    ("K0006", 404, "read_not_found", mobile && delete),
                    ("K0008", 409, "read_in_progress", mobile && !delete),
                    ("K0007", 500, "internal_error", true),
                    ("23505", 500, "internal_error", true),
                    ("57014", 500, "internal_error", true),
                ] {
                    let reply = failure(Some(state), &cmd);
                    if allowed {
                        expect_json(reply, status, json!({"code":code})).await;
                    } else {
                        expect_json(reply, 500, json!({"code":"internal_error"})).await;
                    }
                }
                expect_json(failure(None, &cmd), 500, json!({"code":"internal_error"})).await;
            }
        }
        let mut finished = fields(true, false);
        finished["finishedOn"] = json!("2024-01-01");
        let cmd = parse(true, false, finished).unwrap();
        expect_json(
            failure(Some("K0008"), &cmd),
            500,
            json!({"code":"internal_error"}),
        )
        .await;
    }

    #[tokio::test]
    async fn only_valid_bounded_requests_reach_the_closed_pool() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes().with_state(pool).layer(Extension(VerifiedWrite {
            user_id: "fixture".into(),
            operation_id: parse_uuid(ENTRY).unwrap(),
        }));
        for mobile in [false, true] {
            for delete in [false, true] {
                let (method, uri) = route(mobile, delete);
                let wrong = if delete { Method::POST } else { Method::DELETE };
                let valid = envelope(mobile, fields(mobile, delete)).to_string();
                for (verb, body, status) in [
                    (wrong, valid.clone(), 405),
                    (method.clone(), format!("{valid:8193}"), 413),
                    (method.clone(), "{}".into(), 400),
                    (method, valid, 500),
                ] {
                    let req = Request::builder()
                        .method(verb)
                        .uri(uri.clone())
                        .body(Body::from(body))
                        .unwrap();
                    let reply = app.clone().oneshot(req).await.unwrap();
                    assert_eq!(reply.status(), status);
                    assert!(!reply.headers().contains_key("x-kamille-write"));
                }
            }
        }
    }
}
