//! Website food picture choices. The product cache and image processing stay with Bun.
use crate::staged_photo::Photo;
use crate::{database::PREPARE, parse_uuid, write_auth::VerifiedWrite};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{delete, post, put},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/nutrition/food-pictures", put(write))
        .route("/api/nutrition/food-pictures", delete(write))
        .route("/api/nutrition/food-pictures/own-upload", post(write))
        .route("/api/nutrition/food-pictures/own", post(write))
        .route("/api/v1/nutrition/entries/{id}/picture", put(write))
        .route("/api/v1/nutrition/entries/{id}/picture", delete(write))
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Input {
    key: String,
    change: Photo,
}

fn command(method: &Method, uri: &Uri, body: &[u8]) -> Option<(String, &'static str, Value)> {
    let input: Input = serde_json::from_slice(body).ok()?;
    if serde_json::to_value(&input).ok()? != serde_json::from_slice::<Value>(body).ok()? {
        return None;
    }
    let key = input.key;
    if key.is_empty()
        || key.encode_utf16().count() > 200
        || key.trim() != key
        || key.contains("  ")
        || key.chars().any(char::is_control)
    {
        return None;
    }
    let (action, data) = input.change.checked()?;
    // The app names one of the food's entries. The gateway found the food's
    // key from it, among the entries of the same account.
    if let Some(entry) = uri.path().strip_prefix("/api/v1/nutrition/entries/") {
        parse_uuid(entry.strip_suffix("/picture")?)?;
        return match (action, method.clone()) {
            ("claim" | "attach" | "pick", Method::PUT) | ("delete", Method::DELETE) => {
                Some((key, action, data))
            }
            _ => None,
        };
    }
    match (action, method.clone(), uri.path()) {
        ("reserve", Method::POST, "/api/nutrition/food-pictures/own-upload")
        | ("claim" | "attach", Method::POST, "/api/nutrition/food-pictures/own")
        | ("pick", Method::PUT, "/api/nutrition/food-pictures")
        | ("delete", Method::DELETE, "/api/nutrition/food-pictures") => Some((key, action, data)),
        _ => None,
    }
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "food picture write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

fn receipt(action: &str, data: &Value, value: Value) -> Option<Response> {
    if value == json!({"code":"not_found"}) && action != "attach" {
        return Some((StatusCode::NOT_FOUND, Json(value)).into_response());
    }
    if action == "reserve" && value == json!({"code":"unexecuted"}) {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    let expected = match action {
        "reserve" => json!({"id":parse_uuid(data["uploadId"].as_str()?)?}),
        "claim" => {
            json!({"id":parse_uuid(data["uploadId"].as_str()?)?,"claimed":value["claimed"].as_bool()?})
        }
        "attach" => {
            json!({"choice":"own","fileId":parse_uuid(data["copyId"].as_str()?)?,"pictureId":null})
        }
        "pick" => {
            json!({"choice":"picked","fileId":null,"pictureId":parse_uuid(data["pictureId"].as_str()?)?})
        }
        "delete" => json!({"choice":"none","fileId":null,"pictureId":null}),
        _ => return None,
    };
    (value == expected).then(|| Json(value).into_response())
}

async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some((key, action, data)) = command(&method, &uri, &body) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let value =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_food_picture($1,$2,$3,$4,$5)")
            .bind(verified.user_id)
            .bind(verified.operation_id)
            .bind(key)
            .bind(action)
            .bind(&data)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await;
    let reply = match value {
        Ok(value) => receipt(action, &data, value),
        Err(error) => {
            let code = error.as_database_error().and_then(|e| e.code());
            return failure(code.as_deref());
        }
    };
    let Some(reply) = reply else {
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
    const ID: &str = "7b99e94a-e9fd-5412-a882-9719e66841ce";
    #[test]
    fn only_the_expected_product_can_be_selected() {
        let path = "/api/nutrition/food-pictures".parse().unwrap();
        let body = json!({"key":"яблоко","change":{"action":"pick","code":"00045","pictureId":ID,"now":"2026-12-29T00:01:02.003Z"}});
        let parse = |v: &Value| command(&Method::PUT, &path, v.to_string().as_bytes());
        let (_, action, data) = parse(&body).unwrap();
        assert!(
            receipt(
                action,
                &data,
                json!({"choice":"picked","fileId":null,"pictureId":ID})
            )
            .is_some()
        );
        assert!(
            receipt(
                action,
                &data,
                json!({"choice":"none","fileId":null,"pictureId":null})
            )
            .is_none()
        );
        assert!(command(&Method::DELETE, &path, body.to_string().as_bytes()).is_none());
        for (key, value) in [
            ("code", json!("1.23")),
            ("userId", json!("other")),
            ("imageUrl", json!("private")),
            ("action", json!("delete")),
        ] {
            let mut bad = body.clone();
            bad["change"][key] = value;
            assert!(parse(&bad).is_none());
        }
        let mut bad = body.clone();
        bad["key"] = json!("x".repeat(201));
        assert!(parse(&bad).is_none());
        let entry = |method: Method, id: &str, body: &Value| {
            let uri = format!("/api/v1/nutrition/entries/{id}/picture")
                .parse()
                .unwrap();
            command(&method, &uri, body.to_string().as_bytes()).is_some()
        };
        let mut remove = body.clone();
        remove["change"] = json!({"action":"delete","now":"2026-12-29T00:01:02.003Z"});
        assert!(entry(Method::PUT, ID, &body));
        assert!(entry(Method::DELETE, ID, &remove));
        assert!(!entry(Method::DELETE, ID, &body));
        assert!(!entry(Method::PUT, ID, &remove));
        assert!(!entry(Method::PUT, "all", &body));
    }
}
