use super::*;
use crate::{js_trim, not_found, parse_uuid, public::input};
use axum::{Json, body::to_bytes, extract::State, http::HeaderValue};
use kamille_api::jobs::book_catalogue;
use kamille_platform::{
    catalogue::{self, Error},
    files::FileStore,
    media_jobs, settings,
};
use serde_json::{Map, Value};
use uuid::Uuid;

pub(super) fn handles(action: &str) -> bool {
    matches!(
        action,
        "books.status"
            | "books.progress"
            | "books.edit"
            | "books.remove"
            | "books.addRead"
            | "books.editRead"
            | "books.removeRead"
    )
}
fn invalid(path: &str) -> Response {
    input::invalid(true, path, "Invalid value")
}
fn missing() -> Response {
    not_found("Book not found.")
}
fn day(x: &Value) -> bool {
    x.as_str().is_some_and(|s| {
        ("1900-01-01"..="2100-12-31").contains(&s)
            && s.parse::<chrono::NaiveDate>()
                .is_ok_and(|d| d.to_string() == s)
    })
}
fn prepare(action: &str, f: &Map<String, Value>, query: &str) -> Result<Value, Response> {
    let mut d = json!({});
    let get = |k: &str| f.get(k).unwrap_or(&Value::Null);
    let version = match action {
        "books.progress" => "readVersion",
        "books.addRead" => "bookVersion",
        _ => "version",
    };
    if matches!(action, "books.remove" | "books.removeRead") {
        if let Some((_, v)) =
            url::form_urlencoded::parse(query.as_bytes()).find(|(k, _)| k == "version")
        {
            if v.len() > 9 || v.starts_with('0') || !v.bytes().all(|b| b.is_ascii_digit()) {
                return Err(invalid("version"));
            }
            d["expectedVersion"] = json!(v.parse::<i32>().map_err(|_| invalid("version"))?);
        }
        return Ok(d);
    }
    if !get(version).is_null() {
        let n = get(version)
            .as_i64()
            .filter(|n| (1..=i32::MAX as i64).contains(n))
            .ok_or_else(|| invalid(version))?;
        d["expectedVersion"] = json!(n);
    }
    match action {
        "books.status" => {
            d["status"] = match get("status").as_str() {
                Some("reading") => json!("currently_reading"),
                Some(s @ ("want_to_read" | "read" | "paused" | "did_not_finish")) => json!(s),
                _ => return Err(invalid("status")),
            };
            if !f.contains_key("date") || !(get("date").is_null() || day(get("date"))) {
                return Err(invalid("date"));
            }
            d["date"] = get("date").clone();
        }
        "books.edit" => {
            for k in ["review", "privateNotes"] {
                if let Some(v) = f.get(k) {
                    d[k] = if v.is_null() {
                        Value::Null
                    } else {
                        let t = js_trim(v.as_str().ok_or_else(|| invalid(k))?);
                        if t.encode_utf16().count() > 20000 {
                            return Err(invalid(k));
                        }
                        json!(t)
                    };
                }
            }
            for k in ["isOwned", "reviewHasSpoilers"] {
                if let Some(v) = f.get(k) {
                    d[if k == "isOwned" { "owned" } else { k }] =
                        json!(v.as_bool().ok_or_else(|| invalid(k))?);
                }
            }
            if let Some(v) = f.get("rating") {
                if !v.is_null()
                    && !v
                        .as_f64()
                        .is_some_and(|x| (0.5..=5.).contains(&x) && (2. * x).fract() == 0.)
                {
                    return Err(invalid("rating"));
                }
                d["rating"] = v.clone();
            }
            if let Some(v) = f.get("visibility") {
                d["visibility"] = match v.as_str() {
                    Some("friends") => json!("followers"),
                    Some("public" | "private") => v.clone(),
                    _ => return Err(invalid("visibility")),
                }
            }
            if let Some(v) = f.get("addedOn") {
                if !day(v) {
                    return Err(invalid("addedOn"));
                }
                d["addedOn"] = v.clone();
            }
        }
        "books.progress" => {
            let value = get("value").as_f64().ok_or_else(|| invalid("value"))?;
            let ok = match get("unit").as_str() {
                Some("page") => value.fract() == 0. && value <= 1_000_000.,
                Some("second") => value.fract() == 0. && value <= 10_000_000.,
                Some("percent") => {
                    value <= 100. && ((value * 100.).round() - value * 100.).abs() < 1e-6
                }
                _ => return Err(invalid("unit")),
            };
            if !ok || value < 0. {
                return Err(invalid("value"));
            }
            d["unit"] = get("unit").clone();
            d["value"] = json!((value * 100.).round() / 100.);
        }
        "books.addRead" | "books.editRead" => {
            let create = action == "books.addRead";
            if create {
                let id = get("id")
                    .as_str()
                    .and_then(parse_uuid)
                    .filter(|id| id.get_version_num() == 4)
                    .ok_or_else(|| invalid("id"))?;
                d["id"] = json!(id);
            } else if let Some(v) = f.get("finishedOnPrecision") {
                d["finishPrecision"] = json!(match v.as_str() {
                    Some("day") => 1,
                    Some("month") => 2,
                    Some("year") => 3,
                    _ => return Err(invalid("finishedOnPrecision")),
                });
            }
            for k in ["startedOn", "finishedOn", "pausedOn"] {
                if (create && k == "pausedOn") || (!create && !f.contains_key(k)) {
                    continue;
                }
                let v = get(k);
                if !v.is_null() && !day(v) {
                    return Err(invalid(k));
                }
                d[k] = v.clone();
            }
        }
        _ => return Err(unavailable()),
    }
    if d.as_object()
        .unwrap()
        .keys()
        .all(|k| k == "expectedVersion")
    {
        return Err(input::invalid(
            true,
            "",
            "Send at least one field to change",
        ));
    }
    Ok(d)
}

