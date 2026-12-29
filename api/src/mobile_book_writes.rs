//! Keyed mobile changes to books, Goodreads previews and music sharing. Bun
//! resolves catalogue books, signs uploads and presents every answer. Only
//! receipts and refusal codes leave this service.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{delete, patch, post, put},
};
use chrono::NaiveDate;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{database::PREPARE, mutations::mobile_key, parse_uuid, write_auth::VerifiedWrite};

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/books/{id}/status", put(write))
        .route("/api/v1/books/{id}/reads/{readId}", patch(write))
        .route("/api/v1/books/imports/uploads", post(write))
        .route("/api/v1/books/imports/{id}", delete(write))
        .route("/api/v1/books/imports/{id}/rows/{rowId}", patch(write))
        .route("/api/v1/music/feed-sharing", patch(write))
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    data: T,
    key: String,
    hash: String,
}

/// Nullable fields are plain values, so leaving one out is an error.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct StatusInput {
    book_id: Value,
    status: String,
    date: Value,
    today: String,
    expected_version: Option<i32>,
}

/// The sparse object goes to SQL, where null clears and missing preserves.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ReadInput {
    started_on: Option<String>,
    finished_on: Option<String>,
    paused_on: Option<String>,
    finish_precision: Option<i32>,
    expected_version: Option<i32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct MatchInput {
    hardcover_book_id: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SharingInput {
    kind: String,
}

struct Shelf {
    book: i32,
    book_id: Option<Uuid>,
    status: String,
    date: Option<NaiveDate>,
    today: NaiveDate,
    expected_version: Option<i32>,
}

enum Change {
    Status(Shelf),
    Read {
        book: i32,
        read: Uuid,
        data: Value,
    },
    Import {
        action: &'static str,
        id: Uuid,
        data: Value,
    },
    Sharing(String),
}

struct Command {
    change: Change,
    key: Uuid,
    hash: String,
}

fn number(raw: &str, max: i32) -> Option<i32> {
    let id = raw.parse::<i32>().ok()?;
    ((1..=max).contains(&id) && id.to_string() == raw).then_some(id)
}

fn day(raw: &str) -> Option<NaiveDate> {
    let date = raw.parse::<NaiveDate>().ok()?;
    (date.to_string() == raw && ("1900-01-01"..="2100-12-31").contains(&raw)).then_some(date)
}

/// Decode the signed bytes, so a repeated field is an error.
fn typed<T: DeserializeOwned>(body: &[u8]) -> Option<T> {
    Some(serde_json::from_slice::<Envelope<T>>(body).ok()?.data)
}

fn read_data(body: &[u8], data: Value) -> Option<Value> {
    let input: ReadInput = typed(body)?;
    let fields = data.as_object()?;
    // Only a day can be null, and a version alone changes nothing.
    let changes = fields.keys().any(|k| k != "expectedVersion");
    if !changes
        || ["finishPrecision", "expectedVersion"]
            .iter()
            .any(|k| fields.get(*k).is_some_and(Value::is_null))
        || !matches!(input.finish_precision, None | Some(1..=3))
        || !matches!(input.expected_version, None | Some(1..))
        || [&input.started_on, &input.finished_on, &input.paused_on]
            .into_iter()
            .flatten()
            .any(|raw| day(raw).is_none())
    {
        return None;
    }
    Some(data)
}

fn status_data(book: i32, body: &[u8], data: &Value) -> Option<Shelf> {
    if data.get("expectedVersion").is_some_and(Value::is_null) {
        return None;
    }
    let input: StatusInput = typed(body)?;
    let book_id = match input.book_id {
        Value::Null => None,
        Value::String(raw) => Some(parse_uuid(&raw).filter(|id| id.to_string() == raw)?),
        _ => return None,
    };
    let date = match input.date {
        Value::Null => None,
        Value::String(raw) => Some(day(&raw)?),
        _ => return None,
    };
    if !matches!(
        input.status.as_str(),
        "want_to_read" | "currently_reading" | "read" | "paused" | "did_not_finish"
    ) || !matches!(input.expected_version, None | Some(1..))
        || (book_id.is_some() && input.expected_version.is_some())
    {
        return None;
    }
    Some(Shelf {
        book,
        book_id,
        status: input.status,
        date,
        today: day(&input.today)?,
        expected_version: input.expected_version,
    })
}

fn command(method: &Method, uri: &Uri, body: &[u8]) -> Option<Command> {
    // Serde also reads a struct from an array, which the gateway never sends.
    let Envelope::<Value> { data, key, hash } = serde_json::from_slice(body).ok()?;
    if !body.trim_ascii_start().starts_with(b"{") || !data.is_object() {
        return None;
    }
    let parts = uri.path().split('/').collect::<Vec<_>>();
    let change = match (method, parts.as_slice()) {
        (&Method::PUT, ["", "api", "v1", "books", id, "status"]) => {
            Change::Status(status_data(number(id, i32::MAX)?, body, &data)?)
        }
        (&Method::PATCH, ["", "api", "v1", "books", id, "reads", read]) => Change::Read {
            book: number(id, i32::MAX)?,
            read: parse_uuid(read)?,
            data: read_data(body, data)?,
        },
        (&Method::POST, ["", "api", "v1", "books", "imports", "uploads"]) => {
            let mut data = crate::import_upload::upload(&serde_json::to_vec(&data).ok()?)
                .filter(|v| *v == data)?;
            let raw = data.as_object_mut()?.remove("id")?;
            let id = parse_uuid(raw.as_str()?).filter(|id| raw == id.to_string())?;
            Change::Import {
                action: "upload",
                id,
                data,
            }
        }
        (&Method::DELETE, ["", "api", "v1", "books", "imports", id]) if data == json!({}) => {
            Change::Import {
                action: "delete",
                id: parse_uuid(id)?,
                data,
            }
        }
        (&Method::PATCH, ["", "api", "v1", "books", "imports", id, "rows", row]) => {
            let row = number(row, 1_000_000)?;
            let MatchInput { hardcover_book_id } = typed(body)?;
            if !hardcover_book_id.is_null()
                && !hardcover_book_id
                    .as_i64()
                    .is_some_and(|n| (1..=i64::from(i32::MAX)).contains(&n))
            {
                return None;
            }
            Change::Import {
                action: "match",
                id: parse_uuid(id)?,
                data: json!({"rowNumber":row,"hardcoverBookId":hardcover_book_id}),
            }
        }
        (&Method::PATCH, ["", "api", "v1", "music", "feed-sharing"]) => {
            let SharingInput { kind } = typed(body)?;
            if !matches!(kind.as_str(), "playlist" | "liked") {
                return None;
            }
            Change::Sharing(kind)
        }
        _ => return None,
    };
    Some(Command {
        change,
        key: mobile_key(&key, &hash)?,
        hash,
    })
}

impl Command {
    /// The refusals this change can come back with, and their status.
    fn refusal(&self, code: &str) -> Option<StatusCode> {
        const CONFLICT: Option<StatusCode> = Some(StatusCode::CONFLICT);
        const MISSING: Option<StatusCode> = Some(StatusCode::NOT_FOUND);
        match (&self.change, code) {
            (_, "idempotency_key_reused") => CONFLICT,
            (Change::Status(_) | Change::Read { .. }, "not_found") => MISSING,
            (Change::Status(shelf), "version_conflict") if shelf.expected_version.is_some() => {
                CONFLICT
            }
            (Change::Status(shelf), "finish_day_needed")
                if shelf.status == "read" && shelf.date.is_none() =>
            {
                CONFLICT
            }
            (Change::Status(shelf), "removed") if shelf.expected_version.is_none() => CONFLICT,
            (Change::Read { .. }, "read_not_found") => MISSING,
            (Change::Read { data, .. }, "version_conflict")
                if data.get("expectedVersion").is_some() =>
            {
                CONFLICT
            }
            (Change::Read { data, .. }, "not_finished")
                if data.get("finishPrecision").is_some() =>
            {
                CONFLICT
            }
            (Change::Read { data, .. }, "not_paused") if data["pausedOn"].is_string() => CONFLICT,
            (Change::Read { .. }, "read_in_progress" | "duplicate_read") => CONFLICT,
            (Change::Import { action, .. }, _) => match (*action, code) {
                ("delete", "not_found") | ("match", "row_not_found") => MISSING,
                ("delete", "import_running") | ("match", "unreadable_row" | "closed") => CONFLICT,
                _ => None,
            },
            (Change::Sharing(_), "not_connected") => MISSING,
            _ => None,
        }
    }

    fn receipt(&self, value: &Value) -> Option<()> {
        let replayed = value.get("replayed")?.as_bool()?;
        let (status, result) = match &self.change {
            // Moving a book is 200. Adding one from the catalogue is 201,
            // and so can be the first answer that a repeat gets.
            Change::Status(shelf) => {
                let status = value.get("status")?.as_u64()?;
                if status != 200 && !(status == 201 && (replayed || shelf.book_id.is_some())) {
                    return None;
                }
                (status, Value::Null)
            }
            Change::Import {
                action: "upload",
                id,
                ..
            } => {
                let saved = value["result"]["id"].as_str().and_then(parse_uuid)?;
                if !replayed && saved != *id {
                    return None;
                }
                (201, json!({"id":saved}))
            }
            Change::Import {
                action: "delete", ..
            } => (204, Value::Null),
            _ => (200, Value::Null),
        };
        (*value == json!({"status":status,"result":result,"replayed":replayed})).then_some(())
    }

    fn reply(&self, value: Value) -> Option<Response> {
        if value == json!({"code":"unexecuted"}) {
            // Matching and deleting never leave anything to Bun.
            if matches!(
                self.change,
                Change::Import {
                    action: "match" | "delete",
                    ..
                } | Change::Sharing(_)
            ) {
                return None;
            }
            return Some(
                (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response(),
            );
        }
        if let Some(code) = value.get("code") {
            let status = self.refusal(code.as_str()?)?;
            return (value.as_object()?.len() == 1).then(|| (status, Json(value)).into_response());
        }
        self.receipt(&value)?;
        Some(Json(value).into_response())
    }
}

fn failure(state: Option<&str>) -> Response {
    let (status, code) = match state {
        Some("22023") => (StatusCode::BAD_REQUEST, "invalid"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        _ => {
            tracing::error!(
                sql_state = state.unwrap_or("unavailable"),
                "private mobile book write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":code}))).into_response()
}

async fn write(
    State(pool): State<PgPool>,
    Extension(v): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&method, &uri, &body) else {
        return failure(Some("22023"));
    };
    // Writer readiness requires READ COMMITTED.
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let statement = match &cmd.change {
        Change::Status(_) => {
            "SELECT public.kamille_api_set_book_status($1,$2,$5,$6,$7,$8,$9,$10,$3,$4)"
        }
        Change::Read { .. } => "SELECT public.kamille_api_correct_read($1,$2,$5,$6,$7,$3,$4)",
        Change::Import { .. } => {
            "SELECT public.kamille_api_mobile_book_import($1,$2,$5,$6,$7,$3,$4)"
        }
        Change::Sharing(_) => "SELECT public.kamille_api_mobile_music_sharing($1,$2,$5,$3,$4)",
    };
    let query = sqlx::query_scalar::<_, Value>(statement)
        .bind(v.user_id)
        .bind(v.operation_id)
        .bind(cmd.key)
        .bind(&cmd.hash);
    let query = match &cmd.change {
        Change::Status(shelf) => query
            .bind(shelf.book)
            .bind(shelf.book_id)
            .bind(&shelf.status)
            .bind(shelf.date)
            .bind(shelf.today)
            .bind(shelf.expected_version),
        Change::Read { book, read, data } => query.bind(book).bind(read).bind(data),
        Change::Import { action, id, data } => query.bind(action).bind(id).bind(data),
        Change::Sharing(kind) => query.bind(kind),
    };
    let reply = match query.persistent(*PREPARE).fetch_one(&mut *tx).await {
        Ok(value) => cmd.reply(value),
        Err(error) => {
            let state = error.as_database_error().and_then(|e| e.code());
            if tx.rollback().await.is_err() {
                return failure(None);
            }
            return failure(state.as_deref());
        }
    };
    let Some(reply) = reply else {
        let _ = tx.rollback().await;
        return failure(None);
    };
    // Refusals and handoffs keep the operation claim without a receipt.
    if tx.commit().await.is_err() {
        return failure(None);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "FF697A08-2161-509C-B385-EB8BD2B5D294";
    const ID: &str = "a54b8078-cfd0-4b42-93e5-d9eb86813b2d";

    fn parse(method: Method, path: &str, data: Value) -> Option<Command> {
        let body = json!({"data":data,"key":KEY,"hash":"09af".repeat(16)}).to_string();
        command(&method, &path.parse().unwrap(), body.as_bytes())
    }

    fn status(data: Value) -> Option<Command> {
        parse(Method::PUT, "/api/v1/books/27/status?x=1", data)
    }

    fn read(data: Value) -> Option<Command> {
        parse(Method::PATCH, &format!("/api/v1/books/27/reads/{ID}"), data)
    }

    fn row(path: &str, data: Value) -> Option<Command> {
        parse(
            Method::PATCH,
            &format!("/api/v1/books/imports/{ID}/rows/{path}"),
            data,
        )
    }

    fn code(cmd: &Command, code: &str) -> Option<u16> {
        cmd.reply(json!({"code":code})).map(|r| r.status().as_u16())
    }

    #[test]
    fn a_status_names_every_field_and_a_version_never_adds() {
        let base = json!({"bookId":ID,"status":"read","date":null,"today":"2024-02-29"});
        assert!(status(base.clone()).is_some());
        for (field, bad) in [
            ("bookId", json!(ID.to_uppercase())),
            ("bookId", json!(27)),
            ("status", json!("ignored")),
            ("status", json!("reading")),
            ("date", json!("2023-02-29")),
            ("date", json!("1899-12-31")),
            ("today", Value::Null),
            ("expectedVersion", Value::Null),
            ("expectedVersion", json!(0)),
            // Only one of a new book and a version of the present one.
            ("expectedVersion", json!(3)),
            ("userId", json!("other")),
        ] {
            let mut data = base.clone();
            data[field] = bad;
            assert!(status(data).is_none(), "{field}");
        }
        for field in ["bookId", "status", "date", "today"] {
            let mut data = base.clone();
            data.as_object_mut().unwrap().remove(field);
            assert!(status(data).is_none());
        }
        for path in ["0", "01", "2147483648", "%31", ID] {
            let path = format!("/api/v1/books/{path}/status");
            assert!(parse(Method::PUT, &path, base.clone()).is_none());
        }
        assert!(parse(Method::POST, "/api/v1/books/27/status", base).is_none());
    }

    #[test]
    fn status_receipts_and_refusals_depend_on_what_was_asked() {
        let ok = |status: u16, replayed: bool| json!({"status":status,"result":null,"replayed":replayed});
        let moved = status(
            json!({"bookId":null,"status":"read","date":null,"today":"2024-02-29","expectedVersion":3}),
        )
        .unwrap();
        assert!(moved.reply(ok(200, false)).is_some());
        assert!(moved.reply(ok(201, false)).is_none());
        assert!(moved.reply(ok(201, true)).is_some());
        assert!(moved.reply(ok(204, true)).is_none());
        assert!(
            moved
                .reply(json!({"status":200,"result":{"id":ID},"replayed":false}))
                .is_none()
        );
        assert_eq!(code(&moved, "version_conflict"), Some(409));
        assert_eq!(code(&moved, "finish_day_needed"), Some(409));
        assert_eq!(code(&moved, "removed"), None);
        assert_eq!(code(&moved, "not_found"), Some(404));
        assert_eq!(code(&moved, "unexecuted"), Some(204));
        let added =
            status(json!({"bookId":ID,"status":"paused","date":"2024-02-01","today":"2024-02-29"}))
                .unwrap();
        assert!(added.reply(ok(201, false)).is_some());
        assert_eq!(code(&added, "version_conflict"), None);
        assert_eq!(code(&added, "finish_day_needed"), None);
        assert_eq!(code(&added, "removed"), Some(409));
        assert_eq!(code(&added, "read_not_found"), None);
        assert!(added.reply(json!({"code":"removed","x":1})).is_none());
    }

    #[test]
    fn a_correction_keeps_the_sparse_object() {
        let data = json!({"finishedOn":null,"startedOn":"2021-01-01","expectedVersion":4});
        let Some(Command {
            change: Change::Read { data: kept, .. },
            ..
        }) = read(data.clone())
        else {
            panic!("expected a correction");
        };
        assert_eq!(kept, data);
        for bad in [
            json!({}),
            json!([]),
            json!({"expectedVersion":4}),
            json!({"finishPrecision":null}),
            json!({"finishPrecision":0}),
            json!({"finishPrecision":4}),
            json!({"pausedOn":"2024-2-1"}),
            json!({"startedOn":"2101-01-01"}),
            json!({"startedOn":null,"progressPages":3}),
            json!({"startedOn":null,"expectedVersion":1.5}),
        ] {
            assert!(read(bad.clone()).is_none(), "{bad}");
        }
        let repeated = format!(
            r#"{{"data":{{"startedOn":null,"startedOn":"2021-01-01"}},"key":"{KEY}","hash":"{}"}}"#,
            "09af".repeat(16)
        );
        let path = format!("/api/v1/books/27/reads/{ID}").parse().unwrap();
        assert!(command(&Method::PATCH, &path, repeated.as_bytes()).is_none());
        let cmd = read(json!({"startedOn":null})).unwrap();
        assert_eq!(code(&cmd, "read_not_found"), Some(404));
        assert_eq!(code(&cmd, "duplicate_read"), Some(409));
        for absent in ["version_conflict", "not_finished", "not_paused", "removed"] {
            assert_eq!(code(&cmd, absent), None);
        }
    }

    #[test]
    fn a_match_takes_its_row_from_the_signed_path() {
        let cmd = row("12", json!({"hardcoverBookId":null})).unwrap();
        let Change::Import { action, data, .. } = &cmd.change else {
            panic!("expected a match");
        };
        assert_eq!(*action, "match");
        assert_eq!(*data, json!({"rowNumber":12,"hardcoverBookId":null}));
        assert_eq!(code(&cmd, "row_not_found"), Some(404));
        assert_eq!(code(&cmd, "closed"), Some(409));
        for unknown in ["not_found", "import_running", "unexecuted"] {
            assert_eq!(code(&cmd, unknown), None);
        }
        assert!(row("12", json!({"hardcoverBookId":7})).is_some());
        for path in ["0", "012", "1000001", "x"] {
            assert!(row(path, json!({"hardcoverBookId":7})).is_none());
        }
        for bad in [
            json!({}),
            json!({"hardcoverBookId":0}),
            json!({"hardcoverBookId":2147483648_i64}),
            json!({"hardcoverBookId":"7"}),
            json!({"hardcoverBookId":7,"rowNumber":13}),
        ] {
            assert!(row("12", bad).is_none());
        }
    }

    #[test]
    fn an_upload_confirms_its_own_id_and_repeats_the_first() {
        let path = "/api/v1/books/imports/uploads";
        let data = json!({"id":ID,"sizeBytes":12,"day":"2024/02/29","bucket":"test","region":"us",
            "httpBase":"https://files.example.test/","cdnBase":null});
        let cmd = parse(Method::POST, path, data.clone()).unwrap();
        let reply = |id: &str, replayed: bool| {
            cmd.reply(json!({"status":201,"result":{"id":id},"replayed":replayed}))
                .is_some()
        };
        let other = "7d7a6f9c-7ed0-4d0b-9c1d-3ba0c0f7a0b1";
        assert!(reply(ID, false) && reply(other, true));
        assert!(!reply(other, false) && !reply("x", true));
        assert_eq!(code(&cmd, "unexecuted"), Some(204));
        for (field, bad) in [
            ("sizeBytes", json!(10_485_761)),
            ("day", json!("2023/02/29")),
            ("id", json!(ID.to_uppercase())),
            ("key", json!("users/other/file")),
        ] {
            let mut other = data.clone();
            other[field] = bad;
            assert!(parse(Method::POST, path, other).is_none());
        }
    }

    #[test]
    fn removals_and_sharing_accept_nothing_more() {
        let path = format!("/api/v1/books/imports/{ID}");
        let cmd = parse(Method::DELETE, &path, json!({})).unwrap();
        assert_eq!(code(&cmd, "import_running"), Some(409));
        assert_eq!(code(&cmd, "not_found"), Some(404));
        assert_eq!(code(&cmd, "unexecuted"), None);
        assert!(parse(Method::DELETE, &path, json!({"id":ID})).is_none());
        let path = "/api/v1/music/feed-sharing";
        let cmd = parse(Method::PATCH, path, json!({"kind":"liked"})).unwrap();
        assert_eq!(code(&cmd, "not_connected"), Some(404));
        assert_eq!(code(&cmd, "unexecuted"), None);
        for bad in [
            json!({"kind":"hevy"}),
            json!({"kind":"liked","enabled":false}),
        ] {
            assert!(parse(Method::PATCH, path, bad).is_none());
        }
    }

    #[test]
    fn only_a_reused_key_is_told_apart_from_other_failures() {
        for (state, status) in [
            (Some("22023"), 400),
            (Some("K0001"), 409),
            (Some("K0002"), 409),
            (Some("23505"), 500),
            (None, 500),
        ] {
            let reply = failure(state);
            assert_eq!(reply.status(), status);
            assert!(!reply.headers().contains_key("x-kamille-write"));
        }
    }
}
