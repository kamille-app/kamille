//! What the website's routes for books, for films and shows, and for imports share:
//! their refusals, and how they read the fields of a change.
use crate::{contract::Repeat, database::Error, reply::ApiError};
use axum::{
    extract::Query,
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
};
use kamille_shared::{
    pagination::param,
    text::{js_trim, query_number},
};
use serde_json::{Value, json};

pub fn invalid() -> Response {
    ApiError::Web(StatusCode::BAD_REQUEST, "Invalid request data").into_response()
}
pub fn unavailable() -> Response {
    ApiError::Web(StatusCode::SERVICE_UNAVAILABLE, "Media service unavailable").into_response()
}
/// For a statement that comes before a change, or is the change. So a busy
/// database saved nothing.
pub fn database(e: impl Into<Error>) -> Response {
    let failed = ApiError::database(e, "Failed to update media");
    failed.repeat(Repeat::Safe).into_response()
}
/// The change is saved and only its answer cannot be read. These routes have no
/// key, so a repeat could save it twice.
pub fn unread(e: ApiError) -> Response {
    e.repeat(Repeat::CheckFirst).into_response()
}
pub fn positive(v: &Value) -> Option<i32> {
    i32::try_from(v.as_i64()?).ok().filter(|x| *x > 0)
}

pub fn message(status: StatusCode, text: &'static str) -> Response {
    ApiError::Web(status, text).into_response()
}
pub fn bad(text: &'static str) -> Response {
    message(StatusCode::BAD_REQUEST, text)
}
pub fn missing(text: &'static str) -> Response {
    ApiError::not_found(text).into_response()
}
pub fn version_conflict() -> Response {
    message(
        StatusCode::CONFLICT,
        "This changed since you loaded it. Refresh and try again.",
    )
}
pub fn hidden() -> Response {
    message(
        StatusCode::CONFLICT,
        "An admin hid this post, so it stays private until an admin lifts that",
    )
}
/// What a request without a body says about the version it removes.
pub fn deletion(uri: &Uri) -> Result<Value, Response> {
    let Query(params) = Query::<Vec<(String, String)>>::try_from_uri(uri).map_err(|_| invalid())?;
    Ok(
        if let Some(raw) = param(&params, "version").filter(|s| !s.is_empty()) {
            let n = query_number(raw);
            if n.fract() != 0. || !(1.0..=i32::MAX as f64).contains(&n) {
                return Err(version_conflict());
            }
            json!({"expectedVersion":n as i32})
        } else {
            json!({})
        },
    )
}
pub fn date(v: &Value) -> Option<chrono::NaiveDate> {
    let text = v.as_str()?;
    let day = chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?;
    (text.len() == 10 && day.to_string() == text && text >= "0100-01-01").then_some(day)
}
pub fn visibility(v: &Value) -> bool {
    matches!(v.as_str(), Some("public" | "followers" | "private"))
}
pub fn trimmed(v: &Value, min: usize, max: usize) -> Option<Value> {
    let text = js_trim(v.as_str()?);
    (min..=max)
        .contains(&text.encode_utf16().count())
        .then(|| json!(text))
}
/// The named fields of `v` that are there.
pub fn fields(v: &Value, names: &str) -> Value {
    Value::Object(
        names
            .split_ascii_whitespace()
            .filter_map(|k| Some((k.to_owned(), v.get(k)?.clone())))
            .collect(),
    )
}

/// The text that somebody searches for, and whether stored titles are enough.
pub fn search(params: &[(String, String)]) -> Result<Value, Response> {
    let raw = param(params, "q").unwrap_or("").replace('\0', "");
    let q = js_trim(&raw);
    if !(1..=200).contains(&q.encode_utf16().count()) {
        return Err(invalid());
    }
    Ok(json!({"query":q,"localFirst":param(params, "source")!=Some("provider")}))
}
