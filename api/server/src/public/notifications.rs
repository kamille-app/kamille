use super::{Repeat, Writer, input::Input};
use crate::{ApiError, User, database::PREPARE, parse_uuid};
use axum::{Extension, Json, http::StatusCode};
use kamille_platform::files;
use serde_json::{Value, json};
use uuid::Uuid;
fn invalid() -> ApiError {
    ApiError::Web(StatusCode::BAD_REQUEST, "Invalid request data")
}
pub(super) async fn read(
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    input: Input<false>,
) -> Result<Json<Value>, ApiError> {
    let all = match input.fields.get("all") {
        None => false,
        Some(v) => v.as_bool().ok_or_else(invalid)?,
    };
    let mut ids = Vec::new();
    if let Some(data) = input.fields.get("ids") {
        let list = data
            .as_array()
            .filter(|v| v.len() <= 100)
            .ok_or_else(invalid)?;
        for entry in list {
            ids.push(entry.as_str().and_then(parse_uuid).ok_or_else(invalid)?);
        }
    }
    if all {
        ids.clear()
    } else if ids.is_empty() {
        return Err(invalid());
    }
    Ok(Json(
        json!({"unreadCount":mark(&writer,&user,false,all,ids).await?}),
    ))
}

pub(crate) async fn mark(
    writer: &Writer,
    user: &User,
    mobile: bool,
    all: bool,
    ids: Vec<Uuid>,
) -> Result<i32, ApiError> {
    let pool = writer.0.as_ref().ok_or(ApiError::Web(
        StatusCode::SERVICE_UNAVAILABLE,
        "Notifications unavailable",
    ))?;
    // One transaction, and marking them again does nothing more.
    let failed = |e| {
        let failed = if mobile {
            ApiError::mobile(e)
        } else {
            ApiError::database(e, "Failed to mark notifications read")
        };
        failed.repeat(Repeat::Safe)
    };
    let mut tx = pool.begin().await.map_err(failed)?;
    let count = sqlx::query_scalar::<_, i32>(
        "SELECT public.kamille_api_mark_notifications_read($1,$2,$3,$4,$5)",
    )
    .bind(&user.id)
    .bind(Uuid::new_v4())
    .bind(mobile)
    .bind(all)
    .bind(ids)
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await
    .map_err(failed)?;
    sqlx::query("SELECT public.kamille_api_enqueue($1,$2,'badge')")
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .persistent(*PREPARE)
        .execute(&mut *tx)
        .await
        .map_err(failed)?;
    tx.commit().await.map_err(failed)?;
    Ok(count)
}

pub(crate) async fn avatars(
    writer: &Writer,
    viewer: &str,
    ids: &[String],
    mobile: bool,
) -> Result<std::collections::HashMap<String, String>, ApiError> {
    let pool = writer.0.as_ref().ok_or(ApiError::Web(
        StatusCode::SERVICE_UNAVAILABLE,
        "Picture lookup unavailable",
    ))?;
    let mut map = super::social::avatars(pool, viewer, ids, !mobile).await?;
    if mobile {
        for url in map.values_mut() {
            *url = files::avatar(writer.0.as_ref(), viewer, url)
                .await
                .unwrap_or_default();
        }
        map.retain(|_, url| !url.is_empty());
    }
    Ok(map)
}
