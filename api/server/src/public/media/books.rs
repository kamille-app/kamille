use crate::{
    User,
    book_connection::HardcoverContext,
    catalog_search,
    database::PREPARE,
    parse_uuid,
    public::{Contract, Repeat, Writer, account_day, input::Input, integrations},
};
use axum::{
    Extension, Json, Router,
    body::HttpBody,
    extract::{FromRequest, Path, Query, Request, State},
    http::{Method, StatusCode, Uri},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, patch, post},
};
use kamille_api::jobs::book_catalogue;
use kamille_platform::{
    catalogue::{self, Catalogue},
    files::FileStore,
    media_changes::{
        bad, database, date, deletion, fields, hidden, invalid, message, missing, positive, search,
        trimmed, unavailable, unread, version_conflict, visibility,
    },
    media_jobs, settings,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .merge(crate::reading::routes())
        .route("/api/reading/search", get(catalog_search::search))
        .route("/api/reading/catalog", get(catalog_search::catalog))
        .route_layer(middleware::from_fn(handoff))
        .route("/api/reading/entries", post(write))
        .route("/api/reading/entries/{id}", patch(write).delete(write))
        .route("/api/reading/entries/{id}/sessions", post(write))
        .route("/api/reading/sessions/{id}", patch(write).delete(write))
}

pub(in crate::public) fn context() -> HardcoverContext {
    HardcoverContext {
        configured: integrations::configured("hardcover"),
        catalog: settings::hardcover_catalog().is_some(),
    }
}

/// What a search asks for. No other read needs Hardcover.
fn query(uri: &Uri) -> Result<Value, Response> {
    let Query(params) = Query::<Vec<(String, String)>>::try_from_uri(uri).map_err(|_| invalid())?;
    if uri.path() != "/api/reading/search" {
        return Err(unavailable());
    }
    search(&params)
}

/// Asks Hardcover where the stored catalogue is not enough.
async fn handoff(
    Extension(reader): Extension<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    mut req: Request,
    next: Next,
) -> Result<Response, Response> {
    let catalogue = req.extensions().get::<Catalogue>().cloned();
    let uri = req.uri().clone();
    req.extensions_mut().insert(context());
    let response = next.run(req).await;
    if response.status() != StatusCode::NO_CONTENT {
        return Ok(response);
    }
    let payload = query(&uri)?;
    if catalogue::enabled(true)
        && let Some(catalogue) = catalogue
    {
        return catalog_search::provider_books(
            &reader,
            &catalogue,
            &user.id,
            payload["query"].as_str().ok_or_else(invalid)?,
            payload["localFirst"] == true,
        )
        .await
        .map_err(IntoResponse::into_response);
    }
    let writer = writer.0.as_ref().ok_or_else(unavailable)?;
    let reply = media_jobs::run(writer, &user.id, "search-books", payload).await?;
    Ok(Json(reply).into_response())
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Add,
    Edit,
    Delete,
    Start,
    UpdateSession,
    DeleteSession,
}
use Action::*;

