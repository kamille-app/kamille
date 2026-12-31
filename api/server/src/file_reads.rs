//! Website file authorization. Only the storage gateway can read keys and sign URLs.
use crate::{ApiError, User, database::PREPARE};
use axum::{Extension, Json, extract::State};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) async fn picture(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Value>, ApiError> {
    let row = sqlx::query_as::<_, (Uuid, Uuid, bool, bool, bool)>(
        "SELECT p.id,p.file_id,p.is_private,
          EXISTS(SELECT FROM public.storage_file_variants WHERE file_id=p.file_id AND variant='small'),
          EXISTS(SELECT FROM public.storage_file_variants WHERE file_id=p.file_id AND variant='medium')
         FROM public.kamille_api_profile_photos p WHERE user_id=$1"
    )
    .bind(user.id)
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(|err| ApiError::database(err, "Failed to get profile picture"))?;
    let picture = row.map(|(id, file, private, small, medium)| {
        let original = format!("/api/files/{file}/view");
        json!({
            "id":id,"fileId":file,"visibility":if private {"private"}else{"public"},
            "original":original,
            "small":small.then(||format!("{original}?variant=small")),
            "medium":medium.then(||format!("{original}?variant=medium"))
        })
    });
    Ok(Json(json!({"picture":picture})))
}
