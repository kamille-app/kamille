//! Goodreads and StoryGraph previews and starts. No CSV, credentials or queue payloads.
//! The app's other import changes keep a receipt in `mobile_book_writes.rs`.
use crate::{database::PREPARE, parse_uuid, write_auth::VerifiedWrite};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::post,
};
use serde::{Deserialize, Serialize};
use serde_json::{Number, Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) const MAX_BODY: usize = 1_048_576;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/reading/imports", post(write))
        .route("/api/reading/imports/upload", post(write))
        .route("/api/reading/imports/{id}/match", post(write))
        .route("/api/reading/imports/{id}/confirm", post(write))
        .route("/api/v1/books/imports", post(write))
        .route("/api/v1/books/imports/{id}/start", post(write))
        .layer(DefaultBodyLimit::max(MAX_BODY))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Match {
    row_number: i32,
    hardcover_book_id: i32,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Export {
    id: String,
    file_bytes: u32,
    /// Only of StoryGraph. The website names no service for Goodreads.
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    rows: Vec<Row>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Row {
    row_number: u32,
    book_id: String,
    title: String,
    author: String,
    isbn10: Option<String>,
    isbn13: Option<String>,
    rating: Option<Number>,
    date_read: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    date_started: Option<String>,
    date_added: Option<String>,
    exclusive_shelf: String,
    review: Option<String>,
    spoiler: bool,
    private_notes: Option<String>,
    owned: bool,
    invalid_reason: Option<String>,
}

/// Half stars from 0.5 to 5.
fn stars(rating: &Number) -> bool {
    rating
        .as_f64()
        .is_some_and(|n| (0.5..=5.0).contains(&n) && (n * 2.0).fract() == 0.0)
}

impl Row {
    fn valid(&self, index: usize, storygraph: bool) -> bool {
        let own = if storygraph {
            self.book_id.is_empty()
                && self.rating.as_ref().is_none_or(stars)
                && (self.invalid_reason.is_some()
                    || matches!(
                        self.exclusive_shelf.as_str(),
                        "read" | "currently-reading" | "to-read" | "paused" | "did-not-finish"
                    ))
        } else {
            self.date_started.is_none()
                && self
                    .rating
                    .as_ref()
                    .is_none_or(|n| matches!(n.as_u64(), Some(1..=5)))
                && (self.invalid_reason.is_some()
                    || ((1..=20).contains(&self.book_id.len())
                        && self.book_id.bytes().all(|c| c.is_ascii_digit())))
        };
        own && self.row_number as usize == index + 2
            && [&self.date_read, &self.date_started, &self.date_added]
                .into_iter()
                .flatten()
                .all(|d| crate::training_week::web_date(d).is_ok())
            && (self.invalid_reason.is_some()
                || (!self.title.is_empty()
                    && !self.exclusive_shelf.is_empty()
                    && [&self.review, &self.private_notes]
                        .into_iter()
                        .flatten()
                        .all(|s| s.encode_utf16().count() <= 20_000)))
    }
}

struct Command {
    id: Uuid,
    action: &'static str,
    data: Value,
}

fn command(path: &str, body: &[u8]) -> Option<Command> {
    if matches!(
        path,
        "/api/reading/imports" | "/api/reading/imports/upload" | "/api/v1/books/imports"
    ) {
        let (action, mut data) = if path.ends_with("/upload") {
            ("upload", crate::import_upload::upload(body)?)
        } else {
            let export: Export = serde_json::from_slice(body).ok()?;
            let storygraph = match export.source.as_deref() {
                None => false,
                Some("storygraph") => true,
                _ => return None,
            };
            if !(1..=10_485_760).contains(&export.file_bytes)
                || export.rows.len() > 20_000
                || !export
                    .rows
                    .iter()
                    .enumerate()
                    .all(|(i, r)| r.valid(i, storygraph))
            {
                return None;
            }
            ("create", serde_json::to_value(export).ok()?)
        };
        if data != serde_json::from_slice::<Value>(body).ok()? {
            return None;
        }
        let raw = data.as_object_mut()?.remove("id")?;
        let id = parse_uuid(raw.as_str()?)?;
        if id.to_string() != raw.as_str()? {
            return None;
        }
        return Some(Command { id, action, data });
    }
    // The app starts an import that the website confirms.
    let (raw, suffix) = match path.strip_prefix("/api/v1/books/imports/") {
        Some(rest) => (rest.strip_suffix("/start")?, "confirm"),
        None => path
            .strip_prefix("/api/reading/imports/")?
            .split_once('/')?,
    };
    let id = parse_uuid(raw)?;
    let data: Value = serde_json::from_slice(body).ok()?;
    let action = match suffix {
        "confirm" if data == json!({}) => "confirm",
        "match" => {
            let pick: Match = serde_json::from_slice(body).ok()?;
            if pick.row_number < 1
                || pick.hardcover_book_id < 1
                || serde_json::to_value(pick).ok()? != data
            {
                return None;
            }
            "match"
        }
        _ => return None,
    };
    Some(Command { id, action, data })
}

fn valid_match(cmd: &Command, value: &Value) -> Option<()> {
    let counts = &value["counts"];
    let row = &value["row"];
    let kind = row["kind"].as_str()?;
    let total = ["new", "already", "unmatched", "invalid"]
        .into_iter()
        .try_fold(0u64, |n, k| n.checked_add(counts[k].as_u64()?))?;
    if value.as_object()?.len() != 2
        || counts.as_object()?.len() != 5
        || counts["total"].as_u64()? != total
        || !matches!(kind, "new" | "already")
        || counts[kind].as_u64()? == 0
        || row.as_object()?.len() != 10
        || row["rowNumber"] != cmd.data["rowNumber"]
        || !row["title"].is_string()
        || !row["author"].is_string()
        || !row["hasReview"].is_boolean()
        || !row.get("invalidReason")?.is_null()
        || !matches!(row.get("shelf")?, Value::Null)
            && !matches!(
                row["shelf"].as_str()?,
                "Read" | "Currently reading" | "Want to read" | "Paused" | "Did not finish"
            )
        || !row.get("rating")?.is_null() && !stars(row["rating"].as_number()?)
        || !matches!(row.get("customShelf")?, Value::Null | Value::String(_))
        || !matches!(row.get("finishedOn")?, Value::Null | Value::String(_))
    {
        return None;
    }
    Some(())
}

fn receipt(cmd: &Command, value: Value) -> Option<Response> {
    if matches!(cmd.action, "upload" | "create") {
        let status = match cmd.action {
            "upload" if value == json!({"code":"unexecuted"}) => {
                return Some(
                    (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response(),
                );
            }
            "create" if value == json!({"code":"upload_not_found"}) => StatusCode::NOT_FOUND,
            "create" if value == json!({"code":"import_running"}) => StatusCode::CONFLICT,
            _ if value == json!({"id":cmd.id}) => StatusCode::OK,
            _ => return None,
        };
        return Some((status, Json(value)).into_response());
    }
    if cmd.action == "confirm" {
        let started = value["started"].as_bool()?;
        if value != json!({"id":cmd.id,"started":started}) {
            return None;
        }
    } else if let Some(code) = value["code"].as_str() {
        let status = match code {
            "not_found" => StatusCode::NOT_FOUND,
            "closed" => StatusCode::CONFLICT,
            "invalid_row" | "no_rows" => StatusCode::BAD_REQUEST,
            _ => return None,
        };
        if value.as_object()?.len() != 1 {
            return None;
        }
        return Some((status, Json(value)).into_response());
    } else {
        valid_match(cmd, &value)?;
    }
    Some(Json(value).into_response())
}
fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "Goodreads write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}
async fn write(
    State(pool): State<PgPool>,
    Extension(v): Extension<VerifiedWrite>,
    uri: Uri,
    bytes: Bytes,
) -> Response {
    let Some(cmd) = command(uri.path(), &bytes) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_goodreads($1,$2,$3,$4,$5)")
            .bind(v.user_id)
            .bind(v.operation_id)
            .bind(cmd.action)
            .bind(cmd.id)
            .bind(&cmd.data)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await;
    let reply = match result {
        Ok(value) => receipt(&cmd, value),
        Err(e) => {
            let code = e.as_database_error().and_then(|e| e.code());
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
    if tx.commit().await.is_err() {
        return failure(None);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;
    const PATH: &str = "/api/reading/imports/c2a54e44-1ec7-47ab-bb13-07f425f014be/match";
    #[test]
    fn strict_commands() {
        for bad in [
            r#"{"rowNumber":0,"hardcoverBookId":1}"#,
            r#"{"rowNumber":1,"hardcoverBookId":2147483648}"#,
            r#"{"rowNumber":2,"hardcoverBookId":1,"id":"x"}"#,
            r#"{"rowNumber":1,"rowNumber":1,"hardcoverBookId":1}"#,
            "[1,1]",
            "{}",
        ] {
            assert!(command(PATH, bad.as_bytes()).is_none());
        }
        let confirm = PATH.replace("match", "confirm");
        assert!(command(&confirm, br#"{"started":true}"#).is_none());
        let cmd = command(&confirm, b"{}").unwrap();
        assert!(receipt(&cmd, json!({"id":cmd.id,"started":false})).is_some());
        assert!(receipt(&cmd, json!({"id":Uuid::nil(),"started":true})).is_none());
        let start = "/api/v1/books/imports/c2a54e44-1ec7-47ab-bb13-07f425f014be/start";
        assert_eq!(command(start, b"{}").unwrap().action, "confirm");
        assert!(command(start, br#"{"rowNumber":1,"hardcoverBookId":1}"#).is_none());
        for other in ["match", "confirm", "start/start"] {
            let path = start.replace("start", other);
            assert!(command(&path, br#"{"rowNumber":1,"hardcoverBookId":1}"#).is_none());
            assert!(command(&path, b"{}").is_none());
        }
    }
    #[test]
    fn strict_csv_projection() {
        let path = "/api/reading/imports";
        let mut export = json!({
            "id":"c2a54e44-1ec7-47ab-bb13-07f425f014be","fileBytes":52,
            "rows":[{"rowNumber":2,"bookId":"28","title":"A","author":"B","rating":5,
                "isbn10":null,"isbn13":null,"dateRead":"2024-02-29","dateAdded":null,
                "exclusiveShelf":"read","review":null,"privateNotes":null,"spoiler":false,
                "owned":true,"invalidReason":null}]
        });
        let parse = |v: &Value| command(path, &serde_json::to_vec(v).unwrap());
        let cmd = parse(&export).unwrap();
        let app = command(
            "/api/v1/books/imports",
            &serde_json::to_vec(&export).unwrap(),
        )
        .unwrap();
        assert_eq!((app.action, app.id), ("create", cmd.id));
        assert!(receipt(&cmd, json!({"id":cmd.id,"rows":[]})).is_none());
        assert!(receipt(&cmd, json!({"code":"unexecuted"})).is_none());
        for (k, v) in [
            ("rowNumber", json!(3)),
            ("dateRead", json!("2023-02-29")),
            ("rating", json!(6)),
            ("credential", json!("x")),
        ] {
            let mut bad = export.clone();
            bad["rows"][0][k] = v;
            assert!(parse(&bad).is_none());
        }
        for (k, v) in [("rating", json!(4.5)), ("dateStarted", json!("2024-02-01"))] {
            let mut bad = export.clone();
            bad["rows"][0][k] = v;
            assert!(parse(&bad).is_none());
        }
        export["rows"][0].as_object_mut().unwrap().remove("review");
        assert!(parse(&export).is_none());
    }
    #[test]
    fn storygraph_rows_have_their_own_rules() {
        let path = "/api/reading/imports";
        let export = json!({
            "id":"c2a54e44-1ec7-47ab-bb13-07f425f014be","fileBytes":52,"source":"storygraph",
            "rows":[{"rowNumber":2,"bookId":"","title":"A","author":"B, C","rating":4.5,
                "isbn10":null,"isbn13":"9780441478125","dateRead":"2024-02-29",
                "dateStarted":"2024-02-01","dateAdded":null,"exclusiveShelf":"read","review":null,
                "privateNotes":null,"spoiler":false,"owned":true,"invalidReason":null}]
        });
        let parse = |v: &Value| command(path, &serde_json::to_vec(v).unwrap());
        let cmd = parse(&export).unwrap();
        assert_eq!(
            (cmd.action, &cmd.data["source"]),
            ("create", &json!("storygraph"))
        );
        for (k, v) in [
            ("rating", json!(5)),
            ("rating", json!(0.5)),
            ("exclusiveShelf", json!("did-not-finish")),
        ] {
            let mut good = export.clone();
            good["rows"][0][k] = v;
            assert!(parse(&good).is_some());
        }
        for (k, v) in [
            ("bookId", json!("28")),
            ("rating", json!(4.25)),
            ("rating", json!(0)),
            ("rating", json!(5.5)),
            ("dateStarted", json!("2023-02-29")),
            ("dateStarted", json!(null)),
            ("exclusiveShelf", json!("owned")),
        ] {
            let mut bad = export.clone();
            bad["rows"][0][k] = v;
            assert!(parse(&bad).is_none());
        }
        for source in [json!("goodreads"), json!("letterboxd"), json!(null)] {
            let mut bad = export.clone();
            bad["source"] = source;
            assert!(parse(&bad).is_none());
        }
    }
    #[test]
    fn only_return_the_expected_public_preview() {
        let cmd = command(PATH, br#"{"rowNumber":1,"hardcoverBookId":23}"#).unwrap();
        let value = json!({"counts":{"total":1,"new":1,"already":0,"invalid":0,"unmatched":0},"row":{
        "kind":"new","title":"X","author":"Y","rowNumber":1,"rating":null,"shelf":"Read","customShelf":null,"finishedOn":null,"hasReview":true,"invalidReason":null}});
        assert!(receipt(&cmd, value.clone()).is_some());
        let mut half = value.clone();
        half["row"]["rating"] = json!(3.5);
        half["row"]["shelf"] = json!("Did not finish");
        assert!(receipt(&cmd, half).is_some());
        for (key, other) in [
            ("rating", json!(3.25)),
            ("shelf", json!("Ignored")),
            ("rowNumber", json!(3)),
            ("review", json!("secret")),
            ("title", json!({})),
            ("kind", json!("already")),
        ] {
            let mut bad = value.clone();
            bad["row"][key] = other;
            assert!(receipt(&cmd, bad).is_none());
        }
    }
}
