//! Progress on an existing read. Bun handles finished reads and mobile
//! conflicts, where the response needs more than the locked session.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{patch, put},
};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{database::PREPARE, parse_uuid, write_auth::VerifiedWrite};

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/reading/sessions/{id}", patch(write))
        .route("/api/v1/books/{id}/progress", put(write))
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
    expected_version: Option<i32>,
    progress_pages: Option<i32>,
    progress_seconds: Option<i32>,
    progress_percent100: Option<i32>,
}

struct Command {
    session_id: Option<Uuid>,
    book_id: Option<i32>,
    expected_version: Option<i32>,
    progress: Value,
    key: Option<Uuid>,
    hash: Option<String>,
}

fn command(uri: &Uri, body: &[u8]) -> Option<Command> {
    // Decode the original bytes for duplicate keys and integer types. Keep
    // the object too: a missing progress field preserves it, null clears it.
    let Envelope { data, key, hash } = serde_json::from_slice(body).ok()?;
    let mut raw: Value = serde_json::from_slice(body).ok()?;
    if raw.as_object()?.values().any(Value::is_null) {
        return None;
    }
    let mut progress = raw.get_mut("data")?.take();
    let patch = progress.as_object_mut()?;
    if patch.remove("expectedVersion").is_some() && !matches!(data.expected_version, Some(1..)) {
        return None;
    }
    if patch.is_empty()
        || matches!(data.progress_pages, Some(..0))
        || matches!(data.progress_seconds, Some(..0))
        || !matches!(data.progress_percent100, None | Some(0..=10000))
    {
        return None;
    }

    // Parse only the signed path, without decoding or normalizing segments.
    let (session_id, book_id, key) =
        if let Some(id) = uri.path().strip_prefix("/api/reading/sessions/") {
            if key.is_some() || hash.is_some() {
                return None;
            }
            (Some(parse_uuid(id)?), None, None)
        } else {
            let id = uri
                .path()
                .strip_prefix("/api/v1/books/")?
                .strip_suffix("/progress")?;
            let book = id.parse::<i32>().ok()?;
            let digest = hash.as_deref()?;
            if book < 1
                || book.to_string() != id
                || digest.len() != 64
                || !digest
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
                || patch.len() != 3
                || data.progress_percent100.is_some()
                || !matches!(
                    (data.progress_pages, data.progress_seconds),
                    (Some(0..=1_000_000), None) | (None, Some(0..=10_000_000))
                )
            {
                return None;
            }
            (None, Some(book), Some(parse_uuid(&key?)?))
        };
    Some(Command {
        session_id,
        book_id,
        expected_version: data.expected_version,
        progress,
        key,
        hash,
    })
}