fn conflict(code: &str, message: &str) -> Response {
    (
        StatusCode::CONFLICT,
        Json(json!({"error":{"code":code,"message":message}})),
    )
        .into_response()
}
fn refusal(code: &str) -> Response {
    match code {
        "not_found" => missing(),
        "read_not_found" => not_found("Read not found."),
        "finish_day_needed" => input::invalid(true, "date", "Pick the day you finished this book"),
        "not_finished" => {
            input::invalid(true, "finishedOnPrecision", "This read has no finish day")
        }
        "not_paused" => input::invalid(true, "pausedOn", "This book is not paused"),
        "not_reading" => conflict(code, "This book is not being read. Start reading it first."),
        "duplicate_read" => conflict(code, "That copies another read of this book."),
        "read_in_progress" => conflict(code, "This book already has a read that is not finished."),
        "hidden_by_admin" => conflict(
            code,
            "An admin hid this post, so it stays private until an admin lifts that.",
        ),
        "id_taken" => conflict(code, "That id is already in use."),
        "idempotency_key_reused" => {
            conflict(code, "This Idempotency-Key belongs to another request.")
        }
        _ => unavailable(),
    }
}
fn db(e: sqlx::Error) -> Response {
    refusal(
        match e.as_database_error().and_then(|e| e.code()).as_deref() {
            Some("K0002") => "idempotency_key_reused",
            Some("K0003") => "id_taken",
            Some("K0004") => "not_found",
            Some("K0006") => "read_not_found",
            Some("K0008") => "read_in_progress",
            _ => return crate::ApiError::mobile(e).into_response(),
        },
    )
}

struct Command<'a> {
    actor: &'a str,
    action: &'a str,
    book: i32,
    read: Option<Uuid>,
    data: Value,
    receipt: (Uuid, String),
    today: Option<chrono::NaiveDate>,
}
impl Command<'_> {
    async fn execute(&self, writer: &PgPool, add: Option<Uuid>) -> Result<Value, Response> {
        let mut tx = writer.begin().await.map_err(db)?;
        let op = Uuid::new_v4();
        let q = |sql: &'static str| {
            sqlx::query_scalar::<_, Value>(sql)
                .bind(self.actor)
                .bind(op)
        };
        let query=match self.action{
 "books.status"=>q("SELECT public.kamille_api_set_book_status($1,$2,$3,$4,$5,$6::text::date,$7,$8,$9,$10)")
 .bind(self.book).bind(add).bind(self.data["status"].as_str()).bind(self.data["date"].as_str()).bind(self.today).bind(self.data["expectedVersion"].as_i64().map(|x|x as i32)),
 "books.progress"|"books.edit"=>q("SELECT public.kamille_api_app_reading($1,$2,$3,$4,$5,$6,$7)").bind(self.book).bind(if self.action=="books.edit"{"edit"}else{"progress"}).bind(&self.data),
 "books.editRead"=>q("SELECT public.kamille_api_correct_read($1,$2,$3,$4,$5,$6,$7)").bind(self.book).bind(self.read).bind(&self.data),
 "books.remove"=>q("SELECT public.kamille_api_write_book_entry($1,$2,'delete',NULL,$3,$4,$5,$6)").bind(self.book).bind(&self.data),
 "books.addRead"|"books.removeRead"=>q("SELECT public.kamille_api_write_reading_session($1,$2,$3,NULL,$4,$5,$6,$7,$8)").bind(if self.read.is_some(){"delete"}else{"create"}).bind(self.book).bind(self.read).bind(&self.data),
 _=>return Err(unavailable())
 };
        let result = query
            .bind(self.receipt.0)
            .bind(&self.receipt.1)
            .persistent(*crate::database::PREPARE)
            .fetch_one(&mut *tx)
            .await
            .map_err(db)?;
        if result.get("code").is_some() {
            tx.rollback().await.map_err(db)?;
            return Ok(result);
        }
        let replay = result["replayed"].as_bool().ok_or_else(unavailable)?;
        let status = result["status"].as_u64().ok_or_else(unavailable)?;
        if !match self.action {
            "books.remove" | "books.removeRead" => status == 204,
            "books.addRead" => status == 201,
            "books.status" => status == 200 || status == 201 && (replay || add.is_some()),
            _ => status == 200,
        } || result != json!({"status":status,"result":null,"replayed":replay})
        {
            return Err(unavailable());
        }
        if !replay {
            media_jobs::queue(&mut *tx, self.actor, "hardcover-push", json!({}))
                .await
                .map_err(|e| unread(e.into()))?;
        }
        tx.commit().await.map_err(db)?;
        Ok(result)
    }
}

