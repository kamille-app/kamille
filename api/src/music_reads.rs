//! Spotify metadata is encrypted. Answer connection conflicts and provably
//! empty pages here, leaving decryption and play pagination in Bun.
use std::sync::LazyLock;

use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::NaiveDateTime;
use regex::Regex;
use serde_json::json;
use sqlx::PgPool;

use crate::{
    ApiError, User,
    activity_stats::iso,
    database::PREPARE,
    pagination::{invalid, param},
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/music/plays", get(plays))
        .route("/api/v1/music/summary", get(summary))
        .route("/api/v1/music/top", get(top))
}

// parsePlayCursor also accepts the timestamp-only cursor of older clients.
// isoDateTime permits arbitrary fractional precision, but only a UTC Z suffix.
fn valid_cursor(raw: &str) -> bool {
    static CURSOR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-5][0-9](\.[0-9]+)?Z(_[a-zA-Z0-9]+)?$").unwrap()
    });
    CURSOR.is_match(raw) && NaiveDateTime::parse_from_str(&raw[..19], "%Y-%m-%dT%H:%M:%S").is_ok()
}

async fn plays(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let mut issues = Vec::new();
    let raw = param(&params, "limit").unwrap_or("20");
    if raw.len() > 3
        || !raw.bytes().all(|b| b.is_ascii_digit())
        || !matches!(raw.parse::<u8>(), Ok(1..=100))
    {
        issues.push(json!({"path":"limit","message":"limit must be from 1 to 100"}));
    }
    if param(&params, "cursor").is_some_and(|raw| !valid_cursor(raw)) {
        issues
            .push(json!({"path":"cursor","message":"cursor must be a nextCursor from this list"}));
    }
    if !issues.is_empty() {
        return Ok(invalid(issues));
    }
    read(&pool, &user.id, "plays").await
}

async fn top(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let period = param(&params, "period").unwrap_or("four_weeks");
    if !matches!(period, "four_weeks" | "six_months" | "one_year") {
        return Ok(invalid(vec![json!({
            "path":"period","message":"period must be one of four_weeks, six_months, one_year"
        })]));
    }
    read(&pool, &user.id, period).await
}

async fn summary(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    read(&pool, &user.id, "summary").await
}

async fn read(pool: &PgPool, user: &str, page: &str) -> Result<Response, ApiError> {
    let row = sqlx::query_as::<_, (String, Option<NaiveDateTime>, bool)>(
        "SELECT status, last_synced_at,
                CASE $2::text
                  WHEN 'plays' THEN has_plays
                  WHEN 'summary' THEN has_plays OR has_short_term
                  WHEN 'four_weeks' THEN has_short_term
                  WHEN 'six_months' THEN has_medium_term
                  WHEN 'one_year' THEN has_long_term
                  ELSE true
                END
           FROM public.kamille_api_music WHERE user_id = $1",
    )
    .bind(user)
    .bind(page)
    .persistent(*PREPARE)
    .fetch_optional(pool)
    .await
    .map_err(ApiError::mobile)?;

    let Some((status, synced, populated)) = row else {
        return Ok(conflict(
            "spotify_not_connected",
            "Spotify is not connected.",
        ));
    };
    if status == "error" {
        return Ok(conflict(
            "spotify_reconnect",
            "Spotify has to be connected again on the website.",
        ));
    }
    // Even a play with missing details can determine the next cursor.
    if populated {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    Ok(Json(match page {
        "plays" => json!({"items":[], "nextCursor":null}),
        "summary" => json!({
            "lastSyncedAt":synced.map(iso), "recentPlays":[], "topArtists":[], "topTracks":[]
        }),
        period => json!({"period":period, "tracks":[], "artists":[]}),
    })
    .into_response())
}

fn conflict(code: &str, message: &str) -> Response {
    (
        StatusCode::CONFLICT,
        Json(json!({"error":{"code":code,"message":message}})),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::valid_cursor;

    #[test]
    fn play_cursor_accepts_legacy_times_and_alphanumeric_track_ids() {
        assert!(valid_cursor("2024-02-29T00:00:01Z"));
        assert!(valid_cursor("2024-02-29T00:00:01.1234567890Z_aB3"));
        for raw in [
            "2023-02-29T00:00:01Z",
            "2024-02-29T00:00:60Z",
            "2024-02-29T00:00:01+00:00",
            "2024-02-29T00:00:01Z_",
            "2024-02-29T00:00:01Z_a_b",
        ] {
            assert!(!valid_cursor(raw));
        }
    }
}
