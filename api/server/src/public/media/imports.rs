mod csv;
mod letterboxd;
#[cfg(all(test, feature = "queue-rehearsal"))]
mod rehearsal;
pub(in crate::public) mod staged;
use super::preview;
use crate::{
    ApiError, User,
    database::PREPARE,
    import_states, js_trim,
    pagination::param,
    parse_uuid,
    public::{Contract, Repeat, Writer, contract, input::Input},
};
use axum::{
    Extension, Json, Router,
    extract::{FromRequest, Query, Request, State},
    http::{Method, StatusCode, Uri},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use kamille_platform::{
    catalogue, files,
    media_changes::{bad, database, invalid, message, missing, positive, unavailable},
    media_jobs, settings,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(super) fn routes() -> Router<PgPool> {
    let mut routes = Router::new()
        .route("/api/reading/imports", get(import_states::current::<true>))
        .route(
            "/api/reading/imports/{id}",
            get(import_states::detail::<true>),
        )
        .route(
            "/api/watching/imports",
            get(import_states::current::<false>),
        )
        .route(
            "/api/watching/imports/{id}",
            get(import_states::detail::<false>),
        )
        .route_layer(middleware::from_fn(handoff));
    for area in ["reading", "watching"] {
        let base = format!("/api/{area}/imports");
        routes = routes
            .route(&base, post(write))
            .route(&format!("{base}/upload"), post(write))
            .route(&format!("{base}/{{id}}"), delete(write))
            .route(&format!("{base}/{{id}}/match"), post(write))
            .route(&format!("{base}/{{id}}/confirm"), post(write));
    }
    routes
}

/// The page of an import that a read asks for.
fn query(uri: &Uri) -> Result<(&'static str, Value), Response> {
    let Query(params) = Query::<Vec<(String, String)>>::try_from_uri(uri).map_err(|_| invalid())?;
    let get = |k| param(&params, k);
    let parts = uri
        .path()
        .trim_start_matches("/api/")
        .split('/')
        .collect::<Vec<_>>();
    let id = |s: &str| parse_uuid(s).ok_or_else(invalid);
    match parts.as_slice() {
        [area, "imports"] => Ok((
            if *area == "reading" {
                "goodreads-list"
            } else {
                "letterboxd-list"
            },
            json!({}),
        )),
        ["watching", "imports", raw] if get("view") == Some("films") => {
            let number = |s: &str| {
                if s.is_empty() {
                    Ok(0)
                } else {
                    s.parse::<u32>().map_err(|_| {
                        ApiError::Web(
                            StatusCode::BAD_REQUEST,
                            "Page offset must be a whole number.",
                        )
                        .into_response()
                    })
                }
            };
            let section = get("section");
            if section.is_some_and(|s| s.len() > 80 || s.contains('\0')) {
                return Err(invalid());
            }
            Ok((
                "letterboxd-films",
                json!({"id":id(raw)?,"section":section,"offset":number(get("offset").unwrap_or(""))?,"after":get("after").map(number).transpose()?}),
            ))
        }
        [area, "imports", raw] => Ok((
            if *area == "reading" {
                "goodreads-open"
            } else {
                "letterboxd-open"
            },
            json!({"id":id(raw)?}),
        )),
        _ => Err(unavailable()),
    }
}

/// Shows an import whose page the stored status alone does not give.
async fn handoff(
    Extension(reader): Extension<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    req: Request,
    next: Next,
) -> Result<Response, Response> {
    let uri = req.uri().clone();
    let response = next.run(req).await;
    if response.status() != StatusCode::NO_CONTENT {
        return Ok(response);
    }
    let (action, payload) = query(&uri)?;
    let pool = writer.0.as_ref().ok_or_else(unavailable)?;
    let page = if catalogue::enabled(action.starts_with("goodreads-")) {
        preview::page(&reader, pool, &user.id, action, payload).await?
    } else {
        media_jobs::run(pool, &user.id, action, payload).await?
    };
    Ok(Json(page).into_response())
}

fn reload() -> Response {
    (StatusCode::GONE,Json(json!({"error":"Kamille was updated. Reload the page, then choose the file again.","code":"reload"}))).into_response()
}

async fn write(
    State(reader): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    req: Request,
) -> Result<Response, Response> {
    let uri = req.uri().clone();
    let parts = uri
        .path()
        .trim_start_matches("/api/")
        .split('/')
        .collect::<Vec<_>>();
    let books = parts[0] == "reading";
    let prefix = if books { "goodreads" } else { "letterboxd" };
    let pool = writer.0.as_ref().ok_or_else(unavailable)?;
    if parts.len() == 2
        && req
            .headers()
            .get("content-type")
            .and_then(|s| s.to_str().ok())
            .is_some_and(|v| v.starts_with("multipart/form-data"))
    {
        return Err(reload());
    }
    let raw = parts.get(2).copied();
    let delete = req.method() == Method::DELETE;
    let confirm = parts.get(3) == Some(&"confirm");
    let fields = if delete || confirm {
        Value::Null
    } else {
        Value::Object(Input::<false>::from_request(req, &()).await?.fields)
    };
    if raw == Some("upload") && !delete && parts.len() == 3 {
        return upload(&reader, pool, &user.id, prefix, &fields).await;
    }
    let (action, d) = if let Some(id) = raw {
        let id = parse_uuid(id)
            .ok_or_else(|| ApiError::not_found("Import not found").into_response())?;
        if delete {
            ("discard", json!({"id":id}))
        } else if confirm {
            ("confirm", json!({"id":id}))
        } else if books {
            (
                "match",
                json!({"id":id,"row":positive(&fields["rowNumber"]).ok_or_else(invalid)?,
             "hardcoverBookId":positive(&fields["hardcoverBookId"]).ok_or_else(invalid)?}),
            )
        } else {
            let key = fields["key"]
                .as_str()
                .map(js_trim)
                .filter(|k| (1..=600).contains(&k.encode_utf16().count()))
                .ok_or_else(invalid)?;
            (
                "match",
                json!({"id":id,"key":key,"choice":choice(&fields).ok_or_else(invalid)?}),
            )
        }
    } else {
        let id = fields["uploadId"]
            .as_str()
            .and_then(parse_uuid)
            .ok_or_else(invalid)?;
        let mut data = json!({"id":id});
        if books {
            match fields.get("isQueued") {
                None => return Err(reload()),
                Some(Value::Bool(true)) => {}
                _ => return Err(invalid()),
            }
        } else if let Some(name) = fields.get("fileName") {
            data["fileName"] = json!(
                name.as_str()
                    .filter(|s| s.len() <= 1024)
                    .ok_or_else(invalid)?
            );
        }
        ("start", data)
    };
    let name = format!("{prefix}-{action}");
    let result = if action == "start" && catalogue::enabled(books) {
        let upload_id = parse_uuid(d["id"].as_str().ok_or_else(invalid)?).ok_or_else(invalid)?;
        staged::start(
            pool.clone(),
            user.id.clone(),
            prefix,
            upload_id,
            None,
            d["fileName"].as_str().map(String::from),
        )
        .await?
    } else if !books && action == "match" && catalogue::enabled(false) {
        preview::page(&reader, pool, &user.id, &name, d).await?
    } else if catalogue::enabled(books)
        && (matches!(action, "discard" | "confirm") || (books && action == "match"))
    {
        let id = parse_uuid(d["id"].as_str().ok_or_else(invalid)?).ok_or_else(invalid)?;
        let data = match action {
            "match" => json!({"rowNumber":d["row"],"hardcoverBookId":d["hardcoverBookId"]}),
            "confirm" if books => json!({"catalog":settings::hardcover_catalog().is_some()}),
            _ => json!({}),
        };
        command(&reader, pool, &user.id, &name, id, data).await?
    } else {
        media_jobs::run(pool, &user.id, &name, d).await?
    };
    Ok(Json(result).into_response())
}

/// The refusal to remove a film import has one code for "running" and "done".
async fn finished(reader: &PgPool, user: &str, id: Uuid) -> Result<bool, Response> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM public.kamille_api_film_status
          WHERE user_id=$1 AND id=$2 AND status='done')",
    )
    .bind(user)
    .bind(id)
    .persistent(*PREPARE)
    .fetch_one(reader)
    .await
    .map_err(database)
}