fn unexecuted() -> Response {
    (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response()
}

fn failure(code: Option<&str>, mobile: bool) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") if mobile => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("K0006") if mobile => (StatusCode::CONFLICT, "not_reading"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "private reading progress write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

fn valid_date(value: &Value) -> bool {
    value.is_null()
        || value.as_str().is_some_and(|s| {
            s.len() == 10
                && !s.starts_with("0000")
                && s.parse::<NaiveDate>()
                    .is_ok_and(|date| date.to_string() == s)
        })
}

fn nullable_int(value: &Value, min: i32, max: i32) -> bool {
    value.is_null()
        || value
            .as_i64()
            .is_some_and(|n| (i64::from(min)..=i64::from(max)).contains(&n))
}

fn check_session(cmd: &Command, session: &Value) -> Option<()> {
    // Require every field, even nulls, and exclude any extra columns.
    let entry = session.get("entryId")?.as_str()?;
    let version = i32::try_from(session.get("version")?.as_i64()?).ok()?;
    if session.as_object()?.len() != 11
        || session.get("id")?.as_str()? != cmd.session_id?.to_string()
        || parse_uuid(entry)?.to_string() != entry
        || !valid_date(session.get("startedOn")?)
        || !session.get("finishedOn")?.is_null()
        || !nullable_int(session.get("finishPrecision")?, 0, 3)
        || !valid_date(session.get("pausedOn")?)
        || !nullable_int(session.get("editionId")?, i32::MIN, i32::MAX)
        || version < 2
        || cmd.expected_version.is_some_and(|old| old != version - 1)
    {
        return None;
    }
    for field in ["progressPages", "progressSeconds"] {
        let actual = session.get(field)?;
        if !nullable_int(actual, 0, i32::MAX)
            || cmd.progress.get(field).is_some_and(|sent| sent != actual)
        {
            return None;
        }
    }
    // Compare the stored decimal in hundredths. Multiplication alone can
    // produce a non-integer float for a valid percentage such as 0.29.
    let percent = session.get("progressPercent")?;
    let hundredths = if percent.is_null() {
        Value::Null
    } else {
        let number = percent.as_f64()?;
        let scaled = (number * 100.0).round();
        if !(0.0..=100.0).contains(&number) || scaled / 100.0 != number {
            return None;
        }
        json!(scaled as i32)
    };
    if cmd
        .progress
        .get("progressPercent100")
        .is_some_and(|sent| *sent != hundredths)
    {
        return None;
    }
    Some(())
}

fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    if value == json!({"code":"unexecuted"}) {
        return Some(unexecuted());
    }
    if cmd.book_id.is_some() {
        let replayed = value.get("replayed")?.as_bool()?;
        if value != json!({"status":200,"result":null,"replayed":replayed}) {
            return None;
        }
    } else {
        if cmd.expected_version.is_some() && value == json!({"code":"version_conflict"}) {
            return Some((StatusCode::CONFLICT, Json(value)).into_response());
        }
        check_session(cmd, &value)?;
    }
    Some(Json(value).into_response())
}

