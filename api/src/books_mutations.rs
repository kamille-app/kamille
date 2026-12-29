//! Shelf adds, edits and removals. Bun signs normalized fields, then presents the
//! book and schedules sync after a confirmed write.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{delete, patch, post},
};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{database::PREPARE, mutations::mobile_key, parse_uuid, write_auth::VerifiedWrite};

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/reading/entries", post(add))
        .route("/api/reading/entries/{id}", patch(write))
        .route("/api/reading/entries/{id}", delete(write))
        .route("/api/v1/books/{id}", patch(write))
        .route("/api/v1/books/{id}", delete(write))
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct AddInput {
    book_id: String,
    hardcover_book_id: i32,
    status: String,
    today: String,
    finished_on: Value,
}

struct Add {
    book_id: Uuid,
    hardcover_book_id: i32,
    status: String,
    today: NaiveDate,
    finished_on: Option<NaiveDate>,
}

fn add_command(body: &[u8]) -> Option<Add> {
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let AddInput {
        book_id,
        hardcover_book_id,
        status,
        today,
        finished_on,
    } = serde_json::from_slice(body).ok()?;
    let id = parse_uuid(&book_id)?;
    if book_id != id.to_string()
        || hardcover_book_id < 1
        || !matches!(
            status.as_str(),
            "want_to_read" | "currently_reading" | "read" | "paused" | "did_not_finish" | "ignored"
        )
    {
        return None;
    }
    let today = crate::training_week::web_date(&today).ok()?;
    let finished_on = match finished_on {
        Value::Null => None,
        Value::String(raw) if status == "read" => Some(crate::training_week::web_date(&raw).ok()?),
        _ => return None,
    };
    Some(Add {
        book_id: id,
        hardcover_book_id,
        status,
        today,
        finished_on,
    })
}

fn added(cmd: &Add, value: Value) -> Option<Response> {
    if value == json!({"code":"not_found"}) {
        return Some((StatusCode::NOT_FOUND, Json(value)).into_response());
    }
    if cmd.status == "read"
        && cmd.finished_on.is_none()
        && value == json!({"code":"finish_day_needed"})
    {
        return Some((StatusCode::BAD_REQUEST, Json(value)).into_response());
    }
    let id = parse_uuid(value["id"].as_str()?)?;
    if value != json!({"id":id,"bookId":cmd.book_id}) {
        return None;
    }
    Some(Json(value).into_response())
}

async fn add(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    body: Bytes,
) -> Response {
    let Some(cmd) = add_command(&body) else {
        return failure(Some("22023"), false);
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None, false);
    };
    let result =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_add_book($1,$2,$3,$4,$5,$6,$7)")
            .bind(verified.user_id)
            .bind(verified.operation_id)
            .bind(cmd.book_id)
            .bind(cmd.hardcover_book_id)
            .bind(&cmd.status)
            .bind(cmd.today)
            .bind(cmd.finished_on)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await;
    let receipt = match result {
        Ok(value) => added(&cmd, value),
        Err(error) => {
            let state = error.as_database_error().and_then(|e| e.code());
            if tx.rollback().await.is_err() {
                return failure(None, false);
            }
            return failure(state.as_deref(), false);
        }
    };
    let Some(reply) = receipt else {
        let _ = tx.rollback().await;
        return failure(None, false);
    };
    if tx.commit().await.is_err() {
        return failure(None, false);
    }
    reply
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
    rating_halves: Option<i32>,
    review_has_spoilers: Option<bool>,
    owned: Option<bool>,
    visibility: Option<String>,
    added_on: Option<String>,
    expected_version: Option<i32>,
}

struct Command {
    action: &'static str,
    entry_id: Option<Uuid>,
    book_id: Option<i32>,
    data: Value,
    key: Option<Uuid>,
    hash: Option<String>,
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
    // Read the original signed segments. Bun already normalized the query version.
    let (entry_id, book_id) = if let Some(id) = uri.path().strip_prefix("/api/reading/entries/") {
        (Some(parse_uuid(id)?), None)
    } else {
        let raw = uri.path().strip_prefix("/api/v1/books/")?;
        let id = raw.parse::<i32>().ok()?;
        if id <= 0 || id.to_string() != raw {
            return None;
        }
        (None, Some(id))
    };