async fn command(
    reader: &PgPool,
    pool: &PgPool,
    user: &str,
    action: &str,
    id: Uuid,
    data: Value,
) -> Result<Value, Response> {
    let reply =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_import_command($1,$2,$3,$4,$5)")
            .bind(user)
            .bind(Uuid::new_v4())
            .bind(action)
            .bind(id)
            .bind(data)
            .persistent(*PREPARE)
            .fetch_one(pool)
            .await
            .map_err(database)?;
    let book = action.starts_with("goodreads-");
    Err(match reply["code"].as_str() {
        None => return Ok(reply),
        Some("not_found") => missing("Import not found"),
        Some("running") if !book && finished(reader, user, id).await? => message(
            StatusCode::CONFLICT,
            "This import is finished, so it can't be removed.",
        ),
        Some("running") => message(StatusCode::CONFLICT, "An import is still running."),
        Some("not_ready") if book => bad("Choose a Goodreads or StoryGraph CSV export first."),
        Some("not_ready") => bad("Choose a Letterboxd export first."),
        Some("connect") => message(StatusCode::CONFLICT, "Connect Hardcover to import books."),
        Some("closed") => message(
            StatusCode::CONFLICT,
            "This import can no longer be changed.",
        ),
        Some("no_rows") => bad("This import has no rows."),
        Some("invalid_row") => bad("That row cannot be matched."),
        _ => unavailable(),
    })
}

