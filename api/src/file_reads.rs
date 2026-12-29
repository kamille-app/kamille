//! Website file authorization. Only the storage gateway can read keys and sign URLs.
use crate::{ApiError, User, database::PREPARE};
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    routing::get,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/files/{fileId}/view", get(view))
        .route("/api/profile/get-picture", get(picture))
}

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

fn variant(query: &[(String, String)]) -> Option<&str> {
    query
        .iter()
        .find(|(name, _)| name == "variant")
        .map(|(_, value)| value.as_str())
        .filter(|name| matches!(*name, "small" | "medium"))
}

async fn view(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
    Query(query): Query<Vec<(String, String)>>,
) -> Result<Json<Value>, ApiError> {
    let missing = || ApiError::not_found("File not found");
    let id = Uuid::parse_str(&raw)
        .ok()
        .filter(|id| raw.eq_ignore_ascii_case(&id.to_string()))
        .ok_or_else(missing)?;
    let (public, owner, selected) = sqlx::query_as::<_, (bool, bool, Option<String>)>(
        "SELECT f.is_public,coalesce(f.user_id=$2,false),v.variant
         FROM public.storage_files f
         LEFT JOIN public.storage_file_variants v ON v.file_id=f.id AND v.variant=$3
         WHERE f.id=$1 AND f.deleted_at IS NULL AND f.status NOT IN ('pending','failed')
           AND (f.is_public OR f.user_id=$2)",
    )
    .bind(id)
    .bind(user.id)
    .bind(variant(&query))
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(|err| ApiError::database(err, "Could not read file"))?
    .ok_or_else(missing)?;
    Ok(Json(
        json!({"id":id,"isPublic":public,"owner":owner,"variant":selected}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_first_browser_variant_applies() {
        let arg = |value: &str| ("variant".to_owned(), value.to_owned());
        assert_eq!(variant(&[arg("next"), arg("small")]), None);
        assert_eq!(variant(&[arg("medium"), arg("small")]), Some("medium"));
        assert_eq!(variant(&[arg("original")]), None);
    }
}
