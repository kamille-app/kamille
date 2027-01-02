//! Photos of meals, and a person's own or chosen picture of a food.
use super::{change::*, *};
use crate::public::nutrition_routes::photos;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/nutrition/entries/{id}/picture-uploads",
            post(write::<true, true>),
        )
        .route(
            "/api/v1/nutrition/entries/{id}/picture",
            put(write::<true, true>).delete(write::<true, false>),
        )
        .route(
            "/api/v1/nutrition/photo-uploads",
            get(read).post(write::<true, true>),
        )
        .route(
            "/api/v1/nutrition/photo-uploads/{id}",
            delete(write::<true, false>),
        )
        .route(
            "/api/v1/nutrition/photo-uploads/{id}/attach",
            post(write::<true, false>),
        )
        .route(
            "/api/v1/nutrition/photos/{id}",
            delete(write::<true, false>),
        )
}

async fn read(
    State(reader): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    _: AppInput<false, false>,
) -> Response {
    photos::open(&reader, &writer, &user.id)
        .await
        .unwrap_or_else(|r| r)
}

fn action(path: &str, method: &Method) -> Option<&'static str> {
    Some(match (path.strip_prefix("/api/v1/nutrition/")?, method) {
        ("entries/{id}/picture-uploads", &Method::POST) => "nutrition.postFoodPictureUpload",
        ("entries/{id}/picture", &Method::PUT) => "nutrition.putFoodPicture",
        ("entries/{id}/picture", &Method::DELETE) => "nutrition.deleteFoodPicture",
        ("photo-uploads", &Method::POST) => "nutrition.postPhotoUpload",
        ("photo-uploads/{id}", &Method::DELETE) => "nutrition.removePhotoUpload",
        ("photo-uploads/{id}/attach", &Method::POST) => "nutrition.attachPhotoUpload",
        ("photos/{id}", &Method::DELETE) => "nutrition.removePhoto",
        _ => return None,
    })
}

async fn write<const KEY: bool, const BODY: bool>(change: Change<KEY, BODY>) -> Response {
    answer(save(change).await)
}

async fn save<const KEY: bool, const BODY: bool>(change: Change<KEY, BODY>) -> Reply {
    let pool = change.pool()?;
    let action = action(change.path.as_str(), &change.input.method).ok_or_else(failed)?;
    if matches!(
        action,
        "nutrition.attachPhotoUpload" | "nutrition.putFoodPicture" | "nutrition.deleteFoodPicture"
    ) {
        let id = change.params.get("id").ok_or_else(failed)?;
        return photos::app::apply(
            change.reader,
            change.writer,
            change.user,
            action,
            id,
            change.input,
        )
        .await;
    }
    let kind = match action {
        "nutrition.postPhotoUpload" => "meal",
        _ => "food",
    };
    if change.id().is_some_and(|v| parse_uuid(v).is_none()) {
        return Err(crate::not_found("Photo not found."));
    }
    let (key, hash) = change.input.receipt.as_ref().ok_or_else(failed)?;
    let data = match action {
        "nutrition.removePhotoUpload" => json!({}),
        "nutrition.removePhoto" => {
            let entry = url::form_urlencoded::parse(change.input.query.as_bytes())
                .find(|(k, _)| k == "entryId")
                .map(|(_, v)| {
                    parse_uuid(&v).ok_or_else(|| {
                        invalid(true, "entryId", "entryId must be the id of an entry")
                    })
                })
                .transpose()?;
            json!({"now":chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true),"entryId":entry})
        }
        _ => photos::app_reservation(&change.user.id, &change.input.fields, kind)?,
    };
    let envelope = json!({"data":data,"key":key,"hash":hash});
    let body = change.body(Some(envelope), refused)?;
    let reply = crate::mobile_nutrition_writes::write(
        State(pool.clone()),
        change.verified(),
        change.input.method.clone(),
        change.uri.clone(),
        body,
    )
    .await;
    if unexecuted(&reply) {
        let fields = &change.input.fields;
        return Err(photos::app::declined(&change.reader, &change.user.id, fields, action).await);
    }
    let saved = saved(reply, || crate::not_found(ENTRY)).await?;
    if let Some(done) = saved.empty() {
        return Ok(done);
    }
    if !matches!(
        action,
        "nutrition.postPhotoUpload" | "nutrition.postFoodPictureUpload"
    ) {
        return Err(failed());
    }
    let ticket = photos::app_ticket(&change.reader, &pool, &change.user.id, saved.id()?, kind);
    Ok(saved.show(ticket.await?))
}
