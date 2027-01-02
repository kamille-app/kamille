//! Keep the receipt and changes in the same transaction. Never hold a
//! transaction during object-store IO or while the image is decoded.
use super::*;
use crate::{
    ApiError,
    database::PREPARE,
    not_found,
    public::{Bucket, Limits},
};
use kamille_platform::{
    reply::{CHECKING, held},
    uploads,
};

fn rejected() -> Response {
    (StatusCode::UNPROCESSABLE_ENTITY,Json(json!({"error":{"code":"photo_rejected","message":"This file is not a photo Kamille can read.","details":{"reason":"unreadable"}}}))).into_response()
}
fn checking() -> Response {
    problem(StatusCode::CONFLICT, "in_progress", CHECKING)
}
fn refused(e: ApiError) -> Response {
    match e {
        e if held(&e) => checking(),
        ApiError::Web(StatusCode::NOT_FOUND, _) => problem(
            StatusCode::CONFLICT,
            "not_uploaded",
            "The photo has not arrived yet. Send it first.",
        ),
        ApiError::Web(StatusCode::BAD_REQUEST, _) => rejected(),
        ApiError::Waited(_) | ApiError::Busy(..) => e.into_response(),
        _ => unavailable(),
    }
}
fn bad() -> Response {
    invalid(true, "", "Invalid check-in data")
}
fn db_error(err: sqlx::Error) -> Response {
    match err.as_database_error().and_then(|e| e.code()).as_deref() {
        Some("K0002") => key_reused(),
        Some("22023" | "22007" | "22008" | "22P02") => bad(),
        _ => ApiError::mobile(err).into_response(),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Change {
    Add,
    Edit,
    Remove,
    Reserve,
    Complete,
}
use Change::*;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/fitness/body-check-ins",
            post(|limits: Allowed, asked: Asked<true, true>| change(limits, asked, Add)),
        )
        .route(
            "/api/v1/fitness/body-check-ins/{id}",
            patch(|limits: Allowed, asked: Asked<true, true>| change(limits, asked, Edit)),
        )
        .route(
            "/api/v1/fitness/body-check-ins/{id}",
            delete(|limits: Allowed, asked: Asked<true, false>| change(limits, asked, Remove)),
        )
        .route(
            "/api/v1/fitness/photo-uploads",
            post(|limits: Allowed, asked: Asked<true, true>| change(limits, asked, Reserve)),
        )
        .route(
            "/api/v1/fitness/photo-uploads/{id}/complete",
            post(|limits: Allowed, asked: Asked<true, false>| change(limits, asked, Complete)),
        )
}

type Allowed = Extension<std::sync::Arc<Limits>>;

async fn change<const BODY: bool>(
    Extension(limits): Allowed,
    asked: Asked<true, BODY>,
    op: Change,
) -> Response {
    again(
        apply(&asked, op, &limits)
            .await
            .unwrap_or_else(|refused| refused),
    )
}

async fn apply<const BODY: bool>(
    asked: &Asked<true, BODY>,
    op: Change,
    limits: &Limits,
) -> Result<Response, Response> {
    let (key, hash) = asked.key()?;
    let (writer, user) = (&asked.writer, &asked.user);
    let photo = matches!(op, Reserve | Complete);
    let fields = asked.fields();
    let (cmd, id, data) = match op {
        Reserve => (
            "reserve",
            Uuid::new_v4(),
            uploads::request(
                fields.as_object().ok_or_else(bad)?,
                "progress",
                "app-progress-photo",
            )?,
        ),
        Complete => (
            "complete",
            asked.id().ok_or_else(|| not_found("Upload not found."))?,
            json!({}),
        ),
        _ => {
            let data = draft(op, &fields).ok_or_else(bad)?;
            let (cmd, id) = if op == Add {
                ("create", drafts::new_id(&fields).ok_or_else(bad)?)
            } else {
                (
                    if op == Edit { "update" } else { "delete" },
                    asked.id().ok_or_else(|| not_found("Check-in not found."))?,
                )
            };
            (cmd, id, data)
        }
    };
    let submit = || async {
        let mut tx = writer.begin().await.map_err(db_error)?;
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
        .bind(hash)
        .persistent(*PREPARE)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_error)?;
        // SQL calls a photo expired too while a check holds it. The answer above
        // has locked its row, so this sees it in the same state.
        let claim = if op == Complete && v["code"] == "expired" {
            match uploads::record(&mut *tx, &user.id, id, "lookup", json!({})).await {
                Ok(file) if file["status"] == "uploaded" => Some(file["pending"] == true),
                // It is deleted.
                Ok(_) | Err(uploads::Error::Missing) => None,
                Err(e) => return Err(refused(e.into())),
            }
        } else {
            None
        };
        tx.commit().await.map_err(db_error)?;
        match claim {
            // The check that held it ended long ago, so another one can begin.
            Some(true) => return Ok(json!({"prepare":true})),
            Some(false) => return Err(checking()),
            None => {}
        }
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
        let mime = data["contentType"].as_str().ok_or_else(bad)?;
        let size = data["sizeBytes"].as_u64().ok_or_else(bad)?;
        let signed = uploads::signed_put(&receipt, mime, size);
        return Ok(signed.map_or_else(unavailable, IntoResponse::into_response));
    }
    if op == Complete && receipt["prepare"] == true {
        if let Some(seconds) = limits.hit(Bucket::Complete(user.id.clone())) {
            return Err(Contract::App.limited(seconds));
        }
        uploads::verify(writer, user, id)
            .await
            .map_err(|e| refused(e.into()))?;
        receipt = submit().await?;
    }
    let mut response = if op == Complete {
        if receipt["result"]["id"] != json!(id) {
            return Err(unavailable());
        }
        Json(json!({"id":id})).into_response()
    } else if receipt["status"] == 204 {
        StatusCode::NO_CONTENT.into_response()
    } else {
        let id = receipt["result"]["id"].as_str().and_then(parse_uuid);
        show(asked, id.ok_or_else(failed)?).await
    };
    if response.status().is_success() {
        if op == Add {
            *response.status_mut() = StatusCode::CREATED;
        }
        if receipt["replayed"] == true {
            mark_replayed(&mut response);
        }
    }
    Ok(response)
}

