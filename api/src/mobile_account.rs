//! The app's profile picture, iPhone registration and Apple Health switch.
//! Bun cleans pictures, signs uploads and moves hidden files. A device is
//! chosen by the signed digest of its own sign-in, and its token is only
//! stored: no reply, error or log line of this module can hold it.
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{Method, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, patch, post, put},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    database::PREPARE, file_visibility, mutations::mobile_key, parse_uuid, profile_photo, uploads,
    write_auth::VerifiedWrite,
};

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/me/picture-uploads", post(picture))
        .route("/api/v1/me/picture", put(picture))
        .route("/api/v1/me/picture", patch(picture))
        .route("/api/v1/me/picture", delete(picture))
        .route("/api/v1/push/device", put(device))
        .route("/api/v1/push/device", patch(device))
        .route("/api/v1/push/device", delete(device))
        .route("/api/v1/apple-health", put(connect_health))
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    data: Map<String, Value>,
    key: String,
    hash: String,
}

struct Keyed {
    data: Map<String, Value>,
    key: Uuid,
    hash: String,
}

fn keyed(body: &[u8]) -> Option<Keyed> {
    // Serde can also decode a struct from a positional array.
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let Envelope { data, key, hash } = serde_json::from_slice(body).ok()?;
    let key = mobile_key(&key, &hash)?;
    Some(Keyed { data, key, hash })
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "mobile account write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

// Validate before the commit. A refusal keeps its operation claim, and
// leaves the app's own key free, as an undone change in Bun does.
async fn finish(
    pool: PgPool,
    query: sqlx::query::QueryScalar<'_, sqlx::Postgres, Value, sqlx::postgres::PgArguments>,
    reply: impl FnOnce(Value) -> Option<Response>,
) -> Response {
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let reply = match query.persistent(*PREPARE).fetch_one(&mut *tx).await {
        Ok(value) => reply(value),
        Err(error) => {
            let code = error.as_database_error().and_then(|e| e.code());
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

fn receipt(value: &Value, status: u16, id: Option<Uuid>) -> bool {
    let Some(replayed) = value["replayed"].as_bool() else {
        return false;
    };
    // A repeated reservation names the upload that the first request started.
    let id = if replayed && id.is_some() {
        value["result"]["id"].as_str().and_then(parse_uuid)
    } else {
        id
    };
    let result = id.map(|id| json!({"id":id}));
    (status != 201 || result.is_some())
        && *value == json!({"status":status,"result":result,"replayed":replayed})
}

struct Picture {
    action: &'static str,
    file: Option<Uuid>,
    data: Value,
}

// The website's modules check their own part of a command.
fn picture_command(method: &Method, mut data: Map<String, Value>) -> Option<Picture> {
    let bytes = serde_json::to_vec(&data).ok()?;
    let (action, id_field) = match *method {
        Method::POST => {
            let (id, action, data) = uploads::command("/api/uploads/presign", &bytes)?;
            return (data["category"] == "profile").then_some(Picture {
                action,
                file: Some(id),
                data,
            });
        }
        Method::PUT => {
            profile_photo::command(&bytes)?;
            ("set", "fileId")
        }
        Method::PATCH => {
            file_visibility::command(&bytes)?;
            ("visibility", "fileId")
        }
        Method::DELETE if data.is_empty() => {
            return Some(Picture {
                action: "remove",
                file: None,
                data: json!({}),
            });
        }
        _ => return None,
    };
    let file = parse_uuid(data.remove(id_field)?.as_str()?)?;
    // Without a snapshot there is no file of this account to change.
    if !data["snapshot"].is_string() || (action == "set" && data["keepCurrent"] != false) {
        return None;
    }
    Some(Picture {
        action,
        file: Some(file),
        data: Value::Object(data),
    })
}

fn picture_reply(cmd: &Picture, value: Value) -> Option<Response> {
    if value == json!({"code":"unexecuted"}) {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    if cmd.action == "set" && value == json!({"code":"not_found"}) {
        return Some((StatusCode::NOT_FOUND, Json(value)).into_response());
    }
    let (status, id) = match cmd.action {
        "reserve" => (201, cmd.file),
        "remove" => (204, None),
        _ => (200, None),
    };
    receipt(&value, status, id).then(|| Json(value).into_response())
}

async fn picture(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    method: Method,
    body: Bytes,
) -> Response {
    let Some((key, hash, cmd)) =
        keyed(&body).and_then(|k| Some((k.key, k.hash, picture_command(&method, k.data)?)))
    else {
        return failure(Some("22023"));
    };
    let query = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_own_picture($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(&verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.action)
    .bind(cmd.file)
    .bind(&cmd.data)
    .bind(key)
    .bind(&hash);
    finish(pool, query, |value| picture_reply(&cmd, value)).await
}

struct Device {
    action: &'static str,
    session: String,
    data: Value,
}

fn device_command(method: &Method, mut data: Map<String, Value>) -> Option<Device> {
    let hex = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    };
    let session = data.remove("session")?.as_str()?.to_owned();
    if session.len() != 64 || !hex(&session) {
        return None;
    }
    let action = match *method {
        Method::PUT => {
            let token = data.get("token")?.as_str()?;
            if data.len() != 2
                || !(32..=400).contains(&token.len())
                || token.len() % 2 != 0
                || !hex(token)
                || !matches!(
                    data.get("environment")?.as_str()?,
                    "development" | "production"
                )
            {
                return None;
            }
            "register"
        }
        Method::PATCH if data.len() == 1 && data.get("enabled")?.is_boolean() => "switch",
        Method::DELETE if data.is_empty() => "remove",
        _ => return None,
    };
    Some(Device {
        action,
        session,
        data: Value::Object(data),
    })
}

fn device_reply(action: &str, value: Value) -> Option<Response> {
    if action == "register" && value == json!({"code":"signed_out"}) {
        return Some((StatusCode::CONFLICT, Json(value)).into_response());
    }
    if action == "switch" && value == json!({"code":"not_found"}) {
        return Some((StatusCode::NOT_FOUND, Json(value)).into_response());
    }
    let status = if action == "remove" { 204 } else { 200 };
    receipt(&value, status, None).then(|| Json(value).into_response())
}

async fn device(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    method: Method,
    body: Bytes,
) -> Response {
    let Some((key, hash, cmd)) =
        keyed(&body).and_then(|k| Some((k.key, k.hash, device_command(&method, k.data)?)))
    else {
        return failure(Some("22023"));
    };
    let query = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_push_device($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(&verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.action)
    .bind(&cmd.session)
    .bind(&cmd.data)
    .bind(key)
    .bind(&hash);
    finish(pool, query, |value| device_reply(cmd.action, value)).await
}

async fn connect_health(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    body: Bytes,
) -> Response {
    if body.as_ref() != b"{}" {
        return failure(Some("22023"));
    }
    let query = sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_connect_health($1,$2)")
        .bind(&verified.user_id)
        .bind(verified.operation_id);
    finish(pool, query, |value| {
        (value == json!({"connected":true})).then(|| Json(value).into_response())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "ae2166cd-2ed3-44d7-bbe6-a5bf4f238bf7";

    fn map(value: Value) -> Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn a_device_is_named_by_a_session_digest_and_nothing_else() {
        let session = "ab".repeat(32);
        let token = "0f".repeat(32);
        let register = json!({"session":session,"token":token,"environment":"production"});
        let cmd = device_command(&Method::PUT, map(register.clone())).unwrap();
        assert_eq!((cmd.action, cmd.session), ("register", session.clone()));
        assert!(cmd.data.get("session").is_none());
        for (field, value) in [
            ("session", json!("a-session-id")),
            ("session", json!("AB".repeat(32))),
            ("session", Value::Null),
            ("token", json!("0F".repeat(32))),
            ("token", json!("0f".repeat(15))),
            ("token", json!("0f".repeat(201))),
            ("token", json!("0".repeat(33))),
            ("environment", json!("sandbox")),
            ("userId", json!("other")),
        ] {
            let mut data = register.clone();
            data[field] = value;
            assert!(
                device_command(&Method::PUT, map(data)).is_none(),
                "{field} accepted"
            );
        }
        let switch = |data| device_command(&Method::PATCH, map(data));
        assert_eq!(
            switch(json!({"session":session,"enabled":false}))
                .unwrap()
                .action,
            "switch"
        );
        assert!(switch(json!({"session":session,"enabled":"false"})).is_none());
        assert!(switch(json!({"session":session,"enabled":true,"token":token})).is_none());
        let remove = |data| device_command(&Method::DELETE, map(data));
        assert_eq!(remove(json!({"session":session})).unwrap().action, "remove");
        assert!(remove(json!({"session":session,"token":token})).is_none());
        assert!(remove(json!({})).is_none());
    }

    #[test]
    fn refusals_belong_to_one_action_and_receipts_match_exactly() {
        let status = |action, value| device_reply(action, value).map(|r| r.status().as_u16());
        assert_eq!(status("register", json!({"code":"signed_out"})), Some(409));
        assert_eq!(status("switch", json!({"code":"signed_out"})), None);
        assert_eq!(status("switch", json!({"code":"not_found"})), Some(404));
        assert_eq!(status("remove", json!({"code":"not_found"})), None);
        assert_eq!(status("remove", json!({"code":"unexecuted"})), None);
        let saved = json!({"status":200,"result":null,"replayed":false});
        assert_eq!(status("register", saved.clone()), Some(200));
        assert_eq!(status("remove", saved), None);
        assert_eq!(
            status(
                "register",
                json!({"status":200,"result":null,"replayed":false,"token":"x"})
            ),
            None
        );
    }

    #[test]
    fn a_new_reservation_keeps_its_id_and_a_repeat_may_have_another() {
        let id = parse_uuid(ID);
        let other = "01234567-89ab-4cde-8f01-234567890abc";
        let made =
            |id: Value, replayed| json!({"status":201,"result":{"id":id},"replayed":replayed});
        assert!(receipt(&made(json!(ID), false), 201, id));
        assert!(!receipt(&made(json!(other), false), 201, id));
        assert!(receipt(&made(json!(other), true), 201, id));
        assert!(!receipt(&made(json!("bad"), true), 201, id));
        assert!(!receipt(
            &json!({"status":201,"result":null,"replayed":true}),
            201,
            id
        ));
    }

    #[test]
    fn picture_commands_need_an_owned_snapshot_and_the_profile_category() {
        let set = json!({"fileId":ID,"snapshot":"321","visibility":"private","keepCurrent":false});
        let cmd = picture_command(&Method::PUT, map(set.clone())).unwrap();
        assert_eq!((cmd.action, cmd.file), ("set", parse_uuid(ID)));
        assert!(cmd.data.get("fileId").is_none());
        for (field, value) in [
            ("snapshot", Value::Null),
            ("keepCurrent", json!(true)),
            ("userId", json!("other")),
        ] {
            let mut data = set.clone();
            data[field] = value;
            assert!(picture_command(&Method::PUT, map(data)).is_none());
        }
        let show = json!({"fileId":ID,"isPublic":true,"snapshot":"321","move":null});
        assert_eq!(
            picture_command(&Method::PATCH, map(show)).unwrap().action,
            "visibility"
        );
        let mut reserve = json!({
            "id":ID,"sizeBytes":12,"contentType":"image/png","day":"2026/12/28","bucket":"b",
            "region":"r","httpBase":"https://storage.test/b/","cdnBase":null,
            "category":"profile","filename":"picture","slug":"picture"
        });
        assert_eq!(
            picture_command(&Method::POST, map(reserve.clone()))
                .unwrap()
                .action,
            "reserve"
        );
        reserve["category"] = json!("general");
        assert!(picture_command(&Method::POST, map(reserve)).is_none());
        assert!(picture_command(&Method::DELETE, map(json!({"fileId":ID}))).is_none());
    }
}