pub(super) async fn run<const KEY: bool, const BODY: bool>(
    reader: &PgPool,
    writer: &PgPool,
    user: &User,
    catalogue: &Catalogue,
    action: &str,
    params: &Params,
    input: AppInput<KEY, BODY>,
) -> Result<Response, Response> {
    let raw = params.get("id").ok_or_else(missing)?;
    let book = raw
        .parse::<i32>()
        .ok()
        .filter(|id| *id > 0 && id.to_string() == *raw)
        .ok_or_else(missing)?;
    let read = if matches!(action, "books.editRead" | "books.removeRead") {
        Some(
            params
                .get("readId")
                .and_then(|s| parse_uuid(s))
                .ok_or_else(|| not_found("Read not found."))?,
        )
    } else {
        None
    };
    let data = prepare(action, &input.fields, &input.query)?;
    let today = if action == "books.status" {
        Some(
            crate::public::account_day(reader, &user.id)
                .await
                .map_err(|e| unread(e.into_response()))?,
        )
    } else {
        None
    };
    let cmd = Command {
        actor: &user.id,
        action,
        book,
        read,
        data,
        receipt: input.receipt.ok_or_else(unavailable)?,
        today,
    };
    // Only fetch a new catalogue item after confirming this isn't a replay or a move.
    let mut result = cmd.execute(writer, None).await?;
    if action == "books.status" && result["code"] == "removed" {
        let (id, url) = book_catalogue::book(catalogue, &user.id, book)
            .await
            .map_err(|e| match e {
                Error::Missing => missing(),
                Error::Waited => Contract::App.busy(Repeat::Safe),
                _ => unavailable(),
            })?;
        result = cmd.execute(writer, Some(id)).await?;
        if result["status"] == 201
            && result["replayed"] == false
            && let Some(url) = url
        {
            book_catalogue::cover(catalogue, &user.id, id, url, &FileStore).await;
        }
    }
    let load = || {
        crate::book_details::book(
            Extension(Writer(Some(writer.clone()))),
            State(reader.clone()),
            Extension(user.clone()),
            Path(raw.clone()),
        )
    };
    if let Some(code) = result["code"].as_str() {
        if code != "version_conflict" {
            return Err(refusal(code));
        }
        let res = load().await.map_err(IntoResponse::into_response)?;
        if !res.status().is_success() {
            return Err(res);
        }
        let bytes = to_bytes(res.into_body(), 8 * 1024 * 1024)
            .await
            .map_err(|_| unavailable())?;
        let current: Value = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
        return Err((StatusCode::CONFLICT,Json(json!({"error":{"code":code,"message":"This changed since you loaded it. Refresh and try again.","current":current}}))).into_response());
    }
    let mut res = if result["status"] == 204 {
        StatusCode::NO_CONTENT.into_response()
    } else {
        load().await.map_err(IntoResponse::into_response)?
    };
    if res.status().is_success() {
        if result["status"] == 201 {
            *res.status_mut() = StatusCode::CREATED
        }
        if result["replayed"] == true {
            res.headers_mut()
                .insert("idempotency-replayed", HeaderValue::from_static("true"));
        }
    }
    Ok(res)
}

