//! The favourite films and shows of an account, in the app. Nothing here asks TMDB. What is old is
//! left for the worker.
use axum::{
    Extension, Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::Utc;
use serde_json::json;
use sqlx::PgPool;

use crate::{
    ApiError, User,
    database::PREPARE,
    refreshes::Direct,
    screen_titles::{self, FIELDS, JOINS, Title, View},
};

pub(crate) async fn picks(
    direct: Option<Extension<Direct>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    // The shelf join scopes the entry and its children to this user. Slots
    // are unique per kind and independent of the entry's liked flag.
    let rows = sqlx::query_as::<_, Title>(&format!(
        "{FIELDS} AS fields, ARRAY[]::text[] AS keys {JOINS}
         WHERE e.favourite_position IS NOT NULL ORDER BY e.favourite_position"
    ))
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(ApiError::mobile)?;
    if rows.is_empty() {
        return Ok(Json(json!({"movie": [], "tv": []})).into_response());
    }
    let images = screen_titles::Images::load(&pool).await?;
    let mut renew = Vec::new();
    let ids: Vec<_> = rows
        .iter()
        .filter(|row| row.kind == "tv")
        .map(|row| row.id)
        .collect();
    let mut grouped = screen_titles::seasons(&pool, &user.id, &ids).await?;
    let now = Utc::now().naive_utc();
    let mut movie = Vec::new();
    let mut tv = Vec::new();
    for row in rows {
        let seasons = grouped.remove(&row.id).unwrap_or_default();
        if row.needs_refresh(&seasons, View::List, now) {
            renew.push(row.id);
        }
        let group = if row.kind == "tv" {
            &mut tv
        } else {
            &mut movie
        };
        group.push(row.present(&images, seasons, View::List, now.date()));
    }
    if !screen_titles::schedule(direct, &user.id, !images.fresh, renew).await? {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    Ok(Json(json!({ "movie": movie, "tv": tv })).into_response())
}
