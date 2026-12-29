//! The original stays private through the reservation, claim and replacement.
//! The app starts an upload and removes the photo under its own key. Using an
//! upload needs none: a repeat finds the photo in place.
use crate::staged_photo::Photo;
use crate::{database::PREPARE, mutations::mobile_key, parse_uuid, write_auth::VerifiedWrite};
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
use uuid::Uuid;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/recipes/{id}/photo-upload", post(write))
        .route("/api/recipes/{id}/photo", post(write))
        .route("/api/recipes/{id}/photo", delete(write))
        .route(
            "/api/v1/nutrition/recipes/{id}/photo-uploads",
            post(write_app),
        )
        .route("/api/v1/nutrition/recipes/{id}/photo", put(write_app))
        .route("/api/v1/nutrition/recipes/{id}/photo", delete(write_app))
        .layer(DefaultBodyLimit::max(8192))
}

fn command(method: &Method, uri: &Uri, body: &[u8]) -> Option<(Uuid, &'static str, Value)> {
    let target = uri.path().strip_prefix("/api/recipes/")?;
    let photo: Photo = serde_json::from_slice(body).ok()?;
    if serde_json::to_value(&photo).ok()? != serde_json::from_slice::<Value>(body).ok()? {
        return None;
    }
    let (action, data) = photo.checked()?;
    let raw = match (action, method.clone()) {
        ("reserve", Method::POST) => target.strip_suffix("/photo-upload")?,
        ("claim" | "attach", Method::POST) | ("delete", Method::DELETE) => {
            target.strip_suffix("/photo")?
        }
        _ => return None,
    };
    Some((parse_uuid(raw)?, action, data))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct App {
    data: Photo,
    #[serde(skip_serializing_if = "Option::is_none")]
    key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hash: Option<String>,
}

type Receipt = Option<(Uuid, String)>;
fn app_command(
    method: &Method,
    uri: &Uri,
    body: &[u8],
) -> Option<(Uuid, &'static str, Value, Receipt)> {
    let target = uri.path().strip_prefix("/api/v1/nutrition/recipes/")?;
    let app: App = serde_json::from_slice(body).ok()?;
    if serde_json::to_value(&app).ok()? != serde_json::from_slice::<Value>(body).ok()? {
        return None;
    }
    let (action, data) = app.data.checked()?;
    let (raw, keyed) = match (action, method) {
        ("reserve", &Method::POST) => (target.strip_suffix("/photo-uploads")?, true),
        ("claim" | "attach", &Method::PUT) => (target.strip_suffix("/photo")?, false),
        ("delete", &Method::DELETE) => (target.strip_suffix("/photo")?, true),
        _ => return None,
    };
    let receipt = match (app.key, app.hash) {
        (Some(key), Some(hash)) if keyed => Some((mobile_key(&key, &hash)?, hash)),
        (None, None) if !keyed => None,
        _ => return None,
    };
    Some((parse_uuid(raw)?, action, data, receipt))
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "recipe photo write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

fn receipt(id: Uuid, action: &str, data: &Value, value: Value) -> Option<Response> {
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
        "attach" => json!({"id":id,"fileId":parse_uuid(data["copyId"].as_str()?)?}),
        "delete" => json!({"id":id,"fileId":null}),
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
    let Some((id, action, data)) = command(&method, &uri, &body) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let value =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_recipe_photo($1,$2,$3,$4,$5)")
            .bind(verified.user_id)
            .bind(verified.operation_id)
            .bind(id)
            .bind(action)
            .bind(&data)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await;
    let reply = match value {
        Ok(value) => receipt(id, action, &data, value),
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

/// The outcome that is stored with the app's key. A repeat of a reservation
/// names the upload of the first request.
fn app_receipt(action: &str, data: &Value, value: Value) -> Option<Response> {
    if value.get("code").is_some() {
        return receipt(Uuid::nil(), action, data, value);
    }
    let replayed = value["replayed"].as_bool()?;
    let (status, result) = match action {
        "reserve" => {
            let id = parse_uuid(value["result"]["id"].as_str()?)?;
            if !replayed && Some(id) != parse_uuid(data["uploadId"].as_str()?) {
                return None;
            }
            (201, json!({"id":id}))
        }
        "delete" => (204, Value::Null),
        _ => return None,
    };
    (value == json!({"status":status,"result":result,"replayed":replayed}))
        .then(|| Json(value).into_response())
}

pub(crate) async fn write_app(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some((id, action, data, keyed)) = app_command(&method, &uri, &body) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let value = match &keyed {
        Some((key, hash)) => {
            sqlx::query_scalar::<_, Value>(
                "SELECT public.kamille_api_mobile_recipe_photo($1,$2,$3,$4,$5,$6,$7)",
            )
            .bind(verified.user_id)
            .bind(verified.operation_id)
            .bind(id)
            .bind(action)
            .bind(&data)
            .bind(key)
            .bind(hash)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await
        }
        None => {
            sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_recipe_photo($1,$2,$3,$4,$5)")
                .bind(verified.user_id)
                .bind(verified.operation_id)
                .bind(id)
                .bind(action)
                .bind(&data)
                .persistent(*PREPARE)
                .fetch_one(&mut *tx)
                .await
        }
    };
    let reply = match value {
        Ok(value) if keyed.is_some() => app_receipt(action, &data, value),
        Ok(value) => receipt(id, action, &data, value),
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
    const UPLOAD: &str = "ff697a08-2161-509c-b385-eb8bd2b5d294";
    const NOW: &str = "2026-12-29T00:01:02.003Z";
    #[test]
    fn binds_photo_action_and_copy_to_the_signed_request() {
        let path = format!("/api/recipes/{ID}/photo").parse().unwrap();
        let raw = json!({"action":"attach","now":NOW,"copyId":ID,"uploadId":UPLOAD,"width":2048,"height":1});
        let attach = |v: &Value| command(&Method::POST, &path, v.to_string().as_bytes());
        let (id, action, data) = attach(&raw).unwrap();
        assert!(receipt(id, action, &data, json!({"id":ID,"fileId":ID})).is_some());
        for reply in [
            json!({"id":ID,"fileId":UPLOAD}),
            json!({"id":ID,"fileId":ID,"key":"private"}),
            json!({"code":"unexecuted"}),
        ] {
            assert!(receipt(id, action, &data, reply).is_none());
        }
        for (key, val) in [
            ("width", json!(2049)),
            ("height", json!(0)),
            ("copyId", json!(UPLOAD)),
            ("userId", json!("other")),
            ("action", json!("delete")),
        ] {
            let mut bad = raw.clone();
            bad[key] = val;
            assert!(attach(&bad).is_none());
        }
        assert!(command(&Method::DELETE, &path, raw.to_string().as_bytes()).is_none());
        assert!(
            command(
                &Method::POST,
                &path,
                json!({"action":"claim","uploadId":UPLOAD,"now":NOW})
                    .to_string()
                    .as_bytes()
            )
            .is_some()
        );
    }

    #[test]
    fn the_app_needs_its_key_only_where_a_receipt_is_stored() {
        let base = format!("/api/v1/nutrition/recipes/{ID}");
        let app = |method: &Method, suffix: &str, body: &Value| {
            let uri = format!("{base}{suffix}?id=other").parse().unwrap();
            app_command(method, &uri, body.to_string().as_bytes())
        };
        let reserve = json!({
            "action":"reserve","now":NOW,"uploadId":UPLOAD,"contentType":"image/png","sizeBytes":9,
            "day":"2026/12/29","bucket":"b","region":"r","httpBase":"https://s3.example/","cdnBase":null
        });
        let claim = json!({"action":"claim","now":NOW,"uploadId":UPLOAD});
        let attach =
            json!({"action":"attach","now":NOW,"copyId":ID,"uploadId":UPLOAD,"width":2,"height":1});
        let remove = json!({"action":"delete","now":NOW});
        for (method, suffix, data, keyed) in [
            (Method::POST, "/photo-uploads", reserve, true),
            (Method::PUT, "/photo", claim, false),
            (Method::PUT, "/photo", attach, false),
            (Method::DELETE, "/photo", remove, true),
        ] {
            let plain = json!({"data":data});
            let signed = json!({"data":data,"key":ID,"hash":"0f".repeat(32)});
            let (right, wrong) = if keyed {
                (&signed, &plain)
            } else {
                (&plain, &signed)
            };
            let (id, _, _, receipt) = app(&method, suffix, right).unwrap();
            assert_eq!(id.to_string(), ID);
            assert_eq!(receipt.is_some(), keyed);
            assert!(app(&method, suffix, wrong).is_none());
            assert!(app(&method, suffix, &data).is_none());
            assert!(app(&method, "/copy", right).is_none());
            assert!(app(&Method::PATCH, suffix, right).is_none());
            for (field, bad) in [
                ("userId", json!("other")),
                ("key", json!("bad")),
                ("hash", json!("0F")),
            ] {
                let mut body = signed.clone();
                body[field] = bad;
                assert!(app(&method, suffix, &body).is_none(), "{field}");
            }
        }
    }

    #[test]
    fn a_repeated_upload_names_the_first_one() {
        let data = json!({"uploadId":UPLOAD});
        let status = |action: &str, value: Value| {
            app_receipt(action, &data, value).map(|reply| reply.status().as_u16())
        };
        let made =
            |id: &str, replayed: bool| json!({"status":201,"result":{"id":id},"replayed":replayed});
        assert_eq!(status("reserve", made(UPLOAD, false)), Some(200));
        assert_eq!(status("reserve", made(ID, true)), Some(200));
        assert_eq!(status("reserve", made(ID, false)), None);
        assert_eq!(status("delete", made(UPLOAD, false)), None);
        let gone = json!({"status":204,"result":null,"replayed":false});
        assert_eq!(status("delete", gone.clone()), Some(200));
        assert_eq!(status("reserve", gone), None);
        assert_eq!(status("reserve", json!({"code":"unexecuted"})), Some(204));
        assert_eq!(status("delete", json!({"code":"unexecuted"})), None);
        assert_eq!(status("delete", json!({"code":"not_found"})), Some(404));
    }
}