fn prepare(action: Action, v: &Value) -> Option<Value> {
    let mut data = fields(
        v,
        match action {
            Add => "hardcoverBookId status finishedOn",
            Edit => {
                "status finishedOn addedOn expectedVersion rating review privateNotes owned reviewHasSpoilers visibility"
            }
            Start => "startedOn finishedOn editionId expectedVersion",
            UpdateSession => {
                "startedOn finishedOn pausedOn finishPrecision progressPages progressSeconds progressPercent editionId expectedVersion"
            }
            Delete | DeleteSession => "expectedVersion",
        },
    );
    if action == Add {
        positive(&data["hardcoverBookId"])?;
    }
    if matches!(action, Add | Edit) && data.get("finishedOn").is_some() && data["status"] != "read"
    {
        return None;
    }
    for (k, x) in data.as_object_mut()? {
        if x.is_null()
            && (action == UpdateSession && k != "expectedVersion"
                || matches!(action, Edit | Add)
                    && matches!(
                        k.as_str(),
                        "rating" | "review" | "privateNotes" | "finishedOn"
                    ))
        {
            continue;
        }
        let ok = match k.as_str() {
            "status" => matches!(
                x.as_str(),
                Some(
                    "want_to_read"
                        | "currently_reading"
                        | "read"
                        | "paused"
                        | "did_not_finish"
                        | "ignored"
                )
            ),
            "startedOn" | "finishedOn" | "addedOn" | "pausedOn" => date(x).is_some(),
            "editionId" | "hardcoverBookId" | "expectedVersion" => positive(x).is_some(),
            "rating" => {
                let stars = x.as_f64()?;
                let rounded = (stars * 2.).round() / 2.;
                if !(0.5..=5.).contains(&stars) || (rounded - stars).abs() > 1e-9 {
                    return None;
                }
                *x = json!(rounded);
                true
            }
            "owned" | "reviewHasSpoilers" => x.is_boolean(),
            "visibility" => visibility(x),
            "review" | "privateNotes" => {
                *x = trimmed(x, 0, 20_000)?;
                true
            }
            "finishPrecision" => matches!(x.as_u64(), Some(0..=3)),
            "progressPages" | "progressSeconds" => x.as_u64().is_some_and(|x| x <= i32::MAX as u64),
            "progressPercent" => {
                let n = x.as_f64()?;
                if !(0.0..=100.0).contains(&n) {
                    return None;
                }
                *x = json!(format!("{n:.2}").parse::<f64>().ok()?);
                true
            }
            _ => false,
        };
        if !ok {
            return None;
        }
    }
    Some(data)
}

