use super::*;
use crate::public::{files, picture_changes, uploads};
use chrono::{DateTime, SecondsFormat, Utc};

fn expired() -> Response {
    problem(
        StatusCode::CONFLICT,
        "upload_expired",
        "This upload can no longer be used. Start a new one.",
    )
}
struct Command<'a> {
    pool: &'a PgPool,
    user: &'a str,
    key: Uuid,
    hash: String,
    action: &'static str,
}
impl Command<'_> {
    async fn submit(&self, id: Option<Uuid>, data: Value) -> Result<Value, Response> {
        let result = sqlx::query_scalar::<_, Value>(
            "SELECT public.kamille_api_mobile_picture($1,$2,$3,$4,$5,$6,$7)",
        )
        .bind(self.user)
        .bind(Uuid::new_v4())
        .bind(self.action)
        .bind(id)
        .bind(data)
        .bind(self.key)
        .bind(&self.hash)
        .persistent(*PREPARE)
        .fetch_one(self.pool)
        .await
        .map_err(|e| {
            if e.as_database_error().and_then(|db| db.code()).as_deref() == Some("K0002") {
                problem(
                    StatusCode::CONFLICT,
                    "idempotency_key_reused",
                    "This Idempotency-Key belongs to another request.",
                )
            } else {
                // Every picture command has an `Idempotency-Key`.
                ApiError::mobile(e).repeat(Repeat::Safe).into_response()
            }
        })?;
        match result["code"].as_str() {
            Some("expired") => Err(expired()),
            Some("missing") => Err(crate::not_found(if self.action == "set" {
                "Upload not found."
            } else {
                "There is no profile picture."
            })),
            Some("storage_full") => Err(problem(
                StatusCode::CONFLICT,
                "storage_full",
                "Your uploads have reached the 5 GB an account can store. Delete some photos to add more.",
            )),
            Some("limited") => Err(Contract::App.limited(result["seconds"].as_u64().unwrap_or(1))),
            Some(_) => Err(unavailable()),
            None => Ok(result),
        }
    }
}

pub(super) async fn reserve(
    Extension(Writer(writer)): Extension<Writer>,
    Extension(user): Extension<User>,
    input: AppInput<true, true>,
) -> Response {
    let (Some(pool), Some((key, hash))) = (writer, input.receipt) else {
        return unavailable();
    };
    let data = match upload_data(&input.fields, "profile", "picture") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let mime = data["contentType"].as_str().unwrap().to_string();
    let size = data["sizeBytes"].as_u64().unwrap();
    let cmd = Command {
        pool: &pool,
        user: &user.id,
        key,
        hash,
        action: "reserve",
    };
    let receipt = match cmd.submit(Some(Uuid::new_v4()), data).await {
        Ok(r) => r,
        Err(r) => return r,
    };
    upload_response(&receipt, &mime, size)
}

pub(in crate::public) fn upload_data(
    fields: &Map<String, Value>,
    category: &str,
    name: &str,
) -> Result<Value, Response> {
    let Some(mime) = fields
        .get("contentType")
        .and_then(Value::as_str)
        .map(|s| js_trim(s).to_ascii_lowercase())
        .filter(|s| {
            matches!(
                s.as_str(),
                "image/png" | "image/jpeg" | "image/gif" | "image/webp"
            )
        })
    else {
        return Err(invalid(
            true,
            "contentType",
            "Expected a JPEG, PNG, GIF or WebP picture.",
        ));
    };
    let max = std::env::var("MAX_UPLOAD_MB")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(10)
        .min(10);
    let Some(size) = fields
        .get("sizeBytes")
        .and_then(Value::as_u64)
        .filter(|n| (1..=max * 1048576).contains(n))
    else {
        return Err(invalid(true, "sizeBytes", "Invalid picture size."));
    };
    let Ok(mut data) = files::location() else {
        return Err(unavailable());
    };
    data["category"] = json!(category);
    data["filename"] = json!(name);
    data["slug"] = json!(name);
    data["contentType"] = json!(mime);
    data["sizeBytes"] = json!(size);
    Ok(data)
}

