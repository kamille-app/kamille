//! The same exclusions as src/lib/streak/actions.ts. Record only after a
//! successful change, outside the business transaction.
use crate::{ApiError, User, database::PREPARE};
use axum::{Extension, Json, extract::State, http::Method};
use chrono::NaiveDate;
use regex::RegexSet;
use serde_json::Value;
use sqlx::PgPool;
use std::sync::LazyLock;

static EXCLUDED: LazyLock<RegexSet> = LazyLock::new(|| {
    RegexSet::new([
        r"^(account|admin|auth|internal|me|muse|oauth|profile|settings)/",
        r"^me$",
        r"^(ai-apps|connections|connector-tokens|integrations|push)/",
        r"^apple-health$",
        r"^fitness/(connections/.+|preferences)$",
        r"^music/feed-sharing$",
        r"^(recipes|watching)/sharing$",
        r"^tasks/view-options$",
        r"^notifications/",
        r"^(blocked-people/.+|reports|social/(blocks|reports))$",
        r"^(books|music)/sync$",
        r"^fitness/workouts/[^/]+/(hevy|refresh|retry-hevy-export)$",
        r"^(files|uploads)/",
        r"^nutrition/(food-pictures/own-upload|photo-uploads|photos/uploads)$",
        r"^recipes/(import|match|[^/]+/photo-upload)$",
    ])
    .unwrap()
});

pub(super) fn counts(method: &Method, path: &str) -> bool {
    if matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS) {
        return false;
    }
    let Some(path) = path.strip_prefix("/api/") else {
        return false;
    };
    let path = path
        .strip_prefix("v1/")
        .unwrap_or(path)
        .trim_end_matches('/');
    if let Some(("books" | "reading" | "watching", tail)) = path.split_once('/')
        && tail.starts_with("imports")
    {
        return matches!(tail.split('/').collect::<Vec<_>>().as_slice(), ["imports", id, "confirm"] if !id.is_empty());
    }
    !path.is_empty() && !EXCLUDED.is_match(path)
}

pub(crate) async fn account_day(pool: &PgPool, user_id: &str) -> Result<NaiveDate, ApiError> {
    sqlx::query_scalar(
        "SELECT (statement_timestamp() AT TIME ZONE coalesce((
        SELECT z.name FROM public.user_preferences p
        JOIN pg_catalog.pg_timezone_names z ON lower(z.name)=lower(p.preferences->>'timezone')
        WHERE p.user_id=$1 LIMIT 1),'UTC'))::date",
    )
    .bind(user_id)
    .persistent(*PREPARE)
    .fetch_one(pool)
    .await
    .map_err(|e| ApiError::database(e, "Could not determine the account day"))
}

pub(super) async fn read(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Value>, ApiError> {
    let today = super::account_day(&pool, &user.id).await?;
    let days =
        sqlx::query_scalar("SELECT day FROM public.streak_days WHERE user_id=$1 ORDER BY day")
            .bind(&user.id)
            .persistent(*PREPARE)
            .fetch_all(&pool)
            .await
            .map_err(|e| ApiError::database(e, "Failed to load the streak"))?;
    Ok(Json(crate::stored_reads::streak_from(today, &days)))
}

pub(super) async fn remember(pool: &PgPool, user_id: &str) {
    let result = sqlx::query("SELECT public.kamille_api_keep_streak($1,$2)")
        .bind(user_id)
        .bind(uuid::Uuid::new_v4())
        .persistent(*PREPARE)
        .execute(pool)
        .await;
    if result.is_err() {
        tracing::warn!("Could not remember a day of the streak");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn count_committed_actions_only() {
        for p in [
            "tasks",
            "nutrition/day",
            "v1/books/imports/id/confirm/",
            "watching/imports/id/confirm",
        ] {
            let path = format!("/api/{p}");
            assert!(counts(&Method::POST, &path));
            assert!(!counts(&Method::GET, &path));
        }
        for p in [
            "tasks/view-options",
            "v1/fitness/preferences",
            "reading/imports",
            "watching/imports/id",
            "recipes/id/photo-upload",
            "notifications/read",
        ] {
            assert!(!counts(&Method::PATCH, &format!("/api/{p}")));
        }
    }
}