    // Decode the signed bytes for strict types and duplicate keys. Keep the
    // sparse object for SQL so only an explicit ratingHalves:null clears it.
    let Envelope {
        data: fields,
        key,
        hash,
    } = serde_json::from_slice(body).ok()?;
    let mut raw: Value = serde_json::from_slice(body).ok()?;
    if raw.as_object()?.values().any(Value::is_null) {
        return None;
    }
    let mobile = book_id.is_some();
    let key = match (mobile, key, hash.as_deref()) {
        (false, None, None) => None,
        (true, Some(key), Some(hash)) => Some(mobile_key(&key, hash)?),
        _ => return None,
    };
    let data = raw.get_mut("data")?.take();
    let obj = data.as_object()?;
    if obj
        .iter()
        .any(|(name, value)| name != "ratingHalves" && value.is_null())
        || !matches!(fields.expected_version, None | Some(1..))
        || !matches!(fields.rating_halves, None | Some(1..=10))
        || !matches!(
            fields.visibility.as_deref(),
            None | Some("private" | "followers" | "public")
        )
        || fields
            .added_on
            .as_deref()
            .is_some_and(|day| !valid_day(day, mobile))
    {
        return None;
    }
    let has_change = obj.contains_key("ratingHalves")
        || fields.review_has_spoilers.is_some()
        || fields.owned.is_some()
        || fields.visibility.is_some()
        || fields.added_on.is_some();
    let action = match *method {
        Method::PATCH if has_change => "patch",
        Method::DELETE if !has_change => "delete",
        _ => return None,
    };
    Some(Command {
        action,
        entry_id,
        book_id,
        data,
        key,
        hash,
    })
}

fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    // SQL can retain the assertion for a refusal without creating a mobile receipt.
    if value == json!({"code":"unexecuted"}) {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    if value == json!({"code":"not_found"}) {
        return Some((StatusCode::NOT_FOUND, Json(value)).into_response());
    }
    if (cmd.book_id.is_some() && value == json!({"code":"idempotency_key_reused"}))
        || (cmd.data.get("expectedVersion").is_some()
            && value == json!({"code":"version_conflict"}))
        || (matches!(
            cmd.data["visibility"].as_str(),
            Some("public" | "followers")
        ) && value == json!({"code":"hidden_by_admin"}))
    {
        return Some((StatusCode::CONFLICT, Json(value)).into_response());
    }

    let expected = if let Some(id) = cmd.entry_id {
        json!({"id":id})
    } else {
        let status = if cmd.action == "patch" { 200 } else { 204 };
        let replayed = value.get("replayed")?.as_bool()?;
        json!({"status":status,"result":null,"replayed":replayed})
    };
    // Both fresh actions bump the entry version. Replay precedes that check.
    if value != expected
        || (cmd.data["expectedVersion"] == i32::MAX && value["replayed"].as_bool() != Some(true))
    {
        return None;
    }
    Some(Json(value).into_response())
}

