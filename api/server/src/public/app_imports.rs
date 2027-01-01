//! The phone supplies receipt keys for uploads, previews, choices and removal.
//! Confirmation is keyed by the import's locked state instead.
use super::{
    Contract, Repeat, contract,
    effects::AppInput,
    files,
    input::invalid,
    media::{self, imports},
};
use crate::{ApiError, database::PREPARE, not_found, parse_uuid};
use axum::{
    Json,
    body::to_bytes,
    http::{HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::HashMap;
use uuid::Uuid;

pub(crate) fn enabled_for(books: bool) -> bool {
    imports::enabled(books)
}
pub(super) fn enabled(action: &str, books: bool) -> bool {
    matches!(
        action,
        "books.upload"
            | "books.createImport"
            | "books.matchRow"
            | "books.removeImport"
            | "books.startImport"
            | "watching.upload"
            | "watching.createImport"
            | "watching.choose"
            | "watching.removeImport"
            | "watching.startImport"
    ) && imports::enabled(books)
}

fn unavailable() -> Response {
    Contract::App.error(StatusCode::SERVICE_UNAVAILABLE)
}
fn db(e: sqlx::Error) -> Response {
    if e.as_database_error().and_then(|e| e.code()).as_deref() == Some("K0002") {
        error("idempotency_key_reused")
    } else {
        ApiError::mobile(e).into_response()
    }
}
/// For a failed step, which still says when the database was only busy. Every
/// change here has a key, or starts an import that can only start once.
fn unread(e: Response) -> Response {
    match contract::busy(&e) {
        Some(_) => Contract::App.busy(Repeat::Safe),
        None => unavailable(),
    }
}
pub(crate) fn error(code: &str) -> Response {
    let (code, message) = match code {
        "not_found" | "film_not_found" => return not_found("Import not found."),
        "upload_not_found" => return not_found("Upload not found."),
        "row_not_found" => return not_found("Row not found."),
        "expired" | "used" => (
            "upload_expired",
            "This upload can no longer be used. Start a new one.",
        ),
        "in_progress" => (code, "The file is being read. Try again in a few seconds."),
        "not_uploaded" => (code, "The file has not arrived yet. Send it first."),
        "finished" => ("import_started", "This import is finished."),
        "running" | "import_running" => ("import_running", "Another import is under way."),
        "closed" => ("import_started", "This import can no longer be changed."),
        "not_ready" => (
            "import_not_ready",
            "Kamille is still finding the titles. Try again in a few seconds.",
        ),
        "idempotency_key_reused" => (code, "This Idempotency-Key belongs to another request."),
        "storage_full" => (
            code,
            "Your uploads have reached the 5 GB an account can store. Delete some photos to add more.",
        ),
        "connect" => (
            "hardcover_not_connected",
            "Connect Hardcover to import books.",
        ),
        "book_not_found" | "title_not_found" => {
            return invalid(true, "matchId", "Choose a title from the search results.");
        }
        "unreadable_row" => {
            return invalid(
                true,
                "matchId",
                "This row can not be read, so it can not be added",
            );
        }
        "rejected" => {
            return invalid(
                true,
                "uploadId",
                "That file didn't upload correctly. Choose it again.",
            );
        }
        _ => return unavailable(),
    };
    (
        StatusCode::CONFLICT,
        Json(json!({"error":{"code":code,"message":message}})),
    )
        .into_response()
}

pub(super) struct Request<'a> {
    pub pool: &'a PgPool,
    pub actor: &'a str,
    pub kind: &'static str,
    pub id: Uuid,
    pub key: Uuid,
    pub hash: &'a str,
}
impl Request<'_> {
    pub(super) async fn submit(&self, step: &str, data: Value) -> Result<Value, Response> {
        let result = sqlx::query_scalar::<_, Value>(
            "SELECT public.kamille_api_app_import($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(self.actor)
        .bind(Uuid::new_v4())
        .bind(self.kind)
        .bind(step)
        .bind(self.id)
        .bind(data)
        .bind(self.key)
        .bind(self.hash)
        .persistent(*PREPARE)
        .fetch_one(self.pool)
        .await
        .map_err(db)?;
        if let Some(delay) = result["retry"].as_u64() {
            return Err(Contract::App.limited(delay));
        }
        if let Some(code) = result["code"].as_str() {
            return Err(error(code));
        }
        Ok(result)
    }
    async fn upload(&self, size: u64) -> Result<Response, Response> {
        let mut data = files::location().map_err(|_| unavailable())?;
        data["sizeBytes"] = json!(size);
        let r = self.submit("upload", data).await?;
        let at = r["at"].as_i64().ok_or_else(unavailable)?;
        let object = r["key"].as_str().ok_or_else(unavailable)?;
        let mime = if self.kind == "goodreads" {
            "text/csv"
        } else {
            "application/zip"
        };
        let url = files::presign_put_at(object, mime, size, (at / 1000) as u64, 600)
            .map_err(|_| unavailable())?;
        let time = |ms| {
            DateTime::<Utc>::from_timestamp_millis(at + ms)
                .map(|d| d.to_rfc3339_opts(SecondsFormat::Millis, true))
        };
        let answer = json!({"id":r["result"]["id"],"putUrl":url,"headers":{"Content-Type":mime,"Content-Length":size.to_string()},"putExpiresAt":time(600000),"useBefore":time(3000000)});
        present(Json(answer).into_response(), &r, 201)
    }
    async fn choose(&self, books: bool, pos: i32, choice: &Value) -> Result<Value, Response> {
        let (sql, data) = if books {
            let id = if choice.is_null() {
                None
            } else {
                Some(
                    choice
                        .as_str()
                        .and_then(|s| {
                            s.parse::<i32>()
                                .ok()
                                .filter(|n| *n > 0 && n.to_string() == s)
                        })
                        .ok_or_else(|| {
                            invalid(true, "matchId", "matchId must be the id of a book")
                        })?,
                )
            };
            (
                "SELECT public.kamille_api_mobile_book_import($1,$2,'match',$3,$4,$5,$6)",
                json!({"rowNumber":pos,"hardcoverBookId":id}),
            )
        } else {
            let title = if choice.is_null() {
                None
            } else {
                Some(choice.as_str().and_then(parse_uuid).ok_or_else(|| {
                    invalid(true, "matchId", "Choose a title from the search results.")
                })?)
            };
            (
                "SELECT public.kamille_api_mobile_watching($1,$2,'choose',$3,$4,$5,$6)",
                json!({"position":pos,"titleId":title}),
            )
        };
        let result = sqlx::query_scalar::<_, Value>(sql)
            .bind(self.actor)
            .bind(Uuid::new_v4())
            .bind(self.id)
            .bind(data)
            .bind(self.key)
            .bind(self.hash)
            .persistent(*PREPARE)
            .fetch_one(self.pool)
            .await
            .map_err(db)?;
        if let Some(code) = result["code"].as_str() {
            return Err(error(code));
        }
        Ok(result)
    }
}

fn present(mut res: Response, r: &Value, status: u16) -> Result<Response, Response> {
    if r["status"] != status
        || !r["replayed"].is_boolean()
        || !res.status().is_success()
        || res.status() == StatusCode::NO_CONTENT && status != 204
    {
        return Err(unavailable());
    }
    *res.status_mut() = StatusCode::from_u16(status).unwrap();
    if r["replayed"] == true {
        res.headers_mut()
            .insert("idempotency-replayed", HeaderValue::from_static("true"));
    }
    Ok(res)
}

async fn detail(
    reader: &PgPool,
    pool: &PgPool,
    actor: &str,
    id: Uuid,
    books: bool,
) -> Result<Response, Response> {
    use crate::import_states::poll;
    let res = if books {
        poll::<true>(reader, actor, Some(id), true, Some(pool)).await
    } else {
        poll::<false>(reader, actor, Some(id), true, Some(pool)).await
    }
    .map_err(|e| unread(e.into_response()))?;
    match res.status() {
        StatusCode::OK => Ok(res),
        StatusCode::NO_CONTENT => Err(unavailable()),
        _ => Err(res),
    }
}

async fn allow(reader: &PgPool, actor: &str, books: bool) -> Result<(), Response> {
    if books
        && !media::context().catalog
        && crate::catalog_search::needs_reconnect(reader, actor)
            .await
            .map_err(db)?
            != Some(false)
    {
        return Err(error("connect"));
    }
    Ok(())
}

pub(super) async fn run<const K: bool, const B: bool>(
    reader: &PgPool,
    pool: &PgPool,
    actor: &str,
    books: bool,
    action: &str,
    params: &HashMap<String, String>,
    input: AppInput<K, B>,
) -> Result<Response, Response> {
    let kind = if books { "goodreads" } else { "letterboxd" };
    let op = action.split_once('.').ok_or_else(unavailable)?.1;
    let id = match op {
        "upload" => Uuid::new_v4(),
        "createImport" => input
            .fields
            .get("uploadId")
            .and_then(Value::as_str)
            .and_then(parse_uuid)
            .ok_or_else(|| invalid(true, "uploadId", "Invalid upload id"))?,
        _ => params
            .get("id")
            .and_then(|s| parse_uuid(s))
            .ok_or_else(|| error("not_found"))?,
    };
    if op == "startImport" {
        let result = sqlx::query_scalar::<_, Value>(
            "SELECT public.kamille_api_import_command($1,$2,$3,$4,$5)",
        )
        .bind(actor)
        .bind(Uuid::new_v4())
        .bind(format!("{kind}-confirm"))
        .bind(id)
        .bind(json!({"catalog":media::context().catalog}))
        .persistent(*PREPARE)
        .fetch_one(pool)
        .await
        .map_err(db)?;
        if let Some(code) = result["code"].as_str() {
            return Err(error(code));
        }
        return detail(reader, pool, actor, id, books).await;
    }
    let (key, hash) = input.receipt.ok_or_else(unavailable)?;
    let request = Request {
        pool,
        actor,
        kind,
        id,
        key,
        hash: &hash,
    };
    match op {
        "upload" => {
            let size = input
                .fields
                .get("sizeBytes")
                .and_then(Value::as_u64)
                .filter(|n| (1..=10485760).contains(n))
                .ok_or_else(|| invalid(true, "sizeBytes", "Choose a file up to 10 MB."))?;
            allow(reader, actor, books).await?;
            request.upload(size).await
        }
        "createImport" => {
            let mut r = request.submit("prepare", json!({})).await?;
            if r["parse"] == true {
                allow(reader, actor, books).await?;
                r = match imports::staged::start(
                    pool.clone(),
                    actor.into(),
                    kind,
                    id,
                    Some((key, hash.clone())),
                    None,
                )
                .await
                {
                    Ok(v) => v,
                    Err(e) => {
                        // What happened to the file matters more than a busy look.
                        match request.submit("prepare", json!({})).await {
                            Err(look) if contract::busy(&look).is_none() => return Err(look),
                            Ok(retry) if retry["parse"] != true => retry,
                            _ => return Err(e),
                        }
                    }
                };
            }
            if r["result"]["id"] != id.to_string() {
                return Err(unavailable());
            }
            present(detail(reader, pool, actor, id, books).await?, &r, 201)
        }
        "removeImport" => {
            let r = request.submit("remove", json!({})).await?;
            present(StatusCode::NO_CONTENT.into_response(), &r, 204)
        }
        "matchRow" | "choose" => {
            let pos = params
                .get("rowId")
                .and_then(|s| {
                    s.parse::<i32>().ok().filter(|n| {
                        (*n >= i32::from(books)) && *n <= 1_000_000 && n.to_string() == *s
                    })
                })
                .ok_or_else(|| error("row_not_found"))?;
            let r = request
                .choose(
                    books,
                    pos,
                    input.fields.get("matchId").unwrap_or(&Value::Null),
                )
                .await?;
            let page = crate::import_rows::one(reader, pool, actor, id, books, pos)
                .await
                .map_err(|e| unread(e.into_response()))?;
            if page.status() != StatusCode::OK {
                return Err(unavailable());
            }
            let bytes = to_bytes(page.into_body(), 1024 * 1024)
                .await
                .map_err(|_| unavailable())?;
            let mut value: Value = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
            if value["items"][0]["id"]
                .as_str()
                .and_then(|id| id.parse::<i32>().ok())
                != Some(pos)
            {
                return Err(error("row_not_found"));
            }
            present(Json(value["items"][0].take()).into_response(), &r, 200)
        }
        _ => Err(unavailable()),
    }
}

pub(crate) async fn sweep(
    reader: &PgPool,
    pool: &PgPool,
    user: &str,
    books: bool,
    id: Option<Uuid>,
) -> Result<Value, Response> {
    let action = match (books, id.is_some()) {
        (true, true) => "goodreads-open",
        (true, false) => "goodreads-list",
        (false, true) => "letterboxd-open",
        (false, false) => "letterboxd-list",
    };
    media::preview::page(reader, pool, user, action, json!({"id":id}))
        .await
        .map_err(|r| {
            if r.status() == StatusCode::NOT_FOUND {
                error("not_found")
            } else {
                unread(r)
            }
        })
}