pub(super) async fn search(
    State(reader): State<PgPool>,
    Extension(user): Extension<User>,
    context: Extension<crate::book_connection::HardcoverContext>,
    native: Option<Extension<Catalogue>>,
    params: axum::extract::Query<Vec<(String, String)>>,
) -> Result<Response, crate::ApiError> {
    use crate::catalog_search;
    if !catalogue::enabled(true) {
        return catalog_search::mobile_search(State(reader), Extension(user), context, params)
            .await;
    }
    let q = params
        .iter()
        .find(|(k, _)| k == "q")
        .map(|(_, v)| js_trim(v))
        .unwrap_or("");
    if !(1..=200).contains(&q.encode_utf16().count()) || q.contains('\0') {
        return Ok(input::invalid(true, "q", "q must be 1 to 200 characters"));
    }
    let Some(Extension(native)) = native else {
        return Ok(unavailable());
    };
    let access = catalogue::needs_reconnect(&reader, &user.id)
        .await
        .map_err(crate::ApiError::mobile)?;
    let shared = access != Some(false);
    if shared && settings::hardcover_catalog().is_none() {
        return Ok(if access.is_some() {
            conflict(
                "hardcover_reconnect",
                "Hardcover has to be connected again, on the website.",
            )
        } else {
            conflict(
                "hardcover_not_connected",
                "Connect Hardcover to search for books.",
            )
        });
    }
    let hits=match book_catalogue::search(&native, &user.id,q,&kamille_shared::search::normalize(q),shared).await{
 Ok(h)=>h,
 Err(Error::Busy)=>return Ok((StatusCode::TOO_MANY_REQUESTS,[("retry-after","60")],Json(json!({"error":{"code":"rate_limited","message":"Try searching again in a minute."}}))).into_response()),
 Err(Error::Waited)=>return Ok(Contract::App.busy(Repeat::Safe)),
 Err(_)=>return Ok(unavailable())
 };
    let ids: Vec<_> = hits
        .iter()
        .filter_map(|h| i32::try_from(h["hardcoverId"].as_i64()?).ok())
        .collect();
    let statuses:HashMap<i32,String>=sqlx::query_as("SELECT b.hardcover_book_id,e.status::text FROM public.reading_entries e JOIN public.kamille_api_books b ON b.id=e.book_id WHERE e.user_id=$1 AND e.deleted_at IS NULL AND b.hardcover_book_id=ANY($2)")
 .bind(&user.id).bind(ids).persistent(*crate::database::PREPARE).fetch_all(&reader).await.map_err(crate::ApiError::mobile)?.into_iter().collect();
    let items=hits.iter().filter_map(|h|{
 let id=i32::try_from(h["hardcoverId"].as_i64()?).ok()?;
 let cover=h["coverUrl"].as_str().filter(|s|s.starts_with("https://"));
 let status=statuses.get(&id).map(|s|if s=="currently_reading"{"reading"}else{s});
 Some(json!({"id":id.to_string(),"title":h["title"],"authors":h["authors"],"year":h["year"],"pageCount":h["pages"],"coverUrl":cover,"coverId":cover.map(crate::picture_id),"status":status}))
 }).collect::<Vec<_>>();
    Ok(Json(json!({"items":items,"nextCursor":null})).into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn check(action: &str, data: Value) -> Result<Value, Response> {
        prepare(action, data.as_object().unwrap(), "")
    }
    #[test]
    fn percent_and_sparse_fields() {
        assert!(check("books.progress", json!({"unit":"percent","value":1.005})).is_err());
        assert!(check("books.progress", json!({"unit":"percent","value":100.01})).is_err());
        assert!(check("books.progress", json!({"unit":"page","value":1.5})).is_err());
        assert_eq!(
            check(
                "books.progress",
                json!({"unit":"percent","value":56.29,"readVersion":3})
            )
            .unwrap(),
            json!({"unit":"percent","value":56.29,"expectedVersion":3})
        );
        assert_eq!(check("books.edit",json!({"visibility":"friends","isOwned":false,"privateNotes":" note ","review":null,"version":null})).unwrap(),json!({"visibility":"followers","owned":false,"privateNotes":"note","review":null}));
        assert!(check("books.edit", json!({"version":1})).is_err());
        assert!(check("books.edit", json!({"addedOn":"2025-02-29"})).is_err());
    }
    #[test]
    fn mobile_read_history() {
        assert_eq!(
            check("books.status", json!({"status":"reading","date":null})).unwrap(),
            json!({"status":"currently_reading","date":null})
        );
        assert!(check("books.status", json!({"status":"read"})).is_err());
        assert_eq!(
            check(
                "books.editRead",
                json!({"finishedOnPrecision":"month","pausedOn":null})
            )
            .unwrap(),
            json!({"finishPrecision":2,"pausedOn":null})
        );
        assert!(prepare("books.removeRead", &Map::new(), "version=01").is_err());
    }
}