fn failure(state: Option<&str>, mobile: bool) -> Response {
    let (status, code) = match state {
        Some("22023") => (StatusCode::BAD_REQUEST, "invalid"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") if mobile => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        _ => {
            tracing::error!(
                sql_state = state.unwrap_or("unavailable"),
                "private book entry write failed"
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
        return failure(Some("22023"), false);
    };
    let mobile = cmd.book_id.is_some();
    // Writer readiness requires READ COMMITTED.
    let Ok(mut tx) = pool.begin().await else {
        return failure(None, mobile);
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_book_entry($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.action)
    .bind(cmd.entry_id)
    .bind(cmd.book_id)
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
                return failure(None, mobile);
            }
            return failure(state.as_deref(), mobile);
        }
    };
    let Some(reply) = reply else {
        let _ = tx.rollback().await;
        return failure(None, mobile);
    };
    // Even a handoff requires a confirmed commit of the assertion claim.
    if tx.commit().await.is_err() {
        return failure(None, mobile);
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
    const KEY: &str = "FF697A08-2161-509C-B385-EB8BD2B5D294";

    #[test]
    fn strict_catalogue_add_and_response() {
        let book = KEY.to_lowercase();
        let body = json!({"bookId":book,"hardcoverBookId":27,"status":"read","today":"2024-02-29","finishedOn":null});
        let parse = |v: &Value| add_command(v.to_string().as_bytes());
        let cmd = parse(&body).unwrap();
        assert!(added(&cmd, json!({"id":ENTRY.to_lowercase(),"bookId":book})).is_some());
        assert!(
            added(
                &cmd,
                json!({"id":ENTRY.to_lowercase(),"bookId":book,"privateNotes":"text"})
            )
            .is_none()
        );
        assert!(
            added(
                &cmd,
                json!({"id":ENTRY.to_lowercase(),"bookId":ENTRY.to_lowercase()})
            )
            .is_none()
        );
        assert!(added(&cmd, json!({"code":"finish_day_needed"})).is_some());
        assert!(added(&cmd, json!({"code":"unexecuted"})).is_none());
        for (key, other) in [
            ("status", json!("finished")),
            ("today", json!("2023-02-29")),
            ("finishedOn", json!(false)),
            ("userId", json!("other")),
            ("hardcoverBookId", json!(0)),
            ("bookId", json!(KEY)),
        ] {
            let mut bad = body.clone();
            bad[key] = other;
            assert!(parse(&bad).is_none());
        }
        let mut date = body;
        date["finishedOn"] = json!("2025-01-01");
        let dated = parse(&date).unwrap();
        assert!(added(&dated, json!({"code":"finish_day_needed"})).is_none());
        date["status"] = json!("paused");
        assert!(parse(&date).is_none());
        date.as_object_mut().unwrap().remove("finishedOn");
        assert!(parse(&date).is_none());
    }

    fn path(mobile: bool) -> Uri {
        let base = if mobile {
            "/api/v1/books/2147483647".to_owned()
        } else {
            format!("/api/reading/entries/{ENTRY}")
        };
        format!("{base}?version=1&version=2&x=%2F").parse().unwrap()
    }

    fn envelope(mobile: bool, data: Value) -> Value {
        if mobile {
            json!({"data":data,"key":KEY,"hash":"09af".repeat(16)})
        } else {
            json!({"data":data})
        }
    }

    fn parse(mobile: bool, method: Method, data: Value) -> Option<Command> {
        command(
            &method,
            &path(mobile),
            envelope(mobile, data).to_string().as_bytes(),
        )
    }

    fn fields(method: &Method) -> Value {
        if *method == Method::PATCH {
            json!({"owned":false})
        } else {
            json!({})
        }
    }

    #[test]
    fn binds_only_the_signed_target_and_normalized_data() {
        for mobile in [false, true] {
            for (method, action) in [(Method::PATCH, "patch"), (Method::DELETE, "delete")] {
                let mut data = fields(&method);
                for version in [None, Some(1), Some(i32::MAX)] {
                    if let Some(version) = version {
                        data["expectedVersion"] = json!(version);
                    }
                    let cmd = parse(mobile, method.clone(), data.clone()).unwrap();
                    assert_eq!(cmd.action, action);
                    assert_eq!(cmd.entry_id, if mobile { None } else { parse_uuid(ENTRY) });
                    assert_eq!(cmd.book_id, mobile.then_some(i32::MAX));
                    assert_eq!(cmd.key, if mobile { parse_uuid(KEY) } else { None });
                    assert_eq!(cmd.hash, mobile.then(|| "09af".repeat(16)));
                    assert_eq!(cmd.data, data);
                }
                for bad in [
                    json!(null),
                    json!(0),
                    json!(-1),
                    json!(1.0),
                    json!("1"),
                    json!(2147483648_i64),
                ] {
                    data["expectedVersion"] = bad;
                    assert!(
                        parse(mobile, method.clone(), data.clone()).is_none(),
                        "{data}"
                    );
                }
            }
        }
    }

    #[test]
    fn patch_preserves_explicit_clears_false_and_omissions() {
        for mobile in [false, true] {
            for data in [
                json!({"ratingHalves":null}),
                json!({"ratingHalves":1}),
                json!({"owned":false}),
                json!({"reviewHasSpoilers":false}),
                json!({"visibility":"private"}),
                json!({"visibility":"public"}),
                json!({"addedOn":"2000-02-29"}),
                json!({"ratingHalves":10,"owned":true,"reviewHasSpoilers":true,
                       "visibility":"followers","addedOn":"2024-02-29","expectedVersion":7}),
            ] {
                assert_eq!(
                    parse(mobile, Method::PATCH, data.clone()).unwrap().data,
                    data
                );
                assert!(parse(mobile, Method::DELETE, data).is_none());
            }
            for data in [json!({}), json!({"expectedVersion":1})] {
                assert!(parse(mobile, Method::PATCH, data.clone()).is_none());
                assert!(parse(mobile, Method::DELETE, data).is_some());
            }
        }
    }

    #[test]
    fn validates_real_canonical_dates_in_each_clients_range() {
        for mobile in [false, true] {
            let valid = |day: &str| parse(mobile, Method::PATCH, json!({"addedOn":day})).is_some();
            for day in ["1900-01-01", "2024-02-29", "2100-12-31"] {
                assert!(valid(day), "{day}");
            }
            for day in ["0100-01-01", "1899-12-31", "2101-01-01", "9999-12-31"] {
                assert_eq!(valid(day), !mobile, "{day}");
            }
            for day in [
                "0099-12-31",
                "10000-01-01",
                "1900-02-29",
                "2100-02-29",
                "2024-04-31",
                "2024-2-01",
                "2024-01-01T00:00:00Z",
                "",
            ] {
                assert!(!valid(day), "{day}");
            }
        }
    }

    #[test]
    fn rejects_unsupported_mixed_edits_and_invalid_scalar_types() {
        for mobile in [false, true] {
            for name in [
                "review",
                "privateNotes",
                "status",
                "finishedOn",
                "rating",
                "isOwned",
                "version",
                "userId",
                "id",
            ] {
                for method in [Method::PATCH, Method::DELETE] {
                    let mut data = fields(&method);
                    data[name] = Value::Null;
                    assert!(parse(mobile, method, data).is_none(), "{name}");
                }
            }
            for (name, bad) in [
                ("ratingHalves", json!(0)),
                ("ratingHalves", json!(11)),
                ("ratingHalves", json!(1.0)),
                ("ratingHalves", json!(1.5)),
                ("ratingHalves", json!("2")),
                ("ratingHalves", json!(true)),
                ("owned", json!(null)),
                ("owned", json!(0)),
                ("reviewHasSpoilers", json!(null)),
                ("reviewHasSpoilers", json!("false")),
                ("visibility", json!(null)),
                ("visibility", json!("friends")),
                ("addedOn", json!(null)),
                ("addedOn", json!(2024)),
                ("review", json!("text")),
                ("privateNotes", json!("text")),
            ] {
                let mut mixed = json!({"owned":false,"ratingHalves":4,"expectedVersion":1});
                mixed[name] = bad;
                assert!(
                    parse(mobile, Method::PATCH, mixed.clone()).is_none(),
                    "{mixed}"
                );
            }
        }
    }

    #[test]
    fn rejects_noncanonical_ids_and_wrong_methods() {
        for method in [Method::PATCH, Method::DELETE] {
            let body = envelope(true, fields(&method)).to_string();
            let book = |id: &str| {
                let uri = format!("/api/v1/books/{id}").parse().unwrap();
                command(&method, &uri, body.as_bytes())
            };
            assert_eq!(book("1").unwrap().book_id, Some(1));
            for id in [
                "",
                "0",
                "-1",
                "+1",
                "01",
                "1.0",
                "2147483648",
                "%31",
                "1/reads",
                ENTRY,
            ] {
                assert!(book(id).is_none(), "{id}");
            }
            let web = envelope(false, fields(&method)).to_string();
            for bad in [
                ENTRY.replace('-', ""),
                ENTRY.replacen('-', "%2D", 1),
                "1".into(),
            ] {
                let uri = format!("/api/reading/entries/{bad}").parse().unwrap();
                assert!(command(&method, &uri, web.as_bytes()).is_none());
            }
            assert!(command(&Method::POST, &path(false), web.as_bytes()).is_none());
        }
    }

    #[test]
    fn rejects_wrong_envelopes_duplicates_and_positional_arrays() {
        for mobile in [false, true] {
            let uri = path(mobile);
            for method in [Method::PATCH, Method::DELETE] {
                let data = fields(&method);
                let rejected =
                    |body: Value| command(&method, &uri, body.to_string().as_bytes()).is_none();
                assert!(rejected(envelope(!mobile, data.clone())));
                for (name, bad) in [
                    ("key", json!(null)),
                    ("hash", json!(null)),
                    ("key", json!("bad")),
                    ("hash", json!("AB".repeat(32))),
                    ("hash", json!("a".repeat(63))),
                    ("extra", json!(false)),
                ] {
                    let mut body = envelope(mobile, data.clone());
                    body[name] = bad;
                    assert!(rejected(body));
                }
                for name in ["key", "hash"] {
                    let mut body = envelope(true, data.clone());
                    body.as_object_mut().unwrap().remove(name);
                    assert!(rejected(body));
                }
            }
        }
        for raw in [
            r#"{"data":{},"data":{"owned":true}}"#,
            r#"{"data":{"ratingHalves":null,"ratingHalves":5}}"#,
            r#"{"data":{"expectedVersion":1,"expectedVersion":2}}"#,
            r#"[{"owned":false},null,null]"#,
            r#"{"data":[null,null,false,null,null,null]}"#,
            r#"{"data":[null,null,null,null,null,null]}"#,
            "{",
        ] {
            for method in [Method::PATCH, Method::DELETE] {
                assert!(
                    command(&method, &path(false), raw.as_bytes()).is_none(),
                    "{raw}"
                );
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
    async fn only_accepts_the_exact_target_or_method_specific_receipt() {
        for (method, status, other) in [(Method::PATCH, 200, 204), (Method::DELETE, 204, 200)] {
            let mut data = fields(&method);
            let web = parse(false, method.clone(), data.clone()).unwrap();
            let mobile = parse(true, method.clone(), data.clone()).unwrap();
            let id = json!({"id":ENTRY.to_lowercase()});
            expect_json(checked_reply(&web, id.clone()).unwrap(), 200, id.clone()).await;
            assert!(checked_reply(&mobile, id.clone()).is_none());
            for bad in [
                json!({"id":ENTRY}),
                json!({"id":KEY.to_lowercase()}),
                json!({"id":ENTRY.to_lowercase(),"extra":null}),
            ] {
                assert!(checked_reply(&web, bad).is_none());
            }
            data["expectedVersion"] = json!(i32::MAX);
            let max_web = parse(false, method.clone(), data.clone()).unwrap();
            let max_mobile = parse(true, method, data).unwrap();
            assert!(checked_reply(&max_web, id).is_none());
            for replayed in [false, true] {
                let receipt = json!({"status":status,"result":null,"replayed":replayed});
                assert!(checked_reply(&web, receipt.clone()).is_none());
                assert_eq!(
                    checked_reply(&max_mobile, receipt.clone()).is_some(),
                    replayed
                );
                expect_json(
                    checked_reply(&mobile, receipt.clone()).unwrap(),
                    200,
                    receipt,
                )
                .await;
            }
            for bad in [
                json!({"status":other,"result":null,"replayed":false}),
                json!({"status":status,"result":{"id":ENTRY},"replayed":true}),
                json!({"status":status,"result":null,"replayed":0}),
                json!({"status":status,"result":null}),
                json!({"status":status,"replayed":false}),
                json!({"status":status,"result":null,"replayed":false,"extra":null}),
            ] {
                assert!(checked_reply(&mobile, bad).is_none());
            }
        }
    }

    #[tokio::test]
    async fn retained_refusals_are_scoped_to_the_signed_change() {
        let hidden = json!({"code":"hidden_by_admin"});
        for mobile in [false, true] {
            for visibility in ["private", "followers", "public"] {
                let cmd = parse(mobile, Method::PATCH, json!({"visibility":visibility})).unwrap();
                let reply = checked_reply(&cmd, hidden.clone());
                if visibility == "private" {
                    assert!(reply.is_none());
                } else {
                    expect_json(reply.unwrap(), 409, hidden.clone()).await;
                    assert!(
                        checked_reply(&cmd, json!({"code":"hidden_by_admin","extra":null}))
                            .is_none()
                    );
                }
            }
            for method in [Method::PATCH, Method::DELETE] {
                let mut data = fields(&method);
                let conflict = json!({"code":"version_conflict"});
                let cmd = parse(mobile, method.clone(), data.clone()).unwrap();
                assert!(checked_reply(&cmd, conflict.clone()).is_none());
                data["expectedVersion"] = json!(1);
                let versioned = parse(mobile, method, data).unwrap();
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
                    let missing = json!({"code":"not_found"});
                    expect_json(
                        checked_reply(target, missing.clone()).unwrap(),
                        404,
                        missing,
                    )
                    .await;
                    let reused = json!({"code":"idempotency_key_reused"});
                    let reply = checked_reply(target, reused.clone());
                    if mobile {
                        expect_json(reply.unwrap(), 409, reused).await;
                    } else {
                        assert!(reply.is_none());
                    }
                    for bad in [
                        hidden.clone(),
                        json!({"code":"unexecuted","result":null}),
                        json!({"code":"version_conflict","current":{}}),
                        json!({"code":"not_found","extra":false}),
                        json!({"code":"idempotency_key_reused","extra":false}),
                        json!({"code":"unknown"}),
                        Value::Null,
                    ] {
                        assert!(checked_reply(target, bad).is_none());
                    }
                }
            }
        }
    }

    #[tokio::test]
    async fn sql_errors_never_authorize_a_second_write() {
        for mobile in [false, true] {
            for (state, status, code) in [
                ("22023", 400, "invalid"),
                ("K0001", 409, "replay"),
                ("K0004", 404, "not_found"),
                ("K0007", 500, "internal_error"),
                ("55P03", 500, "internal_error"),
                ("57014", 500, "internal_error"),
            ] {
                expect_json(failure(Some(state), mobile), status, json!({"code":code})).await;
            }
            let reused = failure(Some("K0002"), mobile);
            if mobile {
                expect_json(reused, 409, json!({"code":"idempotency_key_reused"})).await;
            } else {
                expect_json(reused, 500, json!({"code":"internal_error"})).await;
            }
            expect_json(failure(None, mobile), 500, json!({"code":"internal_error"})).await;
        }
    }

    #[tokio::test]
    async fn only_bounded_valid_writes_reach_the_closed_pool() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes().with_state(pool).layer(Extension(VerifiedWrite {
            user_id: "fixture".into(),
            operation_id: parse_uuid(ENTRY).unwrap(),
        }));
        for mobile in [false, true] {
            for method in [Method::PATCH, Method::DELETE] {
                let valid = envelope(mobile, fields(&method)).to_string();
                for (verb, body, status) in [
                    (Method::POST, valid.clone(), 405),
                    (method.clone(), format!("{valid:8193}"), 413),
                    (method.clone(), "{}".into(), 400),
                    (method, valid, 500),
                ] {
                    let req = Request::builder()
                        .method(verb)
                        .uri(path(mobile))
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
