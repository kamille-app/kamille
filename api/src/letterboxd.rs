//! Only normalized commands cross this boundary. Bun retains ZIP parsing,
//! provider access, limited-use upload links and the post-commit queue. The
//! app creates and starts an import here too. Both can be repeated without an
//! idempotency key: its import has the ID of the upload, and starting twice is
//! the same as starting once.
use crate::{database::PREPARE, parse_uuid, training_week::web_date, write_auth::VerifiedWrite};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::post,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) const MAX_BODY: usize = 1_048_576;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/watching/imports", post(write))
        .route("/api/watching/imports/upload", post(write))
        .route("/api/watching/imports/{id}/match", post(write))
        .route("/api/watching/imports/{id}/confirm", post(write))
        .route("/api/v1/watching/imports", post(write))
        .route("/api/v1/watching/imports/{id}/start", post(write))
        .layer(DefaultBodyLimit::max(MAX_BODY))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Export {
    id: String,
    upload_id: String,
    file_name: String,
    file_bytes: u32,
    counts: Counts,
    films: Vec<Film>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Counts {
    watches: u32,
    watched_without_date: u32,
    ratings: u32,
    reviews: u32,
    unused_reviews: u32,
    likes: u32,
    watchlist: u32,
    favourites: u32,
    ignored_files: u32,
    unreadable_rows: u32,
    truncated_reviews: u32,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Film {
    key: String,
    name: String,
    year: Option<u16>,
    film_uri: Option<String>,
    logs: Vec<Log>,
    watched_only: bool,
    shelf_rating: Option<u8>,
    liked: bool,
    watchlist: bool,
    favourite_position: Option<u8>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Log {
    external_id: String,
    watched_on: Option<String>,
    rating: Option<u8>,
    rewatch: bool,
    tags: Vec<String>,
    review: Option<String>,
    source: String,
}

fn text(s: &str, max: usize) -> bool {
    !s.is_empty() && !s.contains('\0') && s.encode_utf16().count() <= max
}
fn rating(n: Option<u8>) -> bool {
    matches!(n, None | Some(1..=10))
}

impl Film {
    fn valid(&self) -> bool {
        text(&self.name, 500)
            && self.key
                == format!(
                    "{}\u{1f}{}",
                    self.name,
                    self.year.map(|y| y.to_string()).unwrap_or_default()
                )
            && matches!(self.year, None | Some(1..=3000))
            && self.film_uri.as_ref().is_none_or(|u| text(u, 500))
            && rating(self.shelf_rating)
            && matches!(self.favourite_position, None | Some(1..=4))
            && self.logs.iter().all(|l| {
                text(&l.external_id, 500)
                    && l.watched_on.as_ref().is_none_or(|d| web_date(d).is_ok())
                    && rating(l.rating)
                    && l.tags.len() <= 20
                    && l.tags.iter().all(|t| text(t, 40))
                    && l.review.as_ref().is_none_or(|r| text(r, 20_000))
                    && matches!(l.source.as_str(), "diary" | "review")
            })
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Choice {
    id: String,
    key: String,
    choice: String,
    title_id: Option<String>,
}

fn canonical(s: &str) -> Option<Uuid> {
    parse_uuid(s).filter(|id| id.to_string() == s)
}

fn command(uri: &Uri, bytes: &[u8]) -> Option<(&'static str, Uuid, Value)> {
    let path = uri
        .path()
        .strip_prefix("/api/watching/imports")
        .or_else(|| uri.path().strip_prefix("/api/v1/watching/imports"))?;
    let (action, mut data) = match path {
        "/upload" => ("upload", crate::import_upload::upload(bytes)?),
        "" => {
            let input: Export = serde_json::from_slice(bytes).ok()?;
            canonical(&input.upload_id)?;
            if !(1..=10_485_760).contains(&input.file_bytes)
                || !text(&input.file_name, 180)
                || input.file_name.contains(['/', '\\'])
                || input.films.len() > 10_000
                || !input.films.iter().all(Film::valid)
            {
                return None;
            }
            ("create", serde_json::to_value(input).ok()?)
        }
        _ => {
            let (raw, action) = path.strip_prefix('/')?.split_once('/')?;
            let id = parse_uuid(raw)?;
            match action {
                "confirm" | "start" => ("confirm", json!({"id":id})),
                "match" => {
                    let input: Choice = serde_json::from_slice(bytes).ok()?;
                    if canonical(&input.id)? != id || !text(&input.key, 600) {
                        return None;
                    }
                    match (&*input.choice, input.title_id.as_deref()) {
                        ("skip" | "undo", None) => (),
                        ("title", Some(title)) if canonical(title).is_some() => (),
                        _ => return None,
                    }
                    ("match", serde_json::to_value(input).ok()?)
                }
                _ => return None,
            }
        }
    };
    // Reject positional records, omitted nullable fields and unrecognized data.
    if data != serde_json::from_slice::<Value>(bytes).ok()? {
        return None;
    }
    let id = canonical(data.as_object_mut()?.remove("id")?.as_str()?)?;
    Some((action, id, data))
}

fn receipt(action: &str, id: Uuid, value: Value) -> Option<Response> {
    let status = match action {
        "upload" if value == json!({"code":"unexecuted"}) => {
            return Some(
                (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response(),
            );
        }
        "upload" | "create" if value == json!({"id":id}) => StatusCode::OK,
        "create" if value == json!({"code":"upload_not_found"}) => StatusCode::NOT_FOUND,
        "create" if value == json!({"code":"import_running"}) => StatusCode::CONFLICT,
        "match" | "confirm" if value == json!({"code":"not_found"}) => StatusCode::NOT_FOUND,
        "match" if value == json!({"code":"closed"}) => StatusCode::CONFLICT,
        "match" if value == json!({"code":"film_not_found"}) => StatusCode::NOT_FOUND,
        "match" if value == json!({"code":"title_not_found"}) => StatusCode::BAD_REQUEST,
        "confirm" if value == json!({"code":"not_ready"}) => StatusCode::BAD_REQUEST,
        "match" if value == json!({"id":id,"filmId":canonical(value["filmId"].as_str()?)?}) => {
            StatusCode::OK
        }
        "confirm"
            if value == json!({"id":id,"status":"done","generation":null})
                || (value
                    == json!({"id":id,"status":"running","generation":value["generation"]})
                    && (value["generation"].is_null()
                        || matches!(value["generation"].as_i64(), Some(1..=2_147_483_647)))) =>
        {
            StatusCode::OK
        }
        _ => return None,
    };
    Some((status, Json(value)).into_response())
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "Letterboxd write failed"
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
    let Some((action, id, draft)) = command(&uri, &bytes) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_letterboxd($1,$2,$3,$4,$5)")
            .bind(v.user_id)
            .bind(v.operation_id)
            .bind(action)
            .bind(id)
            .bind(draft)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await;
    let reply = match result {
        Ok(value) => receipt(action, id, value),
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
    const ID: &str = "4b33259b-afaa-41c3-a67d-ecdb2ce37838";
    #[test]
    fn decisions_bind_to_one_preview_and_one_choice() {
        let uri = format!("/api/watching/imports/{ID}/match").parse().unwrap();
        let valid = |v: Value| command(&uri, &serde_json::to_vec(&v).unwrap()).is_some();
        let mut choice = json!({"id":ID,"key":"Film","choice":"skip","titleId":null});
        assert!(valid(choice.clone()));
        choice["titleId"] = json!(ID);
        assert!(!valid(choice.clone()));
        choice["choice"] = json!("title");
        assert!(valid(choice.clone()));
        choice["id"] = json!(Uuid::nil());
        assert!(!valid(choice));
        assert!(!valid(json!({"id":ID,"key":"Film","choice":"undo"})));
    }
    #[test]
    fn reject_invalid_films() {
        let mut film:Film=serde_json::from_value(json!({"key":"A\u{1f}2000","name":"A","year":2000,"filmUri":null,
            "logs":[{"externalId":"one","watchedOn":"2020-02-29","rating":8,"rewatch":true,"tags":["again"],"review":null,"source":"diary"}],
            "watchedOnly":false,"shelfRating":9,"liked":true,"watchlist":false,"favouritePosition":1})).unwrap();
        assert!(film.valid());
        film.logs[0].watched_on = Some("2021-02-29".into());
        assert!(!film.valid());
        film.logs.clear();
        film.year = None;
        assert!(!film.valid());
    }
    #[test]
    fn only_a_running_winner_can_enqueue() {
        let id = parse_uuid(ID).unwrap();
        let valid = |s: &str, g: Value| {
            receipt("confirm", id, json!({"id":id,"status":s,"generation":g})).is_some()
        };
        assert!(valid("running", json!(3)));
        assert!(valid("done", Value::Null));
        assert!(!valid("running", json!(0)));
        assert!(!valid("done", json!(1)));
        assert!(receipt("confirm", id, json!({"id":id,"status":"running"})).is_none());
    }
}
