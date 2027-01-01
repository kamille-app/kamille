//! The app's meal and food photo changes, which store their receipt with the
//! change.
use crate::{
    database::{BUSY, PREPARE, state},
    mobile_key, nutrition_photos, parse_uuid,
    staged_photo::Photo,
    write_auth::VerifiedWrite,
};
use axum::{
    Extension, Json,
    body::Bytes,
    extract::State,
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    data: T,
    key: String,
    hash: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FoodUpload {
    id: String,
    size_bytes: u32,
    content_type: String,
    day: String,
    bucket: String,
    region: String,
    http_base: String,
    cdn_base: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Removal {
    now: String,
    entry_id: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

struct Command {
    /// "meal", "food", "discard" or "delete".
    action: &'static str,
    /// A new upload, or what the address names.
    id: Option<Uuid>,
    data: Value,
    key: Uuid,
    hash: String,
}

// Refuses positional arrays, repeated or unknown fields and a missing null.
fn exact<T: DeserializeOwned + Serialize>(
    body: &[u8],
) -> Option<(T, Map<String, Value>, Uuid, String)> {
    let parsed: Envelope<T> = serde_json::from_slice(body).ok()?;
    let mut value: Value = serde_json::from_slice(body).ok()?;
    if serde_json::to_value(&parsed).ok()? != value {
        return None;
    }
    let Value::Object(data) = value["data"].take() else {
        return None;
    };
    let key = mobile_key(&parsed.key, &parsed.hash)?;
    Some((parsed.data, data, key, parsed.hash))
}

fn command(method: &Method, uri: &Uri, body: &[u8]) -> Option<Command> {
    // Match the path verbatim, without decoding or consulting the query.
    let path = uri.path().strip_prefix("/api/v1/nutrition/")?;
    let (action, id, data, key, hash) = if path == "photo-uploads" && method == Method::POST {
        let (_, data, key, hash) = exact::<nutrition_photos::Reservation>(body)?;
        let (id, _, _) = nutrition_photos::reservation(&serde_json::to_vec(&data).ok()?)?;
        let mut data = data;
        data.remove("id");
        ("meal", Some(id), data, key, hash)
    } else if let Some(entry) = path
        .strip_prefix("entries/")
        .and_then(|rest| rest.strip_suffix("/picture-uploads"))
        && method == Method::POST
    {
        let entry = parse_uuid(entry)?;
        let (upload, mut data, key, hash) = exact::<FoodUpload>(body)?;
        // The website's reservation has the same fields and limits.
        Photo::Reserve {
            now: "2000-01-01T00:00:00.000Z".into(),
            upload_id: upload.id.clone(),
            content_type: upload.content_type,
            size_bytes: upload.size_bytes,
            day: upload.day,
            bucket: upload.bucket,
            region: upload.region,
            http_base: upload.http_base,
            cdn_base: upload.cdn_base,
        }
        .checked()?;
        data.remove("id");
        data.insert("entryId".into(), json!(entry));
        ("food", Some(parse_uuid(&upload.id)?), data, key, hash)
    } else if let Some(id) = path.strip_prefix("photo-uploads/")
        && method == Method::DELETE
    {
        let id = parse_uuid(id)?;
        let (_, data, key, hash) = exact::<Nothing>(body)?;
        ("discard", Some(id), data, key, hash)
    } else if let Some(id) = path.strip_prefix("photos/")
        && method == Method::DELETE
    {
        let id = parse_uuid(id)?;
        let (removal, data, key, hash) = exact::<Removal>(body)?;
        // Without an entry the photo goes from every one, so an id that can't
        // be read must never look like none.
        if let Some(entry) = &removal.entry_id {
            parse_uuid(entry)?;
        }
        Photo::Delete { now: removal.now }.checked()?;
        ("delete", Some(id), data, key, hash)
    } else {
        return None;
    };
    Some(Command {
        action,
        id,
        data: Value::Object(data),
        key,
        hash,
    })
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some(BUSY) => (StatusCode::SERVICE_UNAVAILABLE, BUSY),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "mobile nutrition write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    // A photo is removed or not there. Only the others can be handed off.
    if value == json!({"code":"unexecuted"}) && cmd.action != "delete" {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    let replayed = value["replayed"].as_bool()?;
    let expected = match cmd.action {
        "meal" | "food" => {
            // A repeat names the upload that the first attempt made.
            let id = parse_uuid(value["result"]["id"].as_str()?)?;
            if !replayed && Some(id) != cmd.id {
                return None;
            }
            json!({"status":201,"result":{"id":id},"replayed":replayed})
        }
        "delete" => {
            let file = match &value["fileId"] {
                Value::Null => None,
                file if !replayed => Some(parse_uuid(file.as_str()?)?),
                _ => return None,
            };
            // The file only goes when no entry uses it any more.
            if !replayed && file.is_none() && cmd.data["entryId"].is_null() {
                return None;
            }
            json!({"status":204,"result":null,"replayed":replayed,"fileId":file})
        }
        _ => json!({"status":204,"result":null,"replayed":replayed}),
    };
    (value == expected).then(|| Json(value).into_response())
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&method, &uri, &body) else {
        return failure(Some("22023"));
    };
    let mut tx = match pool.begin().await {
        Ok(tx) => tx,
        Err(e) => return failure(state(&e).as_deref()),
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_mobile_photo($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(verified.user_id)
    .bind(verified.operation_id)
    .bind(cmd.action)
    .bind(cmd.id)
    .bind(&cmd.data)
    .bind(cmd.key)
    .bind(&cmd.hash)
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;
    let reply = match result {
        Ok(value) => checked_reply(&cmd, value),
        Err(error) => {
            let code = state(&error);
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
    // A handoff keeps the operation claim too. Never let Bun go on when the
    // outcome of the commit is unknown.
    if let Err(e) = tx.commit().await {
        return failure(state(&e).as_deref());
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "7B99e94A-E9fD-5412-A882-9719e66841CE";
    const OTHER: &str = "01299415-9e20-4d91-9bb9-7311eebea485";
    const NOW: &str = "2026-12-28T20:00:00.000Z";

    fn parse(method: Method, path: &str, data: Value) -> Option<Command> {
        let uri = format!("/api/v1/nutrition/{path}?id={OTHER}&entryId={OTHER}")
            .parse()
            .unwrap();
        let body = json!({"data":data,"key":OTHER,"hash":"a9".repeat(32)});
        command(&method, &uri, body.to_string().as_bytes())
    }
    fn meal() -> Value {
        json!({"id":OTHER,"entryIds":[ID.to_lowercase()],"sizeBytes":42,"contentType":"image/png",
            "day":"2026/02/28","bucket":"test","region":"west","httpBase":"https://example.test/","cdnBase":null})
    }
    fn food() -> Value {
        let mut data = meal();
        data.as_object_mut().unwrap().remove("entryIds");
        data
    }

    #[test]
    fn each_address_takes_only_its_own_method_and_command() {
        let uploads = format!("entries/{ID}/picture-uploads");
        let upload = format!("photo-uploads/{ID}");
        let photo = format!("photos/{ID}");
        let cases = [
            (Method::POST, "photo-uploads", meal(), "meal"),
            (Method::POST, &uploads, food(), "food"),
            (Method::DELETE, &upload, json!({}), "discard"),
            (
                Method::DELETE,
                &photo,
                json!({"now":NOW,"entryId":null}),
                "delete",
            ),
        ];
        for (i, (method, path, data, action)) in cases.iter().enumerate() {
            let cmd = parse(method.clone(), path, data.clone()).unwrap();
            assert_eq!(cmd.action, *action);
            assert_eq!(cmd.key, parse_uuid(OTHER).unwrap());
            assert!(parse(Method::PUT, path, data.clone()).is_none());
            let mut extra = data.clone();
            extra["userId"] = json!("other");
            assert!(parse(method.clone(), path, extra).is_none());
            for (j, (_, _, other, _)) in cases.iter().enumerate() {
                assert_eq!(parse(method.clone(), path, other.clone()).is_some(), i == j);
            }
        }
        // The address names the food, the upload and the photo.
        let cmd = parse(Method::POST, &uploads, food()).unwrap();
        assert_eq!(cmd.data["entryId"], ID.to_lowercase());
        assert_eq!(cmd.id, parse_uuid(OTHER));
        for (method, path, data) in [
            (Method::POST, "entries/x/picture-uploads", food()),
            (Method::DELETE, "photos/", json!({"now":NOW,"entryId":null})),
            (Method::DELETE, "photo-uploads/x", json!({})),
        ] {
            assert!(parse(method, path, data).is_none());
        }
    }

    #[test]
    fn an_unreadable_entry_never_removes_a_photo_from_all() {
        let path = format!("photos/{ID}");
        for data in [
            json!({"now":NOW}),
            json!({"now":NOW,"entryId":""}),
            json!({"now":NOW,"entryId":"all"}),
            json!({"now":"2026-12-28","entryId":null}),
        ] {
            assert!(parse(Method::DELETE, &path, data).is_none());
        }
        let raw = format!(
            r#"{{"data":{{"now":"{NOW}","entryId":"{ID}","entryId":null}},"key":"{OTHER}","hash":"{}"}}"#,
            "a9".repeat(32)
        );
        let uri = format!("/api/v1/nutrition/{path}").parse().unwrap();
        assert!(command(&Method::DELETE, &uri, raw.as_bytes()).is_none());
    }

    #[test]
    fn uploads_keep_the_limits_of_the_website() {
        let path = format!("entries/{ID}/picture-uploads");
        for (key, bad) in [
            ("sizeBytes", json!(0)),
            ("sizeBytes", json!(10485761)),
            ("contentType", json!("image/gif")),
            ("contentType", json!("image/heic")),
            ("day", json!("2026-02-28")),
            ("day", json!("2026/02/30")),
            ("id", json!("x")),
            ("entryId", json!(ID)),
            ("key", json!("users/other/photo.png")),
        ] {
            for (path, mut data) in [(path.as_str(), food()), ("photo-uploads", meal())] {
                data[key] = bad.clone();
                assert!(parse(Method::POST, path, data).is_none(), "{key}");
            }
        }
        let mut data = meal();
        data["entryIds"] = json!([]);
        assert!(parse(Method::POST, "photo-uploads", data).is_none());
    }

    #[test]
    fn receipts_match_the_request_or_are_a_failure() {
        let ok = |cmd: &Command, value: Value| checked_reply(cmd, value).is_some();
        let made =
            |id: &str, replayed: bool| json!({"status":201,"result":{"id":id},"replayed":replayed});
        let cmd = parse(Method::POST, "photo-uploads", meal()).unwrap();
        let first = ID.to_lowercase();
        assert!(ok(&cmd, made(OTHER, false)));
        assert!(ok(&cmd, made(&first, true)));
        assert!(!ok(&cmd, made(&first, false)));
        assert!(!ok(&cmd, json!({"id":OTHER})));

        let photo = format!("photos/{ID}");
        let gone = |file: Value, replayed: bool| json!({"status":204,"result":null,"replayed":replayed,"fileId":file});
        let all = parse(Method::DELETE, &photo, json!({"now":NOW,"entryId":null})).unwrap();
        let one = parse(Method::DELETE, &photo, json!({"now":NOW,"entryId":OTHER})).unwrap();
        assert!(ok(&all, gone(json!(OTHER), false)));
        assert!(ok(&all, gone(Value::Null, true)));
        assert!(!ok(&all, gone(Value::Null, false)));
        assert!(!ok(&all, gone(json!(OTHER), true)));
        assert!(!ok(&all, json!({"code":"unexecuted"})));
        assert!(ok(&one, gone(Value::Null, false)));
        assert!(!ok(
            &one,
            json!({"status":204,"result":null,"replayed":false})
        ));
    }
}
