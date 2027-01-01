//! Keep the receipt and changes in the same transaction. Never hold a
//! transaction during object-store IO or while the image is decoded.
use super::*;
use crate::{
    ApiError,
    database::PREPARE,
    not_found,
    public::{Bucket, Limits, app_account::picture, uploads},
};

fn rejected() -> Response {
    (StatusCode::UNPROCESSABLE_ENTITY,Json(json!({"error":{"code":"photo_rejected","message":"This file is not a photo Kamille can read.","details":{"reason":"unreadable"}}}))).into_response()
}
fn bad() -> Response {
    invalid(true, "", "Invalid check-in data")
}
fn db_error(err: sqlx::Error) -> Response {
    match err.as_database_error().and_then(|e| e.code()).as_deref() {
        Some("K0002") => problem(
            StatusCode::CONFLICT,
            "idempotency_key_reused",
            "This Idempotency-Key belongs to another request.",
        ),
        Some("22023" | "22007" | "22008" | "22P02") => bad(),
        _ => ApiError::mobile(err).into_response(),
    }
}
pub(super) async fn apply<const K: bool, const B: bool>(
    reader: &PgPool,
    writer: &PgPool,
    user: &User,
    op: Change,
    target: Option<&str>,
    input: AppInput<K, B>,
    limits: &Limits,
) -> Result<Response, Response> {
    let (key, hash) = input.receipt.ok_or_else(unavailable)?;
    let photo = matches!(op, Reserve | Complete);
    let fields = Value::Object(input.fields);
    let (cmd, id, data) = match op {
        Reserve => (
            "reserve",
            Uuid::new_v4(),
            picture::upload_data(
                fields.as_object().ok_or_else(bad)?,
                "progress",
                "app-progress-photo",
            )?,
        ),
        Complete => (
            "complete",
            target
                .and_then(parse_uuid)
                .ok_or_else(|| not_found("Upload not found."))?,
            json!({}),
        ),
        _ => {
            let data = drafts::check_data(op, &fields, true).ok_or_else(bad)?;
            let (cmd, id) = if op == PostCheck {
                ("create", drafts::new_id(&fields).ok_or_else(bad)?)
            } else {
                (
                    if op == PatchCheck { "update" } else { "delete" },
                    target
                        .and_then(parse_uuid)
                        .ok_or_else(|| not_found("Check-in not found."))?,
                )
            };
            (cmd, id, data)
        }
    };
    let submit = || async {
        let v: Value = sqlx::query_scalar(if photo {
            "SELECT public.kamille_api_app_progress_photo($1,$2,$3,$4,$5,$6,$7)"
        } else {
            "SELECT public.kamille_api_app_check($1,$2,$3,$4,$5,$6,$7)"
        })
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .bind(cmd)
        .bind(id)
        .bind(&data)
        .bind(key)
        .bind(&hash)
        .persistent(*PREPARE)
        .fetch_one(writer)
        .await
        .map_err(db_error)?;
        Err(match v["code"].as_str() {
            None => return Ok(v),
            Some("missing") => not_found(if photo {
                "Upload not found."
            } else {
                "Check-in not found."
            }),
            Some("rejected") => rejected(),
            Some("expired") => problem(
                StatusCode::CONFLICT,
                "upload_expired",
                "This upload can no longer be used. Start a new one.",
            ),
            Some("imported") => problem(
                StatusCode::FORBIDDEN,
                "forbidden",
                "Imported check-ins can't be changed.",
            ),
            Some("id_taken") => problem(
                StatusCode::CONFLICT,
                "id_taken",
                "That id is already in use.",
            ),
            Some("empty") => invalid(true, "measurements", "Add a measurement or a photo"),
            Some("invalid_photo") => invalid(
                true,
                &format!("photoIds.{}", v["index"]),
                "is not a photo of this check-in or a finished upload",
            ),
            Some("limited") => Contract::App.limited(v["seconds"].as_u64().unwrap_or(1)),
            Some("storage_full") => problem(
                StatusCode::CONFLICT,
                "storage_full",
                "Your uploads have reached the 5 GB an account can store. Delete some photos to add more.",
            ),
            _ => unavailable(),
        })
    };
    let mut receipt = submit().await?;
    if op == Reserve {
        return Ok(picture::upload_response(
            &receipt,
            data["contentType"].as_str().ok_or_else(bad)?,
            data["sizeBytes"].as_u64().ok_or_else(bad)?,
        ));
    }
    if op == Complete && receipt["prepare"] == true {
        if let Some(seconds) = limits.hit(Bucket::Complete(user.id.clone())) {
            return Err(Contract::App.limited(seconds));
        }
        let _ = uploads::verify(writer, user, id)
            .await
            .map_err(|e| match e {
                ApiError::Web(StatusCode::NOT_FOUND, _) => problem(
                    StatusCode::CONFLICT,
                    "not_uploaded",
                    "The photo has not arrived yet. Send it first.",
                ),
                ApiError::Web(StatusCode::BAD_REQUEST, _) => rejected(),
                ApiError::Web(StatusCode::CONFLICT, _) => problem(
                    StatusCode::CONFLICT,
                    "in_progress",
                    "The photo is still being checked. Wait a few seconds, then try again.",
                ),
                ApiError::Waited(_) | ApiError::Busy(..) => e.into_response(),
                _ => unavailable(),
            })?;
        receipt = submit().await?;
    }
    let mut response = if op == Complete {
        if receipt["result"]["id"] != json!(id) {
            return Err(unavailable());
        }
        Json(json!({"id":id})).into_response()
    } else {
        answer(op, reader, writer, user, &receipt).await
    };
    if response.status().is_success() {
        if op == PostCheck {
            *response.status_mut() = StatusCode::CREATED;
        }
        if receipt["replayed"] == true {
            response
                .headers_mut()
                .insert("idempotency-replayed", HeaderValue::from_static("true"));
        }
    }
    Ok(response)
}
