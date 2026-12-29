//! Meal photo commands refer only to registry IDs. The original upload and
//! the processed copy never pass through the private writer.
use crate::{database::PREPARE, parse_uuid, write_auth::VerifiedWrite};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{delete, post},
};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/nutrition/photos/uploads", post(reserve))
        .route("/api/nutrition/photos/uploads/{id}/attach", post(write))
        .route("/api/nutrition/photos/{id}", delete(write))
        .route("/api/v1/nutrition/photo-uploads/{id}/attach", post(write))
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Photo {
    Claim {
        now: String,
    },
    Attach {
        now: String,
        original_id: String,
        copy_id: String,
        width: u16,
        height: u16,
    },
    Delete {
        now: String,
        entry_id: Option<String>,
    },
}
fn command(method: &Method, uri: &Uri, body: &[u8]) -> Option<(Uuid, &'static str, Value)> {
    // The app attaches at an address of its own. It removes a photo together
    // with its idempotency key, in mobile_nutrition_writes.rs.
    let (target, attach) = match uri.path().strip_prefix("/api/v1/nutrition/photo-uploads/") {
        Some(rest) => ("", rest.strip_suffix("/attach")),
        None => {
            let target = uri.path().strip_prefix("/api/nutrition/photos/")?;
            let upload = target.strip_prefix("uploads/");
            (target, upload.and_then(|id| id.strip_suffix("/attach")))
        }
    };
    let photo: Photo = serde_json::from_slice(body).ok()?;
    let mut data = serde_json::to_value(&photo).ok()?;
    // Deletion from every entry requires an explicit null. Missing fields
    // and malformed selectors must never expand the scope of a removal.
    if data != serde_json::from_slice::<Value>(body).ok()? {
        return None;
    }
    let (action, raw, now) = match (&photo, method.clone()) {
        (Photo::Delete { now, entry_id }, Method::DELETE) => {
            if let Some(key) = entry_id {
                parse_uuid(key)?;
            }
            ("delete", target, now)
        }
        (Photo::Claim { now }, Method::POST) => ("claim", attach?, now),
        (
            Photo::Attach {
                now,
                original_id,
                copy_id,
                width: 1..=2048,
                height: 1..=2048,
            },
            Method::POST,
        ) if parse_uuid(original_id)? != parse_uuid(copy_id)? => ("attach", attach?, now),
        _ => return None,
    };
    if now
        .parse::<DateTime<Utc>>()
        .ok()?
        .to_rfc3339_opts(SecondsFormat::Millis, true)
        != *now
    {
        return None;
    }
    data.as_object_mut()?.remove("action");
    Some((parse_uuid(raw)?, action, data))
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "meal photo write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

fn ids(value: &Value) -> Option<Vec<Uuid>> {
    let ids: Vec<Uuid> = value
        .as_array()?
        .iter()
        .map(|v| parse_uuid(v.as_str()?))
        .collect::<Option<_>>()?;
    (ids.len() <= 20 && ids.iter().enumerate().all(|(i, id)| !ids[..i].contains(id))).then_some(ids)
}

fn receipt(id: Uuid, action: &str, data: &Value, value: Value) -> Option<Response> {
    let expected = match action {
        "claim" => {
            let kind = value["kind"].as_str()?;
            if !matches!(
                kind,
                "claimed" | "attached" | "expired" | "busy" | "missing" | "failed"
            ) {
                return None;
            }
            json!({"id":id,"kind":kind})
        }
        "attach" if value == json!({"code":"unexecuted"}) => {
            return Some(
                (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response(),
            );
        }
        "attach" => {
            let photo = parse_uuid(value["photoId"].as_str()?)?;
            let entries = ids(&value["entryIds"])?;
            if entries.is_empty() {
                return None;
            }
            json!({"id":id,"photoId":photo,"entryIds":entries})
        }
        "delete" if value == json!({"code":"photo_not_found"}) => {
            return Some((StatusCode::NOT_FOUND, Json(value)).into_response());
        }
        "delete" => {
            let remaining = ids(&value["remainingEntryIds"])?;
            let file = if remaining.is_empty() {
                Some(parse_uuid(value["fileId"].as_str()?)?)
            } else {
                if remaining.contains(&parse_uuid(data["entryId"].as_str()?)?) {
                    return None;
                }
                None
            };
            json!({"id":id,"remainingEntryIds":remaining,"fileId":file})
        }
        _ => return None,
    };
    (value == expected).then(|| Json(value).into_response())
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Reservation {
    id: String,
    entry_ids: Vec<String>,
    size_bytes: u32,
    content_type: String,
    day: String,
    bucket: String,
    region: String,
    http_base: String,
    cdn_base: Option<String>,
}

pub(crate) fn reservation(bytes: &[u8]) -> Option<(Uuid, Vec<Uuid>, Value)> {
    let request: Reservation = serde_json::from_slice(bytes).ok()?;
    let mut data = serde_json::to_value(&request).ok()?;
    if data != serde_json::from_slice::<Value>(bytes).ok()?
        || !(1..=10485760).contains(&request.size_bytes)
        || !matches!(
            request.content_type.as_str(),
            "image/jpeg" | "image/png" | "image/webp"
        )
        || request.day.contains('-')
        || crate::training_week::web_date(&request.day.replace('/', "-")).is_err()
        || request.entry_ids.is_empty()
    {
        return None;
    }
    let fields = data.as_object_mut()?;
    fields.remove("id");
    let entries = ids(&fields.remove("entryIds")?)?;
    Some((parse_uuid(&request.id)?, entries, data))
}

async fn reserve(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    body: Bytes,
) -> Response {
    let Some((id, entries, data)) = reservation(&body) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_reserve_meal($1,$2,$3,$4,$5)")
            .bind(verified.user_id)
            .bind(verified.operation_id)
            .bind(id)
            .bind(entries)
            .bind(data)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await;
    let reply = match result {
        Ok(value) if value == json!({"id":id}) => Json(value).into_response(),
        Ok(value) if value == json!({"code":"unexecuted"}) => {
            (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response()
        }
        Ok(_) => return failure(None),
        Err(e) => return failure(e.as_database_error().and_then(|e| e.code()).as_deref()),
    };
    if tx.commit().await.is_err() {
        return failure(None);
    }
    reply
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
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_nutrition_photo($1,$2,$3,$4,$5)")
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

#[cfg(test)]
mod tests {
    #[test]
    fn reservations_bind_one_to_twenty_distinct_entries() {
        let request = json!({"id":Uuid::nil(),"entryIds":[Uuid::max()],"sizeBytes":42,"contentType":"image/png","day":"2026/02/28","bucket":"test","region":"west","httpBase":"https://example.test/","cdnBase":null});
        assert!(reservation(request.to_string().as_bytes()).is_some());
        for (key, v) in [
            ("entryIds", json!([])),
            ("entryIds", json!([Uuid::max(), Uuid::max()])),
            ("day", json!("2026/02/29")),
            ("key", json!("foreign")),
            ("contentType", json!("text/plain")),
        ] {
            let mut bad = request.clone();
            bad[key] = v;
            assert!(reservation(bad.to_string().as_bytes()).is_none());
        }
    }

    use super::*;
    const ID: &str = "ae2166cd-2ed3-44d7-bbe6-a5bf4f238bf7";
    const COPY: &str = "01299415-9e20-4d91-9bb9-7311eebea485";
    const NOW: &str = "2026-09-24T20:00:00.000Z";

    #[test]
    fn requires_own_phase_and_explicit_removal_scope() {
        let attach = format!("/api/nutrition/photos/uploads/{ID}/attach")
            .parse()
            .unwrap();
        let remove = format!("/api/nutrition/photos/{ID}").parse().unwrap();
        let valid = |method, uri, body: Value| {
            command(&method, uri, &serde_json::to_vec(&body).unwrap()).is_some()
        };
        assert!(valid(
            Method::POST,
            &attach,
            json!({"now":NOW,"action":"claim"})
        ));
        assert!(valid(
            Method::DELETE,
            &remove,
            json!({"now":NOW,"action":"delete","entryId":null})
        ));
        assert!(!valid(
            Method::DELETE,
            &remove,
            json!({"now":NOW,"action":"delete"})
        ));
        // The app's address only attaches, whatever the command says.
        for (path, expected) in [
            (format!("/api/v1/nutrition/photo-uploads/{ID}/attach"), true),
            (format!("/api/v1/nutrition/photo-uploads/{ID}"), false),
            (format!("/api/v1/nutrition/photos/{ID}/attach"), false),
        ] {
            let uri: Uri = path.parse().unwrap();
            let sends =
                |method, body: Value| command(&method, &uri, body.to_string().as_bytes()).is_some();
            assert_eq!(
                sends(Method::POST, json!({"now":NOW,"action":"claim"})),
                expected
            );
            assert!(!sends(
                Method::DELETE,
                json!({"now":NOW,"action":"delete","entryId":null})
            ));
        }
        assert!(!valid(
            Method::POST,
            &attach,
            json!({"now":NOW,"action":"delete","entryId":ID})
        ));
        assert!(!valid(
            Method::POST,
            &attach,
            json!({"now":NOW,"action":"claim","userId":"other"})
        ));
        let mut save = json!({"now":NOW,"action":"attach","originalId":ID,"copyId":COPY,"width":2048,"height":1});
        assert!(valid(Method::POST, &attach, save.clone()));
        for (k, v) in [
            ("copyId", json!(ID)),
            ("width", json!(2049)),
            ("height", json!(0)),
            ("key", json!("secret")),
        ] {
            let old = save[k].take();
            save[k] = v;
            assert!(!valid(Method::POST, &attach, save.clone()));
            save[k] = old;
        }
        let raw = format!(r#"{{"now":"{NOW}","action":"delete","entryId":"{ID}","entryId":null}}"#);
        assert!(command(&Method::DELETE, &remove, raw.as_bytes()).is_none());
    }

    #[test]
    fn refuses_inconsistent_receipts_or_storage_details() {
        let id = parse_uuid(ID).unwrap();
        assert!(
            receipt(
                id,
                "delete",
                &json!({"entryId":ID}),
                json!({"id":ID,"fileId":null,"remainingEntryIds":[COPY]})
            )
            .is_some()
        );
        for (action, reply) in [
            ("claim", json!({"id":ID,"kind":"claimed","key":"secret"})),
            ("attach", json!({"id":ID,"photoId":COPY,"entryIds":[]})),
            (
                "delete",
                json!({"id":ID,"remainingEntryIds":[],"fileId":null}),
            ),
            (
                "delete",
                json!({"id":ID,"remainingEntryIds":[COPY],"fileId":ID}),
            ),
            ("delete", json!({"code":"unexecuted"})),
        ] {
            assert!(receipt(id, action, &json!({"entryId":null}), reply).is_none());
        }
    }
}