fn choice(v: &Value) -> Option<Value> {
    if ["skip", "undo"]
        .iter()
        .any(|key| v.get(*key).is_some_and(|x| !x.is_boolean()))
    {
        return None;
    }
    match (v["undo"] == true, v["skip"] == true, v.get("titleId")) {
        (true, false, None) => Some(json!({"undo":true})),
        (false, true, None) => Some(json!({"skip":true})),
        (false, false, Some(raw)) => Some(json!({"titleId":parse_uuid(raw.as_str()?)?})),
        _ => None,
    }
}

async fn upload(
    reader: &PgPool,
    pool: &PgPool,
    user: &str,
    prefix: &str,
    fields: &Value,
) -> Result<Response, Response> {
    let size = fields["sizeBytes"]
        .as_u64()
        .filter(|s| *s > 0)
        .ok_or_else(invalid)?;
    let books = prefix == "goodreads";
    if size > 10 * 1024 * 1024 {
        let msg = if books {
            "That file is larger than 10 MB. Export your library again, or split it."
        } else {
            "That file is larger than 10 MB."
        };
        return Err(ApiError::Web(StatusCode::BAD_REQUEST, msg).into_response());
    }
    if books
        && settings::hardcover_catalog().is_none()
        && catalogue::needs_reconnect(reader, user)
            .await
            .map_err(database)?
            != Some(false)
    {
        return Err(
            ApiError::Web(StatusCode::CONFLICT, "Connect Hardcover to import books.")
                .into_response(),
        );
    }
    let mut data = files::location().map_err(IntoResponse::into_response)?;
    data["sizeBytes"] = json!(size);
    let id = Uuid::new_v4();
    let mut tx = pool.begin().await.map_err(database)?;
    let reservation =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_media_upload($1,$2,$3,$4,$5)")
            .bind(user)
            .bind(Uuid::new_v4())
            .bind(id)
            .bind(prefix)
            .bind(data)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await
            .map_err(database)?;
    if let Some(retry) = reservation["retry"].as_u64() {
        return Err((
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({"error":format!("Too many uploads. Try again in {retry} seconds.")})),
        )
            .into_response());
    }
    if reservation["code"] == "storage_full" {
        return Err((
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({"error":"Storage limit reached.","code":"storage_full"})),
        )
            .into_response());
    }
    let mime = if books { "text/csv" } else { "application/zip" };
    let key = reservation["key"].as_str().ok_or_else(unavailable)?;
    let url = files::presign_put(key, mime, size, 600).map_err(IntoResponse::into_response)?;
    tx.commit().await.map_err(database)?;
    Ok(Json(json!({"uploadId":id,"putUrl":url,"headers":{"Content-Type":mime,"Content-Length":size.to_string()},"expiresAt":reservation["expiresAt"]})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn choice_is_exclusive_and_bounded() {
        assert!(choice(&json!({"skip":true,"undo":true})).is_none());
        assert!(choice(&json!({"titleId":"bad"})).is_none());
        assert_eq!(
            choice(&json!({"skip":true,"undo":false,"actor":"ignored"})),
            Some(json!({"skip":true}))
        );
    }
}