async fn write(
    State(reader): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    req: Request,
) -> Result<Response, Response> {
    let catalogue = req
        .extensions()
        .get::<Catalogue>()
        .cloned()
        .filter(|_| catalogue::enabled(true));
    let mut copy_cover = None;
    let uri = req.uri().clone();
    let parts = uri
        .path()
        .trim_start_matches("/api/reading/")
        .split('/')
        .collect::<Vec<_>>();
    let is_delete = req.method() == Method::DELETE;
    let action = match parts.as_slice() {
        ["entries"] => Add,
        ["entries", _] if is_delete => Delete,
        ["entries", _] => Edit,
        ["entries", _, "sessions"] => Start,
        ["sessions", _] if is_delete => DeleteSession,
        ["sessions", _] => UpdateSession,
        _ => return Err(invalid()),
    };
    let not_found = || {
        missing(if matches!(action, UpdateSession | DeleteSession) {
            "Reading session not found"
        } else {
            "Book not found"
        })
    };
    let id = parts
        .get(1)
        .map(|s| parse_uuid(s).ok_or_else(not_found))
        .transpose()?;
    let raw = if is_delete {
        deletion(&uri)?
    } else if action == Start && req.body().size_hint().upper() == Some(0) {
        json!({})
    } else {
        Value::Object(Input::<false>::from_request(req, &()).await?.fields)
    };
    let mut data = prepare(action, &raw).ok_or_else(invalid)?;
    if matches!(action, Edit | UpdateSession)
        && data
            .as_object()
            .unwrap()
            .keys()
            .all(|k| k == "expectedVersion")
    {
        return Err(bad("Nothing to change"));
    }
    let pool = writer.0.as_ref().ok_or_else(unavailable)?;
    let today = account_day(&reader, &user.id)
        .await
        .map_err(|e| e.repeat(Repeat::Safe).into_response())?;
    let op = Uuid::new_v4();
    let command = match action {
        Add => {
            let h = positive(&data["hardcoverBookId"]).ok_or_else(invalid)?;
            let bid = if let Some(catalogue) = catalogue {
                let (bid, url) = book_catalogue::book(&catalogue, &user.id, h)
                    .await
                    .map_err(|e| match e {
                        catalogue::Error::Missing => missing("Book not found"),
                        catalogue::Error::Waited => Contract::Web.busy(Repeat::Safe),
                        _ => unavailable(),
                    })?;
                copy_cover = url.map(|url| (catalogue, bid, url));
                bid
            } else {
                let book =
                    media_jobs::fetch(pool, &user.id, "catalog-book", json!({"hardcoverBookId":h}))
                        .await?;
                book["id"]
                    .as_str()
                    .and_then(parse_uuid)
                    .ok_or_else(unavailable)?
            };
            let status = data["status"].as_str().unwrap_or("want_to_read");
            let finished = if status == "read" && data.get("finishedOn").is_none() {
                Some(today)
            } else {
                date(&data["finishedOn"])
            };
            sqlx::query_scalar::<_, Value>(
                "SELECT public.kamille_api_add_book($1,$2,$3,$4,$5,$6,$7)",
            )
            .bind(&user.id)
            .bind(op)
            .bind(bid)
            .bind(h)
            .bind(status.to_owned())
            .bind(today)
            .bind(finished)
        }
        Edit | UpdateSession => {
            sqlx::query_scalar("SELECT public.kamille_api_media_edit($1,$2,$3,$4,$5,$6)")
                .bind(&user.id)
                .bind(op)
                .bind(id)
                .bind(if action == Edit { "entry" } else { "session" })
                .bind(data)
                .bind(today)
        }
        Delete => sqlx::query_scalar(
            "SELECT public.kamille_api_write_book_entry($1,$2,'delete',$3,NULL,$4,NULL,NULL)",
        )
        .bind(&user.id)
        .bind(op)
        .bind(id)
        .bind(data),
        Start | DeleteSession => {
            let (action, entry, session) = if action == Start {
                if data.get("startedOn").is_none() {
                    data["startedOn"] = if data.get("finishedOn").is_some() {
                        Value::Null
                    } else {
                        json!(today)
                    };
                }
                if data.get("finishedOn").is_none() {
                    data["finishedOn"] = Value::Null;
                }
                ("create", id, None)
            } else {
                ("delete", None, id)
            };
            sqlx::query_scalar(
                "SELECT public.kamille_api_write_reading_session($1,$2,$3,$4,NULL,$5,$6,NULL,NULL)",
            )
            .bind(&user.id)
            .bind(op)
            .bind(action)
            .bind(entry)
            .bind(session)
            .bind(data)
        }
    };
    let mut tx = pool.begin().await.map_err(database)?;
    let reply = command
        .persistent(*PREPARE)
        .fetch_one(&mut *tx)
        .await
        .map_err(
            |e| match e.as_database_error().and_then(|e| e.code()).as_deref() {
                Some("K0004") => not_found(),
                Some("K0031") => bad("That copies another read of this book."),
                Some("23505") => message(StatusCode::CONFLICT, "A read is already in progress."),
                _ => database(e),
            },
        )?;
    if let Some(code) = reply["code"].as_str() {
        return Err(match code {
            "not_found" | "read_not_found" => not_found(),
            "version_conflict" => version_conflict(),
            "hidden_by_admin" => hidden(),
            "finish_day_needed" => bad("Pick the day you finished this book"),
            _ => unavailable(),
        });
    }
    media_jobs::queue(&mut *tx, &user.id, "hardcover-push", json!({})).await?;
    tx.commit().await.map_err(database)?;
    if let Some((catalogue, id, url)) = copy_cover {
        // Only copy a public cover once the user's shelf entry exists.
        book_catalogue::cover(&catalogue, &user.id, id, url, &FileStore).await;
    }
    if is_delete {
        return Ok(Json(json!({"deleted":true})).into_response());
    }
    if action == UpdateSession {
        return Ok(Json(reply).into_response());
    }
    let raw = reply["id"].as_str().ok_or_else(unavailable)?;
    let detail = crate::reading::entry(State(reader), Extension(user), Path(raw.to_owned()))
        .await
        .map_err(unread)?;
    Ok((
        if matches!(action, Start | Add) {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        detail,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_valid_web_fields() {
        assert_eq!(
            prepare(
                Edit,
                &json!({"review":" hi ","rating":4.5,"ratingHalves":2,"hiddenByAdminAt":null})
            ),
            Some(json!({"review":"hi","rating":4.5}))
        );
        assert!(prepare(Edit, &json!({"rating":4.6})).is_none());
        assert!(prepare(Edit, &json!({"status":"paused","finishedOn":null})).is_none());
        assert!(prepare(UpdateSession, &json!({"finishPrecision":4})).is_none());
        assert!(prepare(UpdateSession, &json!({"progressPercent":null})).is_some());
    }
}