async fn show<const BODY: bool>(asked: &Asked<true, BODY>, id: Uuid) -> Response {
    crate::body_checks::detail(
        Extension(Writer(Some(asked.writer.clone()))),
        State(asked.reader.clone()),
        Extension(asked.user.clone()),
        Path(id.to_string()),
    )
    .await
    .into_response()
}

fn draft(op: Change, fields: &Value) -> Option<Value> {
    if op == Remove {
        return Some(json!({}));
    }
    let mut data = json!({});
    if op == Add {
        data["id"] = json!(drafts::new_id(fields)?);
        fields.get("date")?;
        fields.get("measurements")?;
    }
    // Supplying an empty photo list on PATCH removes the current photos.
    if let Some(files) = fields.get("photoIds") {
        let files = files.as_array()?;
        if files.len() > 6 {
            return None;
        }
        data["photos"] = json!(
            files
                .iter()
                .map(|item| parse_uuid(item.as_str()?))
                .collect::<Option<Vec<_>>>()?
        );
    }
    if let Some(day) = fields.get("date") {
        data["date"] = day.clone()
    }
    if op == Add || fields.get("notes").is_some() {
        data["notes"] = drafts::text(&fields["notes"])?
    }
    if let Some(rows) = fields.get("measurements") {
        let rows = rows.as_array()?;
        if rows.len() > 20 {
            return None;
        }
        let mut values = Vec::new();
        let mut names = std::collections::HashSet::new();
        for row in rows {
            if !names.insert(js_trim(row["name"].as_str()?).to_lowercase()) {
                return None;
            }
            let value = row["value"].as_f64()?;
            if !(0.01..=99999.99).contains(&value) {
                return None;
            }
            values.push(json!({"name":js_trim(row["name"].as_str()?),"value":decimal(value)?,"kind":row["kind"].as_str()?,"unit":js_trim(row["unit"].as_str()?)}))
        }
        data["measurements"] = json!(values)
    }
    Some(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::header::RETRY_AFTER;
    const ID: &str = "51b3e281-09e9-41e3-bfea-d28358f35e03";

    /// Through the same last step as every change here.
    #[test]
    fn a_photo_that_is_still_held_is_not_sent_again_at_once() {
        let busy = |repeat| again(refused(ApiError::Busy(Contract::Web, repeat)));
        let held = busy(Repeat::CheckFirst);
        assert_eq!(held.status(), StatusCode::CONFLICT);
        assert!(!held.headers().contains_key(RETRY_AFTER));
        let free = busy(Repeat::Safe);
        assert_eq!(free.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(free.headers()[RETRY_AFTER], "5");
    }

    #[test]
    fn checkin_units_and_photo_edit_semantics() {
        let data = json!({"measurements":[{"kind":"weight","value":64.125,"unit":"kg","name":" Weight "}],"notes":"   "});
        let saved = draft(Edit, &data).unwrap();
        assert_eq!(saved["measurements"][0]["value"], "64.13");
        assert_eq!(saved["notes"], Value::Null);
        assert!(saved.get("date").is_none());
        assert_eq!(
            draft(Edit, &json!({"photoIds":[]})),
            Some(json!({"photos":[]}))
        );
        assert!(draft(Edit, &json!({"photoIds":vec![ID;7]})).is_none());
        let twice = json!({"measurements":[data["measurements"][0],data["measurements"][0]]});
        assert!(draft(Edit, &twice).is_none());
        assert!(draft(Add, &data).is_none());
    }
}