async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&uri, &body) else {
        return failure(Some("22023"), false);
    };
    let mobile = cmd.book_id.is_some();
    let Ok(mut tx) = pool.begin().await else {
        return failure(None, mobile);
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_write_reading_progress($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.session_id)
    .bind(cmd.book_id)
    .bind(cmd.expected_version)
    .bind(&cmd.progress)
    .bind(cmd.key)
    .bind(cmd.hash.as_deref())
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;

    // Both web markers retain the operation claim, including HTTP 409.
    // A mobile handoff also consumes its assertion, but leaves the client key free.
    let reply = match result {
        Ok(value) => checked_reply(&cmd, value),
        Err(error) => {
            let code = error.as_database_error().and_then(|e| e.code());
            if tx.rollback().await.is_err() {
                return failure(None, mobile);
            }
            return failure(code.as_deref(), mobile);
        }
    };
    let Some(reply) = reply else {
        let _ = tx.rollback().await;
        return failure(None, mobile);
    };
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

    const ID: &str = "7B99E94A-E9FD-5412-A882-9719E66841CE";
    const ENTRY: &str = "a54b8078-cfd0-4b42-93e5-d9eb86813b2d";
    const KEY: &str = "FF697A08-2161-509C-B385-EB8BD2B5D294";

    fn web() -> Uri {
        format!("/api/reading/sessions/{ID}?signed=1")
            .parse()
            .unwrap()
    }

    fn mobile(id: &str) -> Uri {
        format!("/api/v1/books/{id}/progress").parse().unwrap()
    }

    fn envelope(data: Value) -> Value {
        json!({"key":KEY,"hash":"09af".repeat(16),"data":data})
    }

    fn page() -> Value {
        json!({"progressPages":0,"progressSeconds":null,"progressPercent100":null})
    }

    fn parse(uri: &Uri, body: Value) -> Option<Command> {
        command(uri, body.to_string().as_bytes())
    }

    #[test]
    fn separates_version_preserving_omissions_and_clears() {
        let cmd = parse(
            &web(),
            json!({"data":{"expectedVersion":i32::MAX,
            "progressSeconds":i32::MAX,"progressPages":null}}),
        )
        .unwrap();
        assert_eq!(cmd.session_id, parse_uuid(ID));
        assert!(cmd.book_id.is_none() && cmd.key.is_none() && cmd.hash.is_none());
        assert_eq!(cmd.expected_version, Some(i32::MAX));
        assert_eq!(
            cmd.progress,
            json!({"progressSeconds":i32::MAX,"progressPages":null})
        );
        for patch in [
            json!({"progressPercent100":10000}),
            json!({"progressSeconds":null}),
            json!({"progressPages":0,"progressSeconds":1,"progressPercent100":0}),
        ] {
            let cmd = parse(&web(), json!({"data":patch})).unwrap();
            assert_eq!(cmd.expected_version, None);
            assert_eq!(cmd.progress, patch);
        }
    }

    #[test]
    fn requires_exact_objects_and_bounded_integers() {
        for body in [
            r#"{"data":{"progressPages":1,"progressPages":null}}"#,
            r#"{"data":{"progressPages":1},"data":{"progressPages":2}}"#,
            r#"{"data":[1,2,3,4]}"#,
            r#"[{"progressPages":1},null,null]"#,
            r#"{"data":{"progressPages":1},"hash":null}"#,
            r#"{"data":{"progressPages":1},"key":null}"#,
            r#"{"data":{"progressPages":1},"userId":"other"}"#,
            r#"{"data":{"progressPages":1.0}}"#,
        ] {
            assert!(command(&web(), body.as_bytes()).is_none(), "{body}");
        }
        for data in [
            json!({}),
            json!({"expectedVersion":1}),
            json!({"progressPages":-1}),
            json!({"progressSeconds":2147483648_i64}),
            json!({"progressPercent100":10001}),
            json!({"progressPercent100":-1}),
            json!({"progressPages":"2"}),
            json!({"progressSeconds":false}),
            json!({"progressPercent100":1.2}),
            json!({"progressPages":2,"startedOn":null}),
            json!({"progressPages":2,"editionId":3}),
            json!({"progressPages":2,"progressPercent":1}),
        ] {
            assert!(parse(&web(), json!({"data":data})).is_none(), "{data}");
        }
        for version in [
            Value::Null,
            json!(0),
            json!(-1),
            json!(1.5),
            json!("1"),
            json!(2147483648_i64),
        ] {
            assert!(
                parse(
                    &web(),
                    json!({"data":{"progressPages":1,"expectedVersion":version}})
                )
                .is_none()
            );
        }
    }

    #[test]
    fn mobile_requires_one_unit_and_two_explicit_clears() {
        let path = mobile("2147483647");
        for (field, limit) in [
            ("progressPages", 1_000_000),
            ("progressSeconds", 10_000_000),
        ] {
            let mut data =
                json!({"progressPages":null,"progressSeconds":null,"progressPercent100":null});
            for n in [0, limit] {
                data[field] = json!(n);
                let cmd = parse(&path, envelope(data.clone())).unwrap();
                assert_eq!(cmd.progress, data);
                assert_eq!(cmd.book_id, Some(i32::MAX));
                assert!(cmd.session_id.is_none());
                assert_eq!(cmd.key, parse_uuid(KEY));
                assert_eq!(cmd.hash, Some("09af".repeat(16)));
            }
            for invalid in [json!(-1), json!(limit + 1), Value::Null] {
                data[field] = invalid;
                assert!(parse(&path, envelope(data.clone())).is_none());
            }
        }
        let mut data = page();
        data["expectedVersion"] = json!(1);
        let cmd = parse(&path, envelope(data.clone())).unwrap();
        assert_eq!(cmd.expected_version, Some(1));
        assert_eq!(cmd.progress, page());
        for field in ["progressPages", "progressSeconds", "progressPercent100"] {
            let mut missing = data.clone();
            missing.as_object_mut().unwrap().remove(field);
            assert!(parse(&path, envelope(missing)).is_none());
        }
        for field in ["progressSeconds", "progressPercent100"] {
            let mut extra = data.clone();
            extra[field] = json!(0);
            assert!(parse(&path, envelope(extra)).is_none());
        }
    }

    #[test]
    fn rejects_mixed_envelopes_and_noncanonical_ids() {
        let body = envelope(page());
        assert!(parse(&web(), body.clone()).is_none());
        assert!(parse(&mobile("1"), json!({"data":page()})).is_none());
        for id in ["0", "-1", "+1", "01", "%31", "1.0", "2147483648", ID] {
            assert!(parse(&mobile(id), body.clone()).is_none());
        }
        for (field, bad) in [
            ("key", KEY.replace('-', "")),
            ("hash", "F".repeat(64)),
            ("hash", "g".repeat(64)),
            ("hash", "a".repeat(63)),
        ] {
            let mut wrong = body.clone();
            wrong[field] = json!(bad);
            assert!(parse(&mobile("1"), wrong.clone()).is_none());
            wrong.as_object_mut().unwrap().remove(field);
            assert!(parse(&mobile("1"), wrong).is_none());
        }
    }

    fn session() -> Value {
        json!({"id":ID.to_lowercase(),"entryId":ENTRY,"startedOn":"2024-02-29",
            "finishedOn":null,"finishPrecision":3,"pausedOn":null,"editionId":42,
            "progressPages":null,"progressSeconds":123,"progressPercent":0.29,"version":8})
    }

    fn web_command() -> Command {
        parse(
            &web(),
            json!({"data":{"expectedVersion":7,"progressPages":null,
            "progressPercent100":29}}),
        )
        .unwrap()
    }

    async fn expect_json(reply: Response, status: u16, expected: Value) {
        assert_eq!(reply.status(), status);
        assert!(!reply.headers().contains_key("x-kamille-write"));
        assert_eq!(
            to_bytes(reply.into_body(), 8192).await.unwrap(),
            expected.to_string()
        );
    }

    #[tokio::test]
    async fn checks_the_whole_open_session_and_requested_changes() {
        let cmd = web_command();
        expect_json(checked_reply(&cmd, session()).unwrap(), 200, session()).await;
        for (field, bad) in [
            ("id", json!(ID)),
            ("id", json!(ENTRY)),
            ("entryId", json!(ENTRY.to_uppercase())),
            ("entryId", json!("invalid")),
            ("startedOn", json!("2023-02-29")),
            ("pausedOn", json!("0000-01-01")),
            ("pausedOn", json!("2026-1-01")),
            ("finishedOn", json!("2026-01-01")),
            ("finishPrecision", json!(4)),
            ("editionId", json!(2147483648_i64)),
            ("progressPages", json!(0)),
            ("progressSeconds", json!(-1)),
            ("progressSeconds", json!(2.5)),
            ("progressPercent", json!(0.28)),
            ("progressPercent", Value::Null),
            ("version", json!(7)),
            ("version", json!(9)),
            ("version", json!(2147483648_i64)),
            ("userId", Value::Null),
        ] {
            let mut wrong = session();
            wrong[field] = bad;
            assert!(checked_reply(&cmd, wrong).is_none(), "{field}");
        }
        for key in session().as_object().unwrap().keys() {
            let mut missing = session();
            let fields = missing.as_object_mut().unwrap();
            fields.remove(key);
            fields.insert("other".into(), Value::Null);
            assert!(checked_reply(&cmd, missing).is_none(), "{key}");
        }
        let partial = parse(&web(), json!({"data":{"progressSeconds":123}})).unwrap();
        for percent in [json!(0), json!(100), json!(99.99), Value::Null] {
            let mut snapshot = session();
            snapshot["progressPercent"] = percent;
            assert!(checked_reply(&partial, snapshot).is_some());
        }
        for (field, bad) in [
            ("progressSeconds", json!(124)),
            ("progressPercent", json!(100.01)),
            ("progressPercent", json!(1.001)),
            ("progressPercent", json!("0.29")),
            ("version", json!(1)),
        ] {
            let mut wrong = session();
            wrong[field] = bad;
            assert!(checked_reply(&partial, wrong).is_none());
        }
        let clear = parse(&web(), json!({"data":{"progressPercent100":null}})).unwrap();
        assert!(checked_reply(&clear, session()).is_none());
        let mut cleared = session();
        cleared["progressPercent"] = Value::Null;
        assert!(checked_reply(&clear, cleared).is_some());
    }

    #[tokio::test]
    async fn mobile_accepts_only_exact_receipts() {
        let cmd = parse(&mobile("1"), envelope(page())).unwrap();
        for replayed in [false, true] {
            let receipt = json!({"status":200,"result":null,"replayed":replayed});
            expect_json(
                checked_reply(&cmd, receipt.clone()).unwrap(),
                200,
                receipt.clone(),
            )
            .await;
            for (field, bad) in [
                ("status", json!(201)),
                ("result", json!({"id":ID})),
                ("replayed", json!(1)),
                ("extra", Value::Null),
            ] {
                let mut wrong = receipt.clone();
                wrong[field] = bad;
                assert!(checked_reply(&cmd, wrong).is_none());
            }
        }
        assert!(checked_reply(&cmd, json!({"status":200,"replayed":true})).is_none());
        assert!(checked_reply(&cmd, session()).is_none());
    }

    #[tokio::test]
    async fn only_exact_markers_can_retain_a_claim() {
        let cmd = web_command();
        let phone = parse(&mobile("1"), envelope(page())).unwrap();
        let conflict = json!({"code":"version_conflict"});
        expect_json(
            checked_reply(&cmd, conflict.clone()).unwrap(),
            409,
            conflict.clone(),
        )
        .await;
        let unversioned = parse(&web(), json!({"data":page()})).unwrap();
        assert!(checked_reply(&unversioned, conflict.clone()).is_none());
        let marker = json!({"code":"unexecuted"});
        for reply in [
            checked_reply(&cmd, marker.clone()).unwrap(),
            checked_reply(&phone, marker.clone()).unwrap(),
        ] {
            assert_eq!(reply.status(), 204);
            assert_eq!(reply.headers()["x-kamille-write"], "unexecuted");
            assert!(to_bytes(reply.into_body(), 0).await.unwrap().is_empty());
        }
        assert!(checked_reply(&phone, conflict.clone()).is_none());
        for mut value in [marker, conflict] {
            value["current"] = Value::Null;
            assert!(checked_reply(&cmd, value).is_none());
        }
        for mobile in [true, false] {
            for (state, status, code) in [
                (Some("K0001"), 409, "replay"),
                (Some("K0004"), 404, "not_found"),
                (Some("22023"), 400, "bad_request"),
                (Some("K0005"), 500, "internal_error"),
                (Some("K0007"), 500, "internal_error"),
                (Some("57014"), 500, "internal_error"),
                (None, 500, "internal_error"),
            ] {
                expect_json(failure(state, mobile), status, json!({"code":code})).await;
            }
        }
        for state in ["K0002", "K0006", "K0007"] {
            expect_json(
                failure(Some(state), false),
                500,
                json!({"code":"internal_error"}),
            )
            .await;
        }
        for (state, code) in [
            ("K0002", "idempotency_key_reused"),
            ("K0006", "not_reading"),
        ] {
            expect_json(failure(Some(state), true), 409, json!({"code":code})).await;
        }
    }

    #[tokio::test]
    async fn only_bounded_writes_with_raw_ids_reach_the_closed_pool() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = routes().with_state(pool).layer(Extension(VerifiedWrite {
            user_id: "fixture".into(),
            operation_id: parse_uuid(ENTRY).unwrap(),
        }));
        let patch = json!({"data":page()}).to_string();
        let put = envelope(page()).to_string();
        for (method, path, body, status) in [
            ("PATCH", web(), patch.clone(), 500),
            ("PUT", mobile("1"), put.clone(), 500),
            ("PATCH", mobile("1"), put, 405),
            ("PUT", web(), patch.clone(), 405),
            (
                "PATCH",
                web()
                    .to_string()
                    .replace(ID, &ID.replace('-', ""))
                    .parse()
                    .unwrap(),
                patch.clone(),
                400,
            ),
            (
                "PATCH",
                web().to_string().replacen('7', "%37", 1).parse().unwrap(),
                patch.clone(),
                400,
            ),
            ("PATCH", web(), format!("{patch:8193}"), 413),
        ] {
            let req = Request::builder()
                .method(method)
                .uri(path)
                .body(Body::from(body))
                .unwrap();
            let reply = app.clone().oneshot(req).await.unwrap();
            assert_eq!(reply.status(), status);
            assert!(!reply.headers().contains_key("x-kamille-write"));
        }
    }
}