pub(in crate::public) fn upload_response(receipt: &Value, mime: &str, size: u64) -> Response {
    let (Some(at), Some(object), Some(id)) = (
        receipt["created"].as_i64(),
        receipt["key"].as_str(),
        receipt["result"]["id"].as_str(),
    ) else {
        return unavailable();
    };
    let Ok(url) = files::presign_put_at(object, mime, size, (at / 1000) as u64, 600) else {
        return unavailable();
    };
    let time = |ms| {
        DateTime::<Utc>::from_timestamp_millis(at + ms)
            .map(|d| d.to_rfc3339_opts(SecondsFormat::Millis, true))
    };
    let reply = json!({"id":id,"putUrl":url,"headers":{"Content-Type":mime},"putExpiresAt":time(600000),"useBefore":time(3600000)});
    writes::replay(
        (StatusCode::CREATED, Json(reply)).into_response(),
        receipt["replayed"] == true,
    )
}

fn refused(e: ApiError) -> Response {
    match e {
        e if uploads::held(&e) => problem(StatusCode::CONFLICT, "in_progress", uploads::CHECKING),
        ApiError::Web(StatusCode::NOT_FOUND, _) => problem(
            StatusCode::CONFLICT,
            "not_uploaded",
            "The picture has not arrived yet. Send it first.",
        ),
        ApiError::Web(StatusCode::BAD_REQUEST, _) => problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "picture_rejected",
            "The picture cannot be used.",
        ),
        e => unread(e),
    }
}

pub(super) async fn change<const BODY: bool>(
    State(reader): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    Extension(limits): Extension<Arc<Limits>>,
    input: AppInput<true, BODY>,
) -> Response {
    let (Some(pool), Some((key, hash))) = (&writer.0, input.receipt) else {
        return unavailable();
    };
    let (action, id) = match input.method {
        Method::PUT => {
            let Some(id) = input
                .fields
                .get("uploadId")
                .and_then(Value::as_str)
                .and_then(parse_uuid)
            else {
                return invalid(true, "uploadId", "Expected an upload ID.");
            };
            ("set", Some(id))
        }
        Method::PATCH => ("visibility", None),
        Method::DELETE => ("remove", None),
        _ => return Contract::App.error(StatusCode::METHOD_NOT_ALLOWED),
    };
    let show = match input.fields.get("isPublic").and_then(Value::as_bool) {
        Some(v) => v,
        None if !BODY => false,
        None => return invalid(true, "isPublic", "Expected a boolean."),
    };
    let cmd = Command {
        pool,
        user: &user.id,
        key,
        hash,
        action,
    };
    let mut reply = match cmd.submit(id, json!({})).await {
        Ok(r) => r,
        Err(r) => return r,
    };
    if let Some(id) = reply["prepare"].as_str().and_then(parse_uuid) {
        if action == "set" && reply["state"] != "verified" {
            if let Some(wait) = limits.hit(Bucket::Complete(user.id.clone())) {
                return Contract::App.limited(wait);
            }
            if let Err(e) = uploads::verify(pool, &user, id).await {
                return refused(e);
            }
        }
        let snapshot = match picture_changes::prepared(pool, &user.id, id, show).await {
            Ok(snapshot) => snapshot,
            Err(e) => return unread(e),
        };
        reply = match cmd
            .submit(Some(id), json!({"show":show,"snapshot":snapshot}))
            .await
        {
            Ok(r) => r,
            Err(r) => return r,
        };
    }
    let response = match reply["status"].as_u64() {
        Some(204) if !BODY => StatusCode::NO_CONTENT.into_response(),
        Some(200) if BODY => crate::mobile_settings::direct_me(&reader, &user, &writer)
            .await
            .into_response(),
        _ => return unavailable(),
    };
    picture_changes::hide(pool, &user.id, &reply["hidden"]).await;
    let response = Contract::App.repeat(response, Repeat::Safe);
    writes::replay(response, reply["replayed"] == true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::header::RETRY_AFTER;

    #[test]
    fn a_picture_that_is_still_held_is_not_sent_again_at_once() {
        let busy = |repeat| refused(ApiError::Busy(Contract::Web, repeat));
        let held = busy(Repeat::CheckFirst);
        assert_eq!(held.status(), StatusCode::CONFLICT);
        assert!(!held.headers().contains_key(RETRY_AFTER));
        let free = busy(Repeat::Safe);
        assert_eq!(free.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(free.headers()[RETRY_AFTER], "5");
    }
}
