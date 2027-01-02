//! Diary images are references to the authenticated file endpoint. No S3
//! keys, original supplier image URLs or private upload tickets leave here.
use super::*;
use crate::{database::PREPARE, nutrition_day::web_day};
use axum::extract::Query;
use chrono::NaiveDate;

pub(super) fn routes() -> Router<PgPool> {
    Router::new().route("/api/nutrition/day", get(read).patch(update))
}

async fn read(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Json<Value>, ApiError> {
    let date = crate::calendar_date(&params).ok_or(ApiError::Web(
        StatusCode::BAD_REQUEST,
        "date must be YYYY-MM-DD",
    ))?;
    let mut body = web_day(&pool, &user.id, date).await?;
    let entries = body["entries"].as_array().ok_or(ApiError::Web(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Failed to load diary",
    ))?;
    let (photos, pictures) = tokio::try_join!(
        photos(&pool, &user.id, date),
        food_pictures::pictures(&pool, &user.id, entries)
    )
    .map_err(|e| ApiError::database(e, "Failed to load diary pictures"))?;
    body["photos"] = json!(photos);
    body["foodPictures"] = json!(pictures);
    Ok(Json(body))
}

async fn update(
    State(reader): State<PgPool>,
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
    Input { fields, .. }: Input<false>,
) -> Web {
    let date = fields
        .get("localDate")
        .and_then(Value::as_str)
        .and_then(crate::nutri_mutations::day)
        .ok_or_else(bad)?;
    let notes = optional_text(&fields, "notes", 2000).ok_or_else(bad)?;
    let data = json!({"date":date,"status":fields.get("status"),"notes":(!notes.is_empty()).then_some(notes)});
    let _ = crate::day_mutations::write(writer(pool)?, operation(&user), uri, command(data))
        .await
        .map_err(|e| error(e, "Day not found"))?;
    let body = web_day(&reader, &user.id, date).await.map_err(safe)?;
    Ok(Json(body).into_response())
}

pub(in crate::public) async fn photos(
    pool: &PgPool,
    user: &str,
    date: NaiveDate,
) -> Result<Vec<Value>, sqlx::Error> {
    sqlx::query_scalar::<_, Value>(
        r#"
    SELECT jsonb_build_object('id',p.id,'width',p.width,'height',p.height,
        'createdAt',to_char(p.created_at,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
        'entryIds',jsonb_agg(e.id ORDER BY e.id),
        'url','/api/files/'||p.file_id||'/view',
        'thumbUrl','/api/files/'||p.file_id||'/view?variant=medium')
    FROM nutrition_meal_photos p
    JOIN nutrition_meal_photo_entries m ON m.photo_id=p.id
    JOIN nutrition_log_entries e ON e.id=m.entry_id AND e.user_id=p.user_id
    WHERE p.user_id=$1 AND e.local_date=$2 AND e.deleted_at IS NULL
    GROUP BY p.id,p.width,p.height,p.created_at,p.file_id
    ORDER BY p.created_at,min(e.id::text)
    "#,
    )
    .bind(user)
    .bind(date)
    .persistent(*PREPARE)
    .fetch_all(pool)
    .await
}
