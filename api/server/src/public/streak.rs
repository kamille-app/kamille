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
        r"^(recipes|travel|watching)/sharing$",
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

    /// One pattern for each alternative that is written out in a group.
    fn alternatives(pattern: &str) -> Vec<String> {
        let Some(open) = pattern.find('(') else {
            return vec![pattern.into()];
        };
        let (mut depth, mut from, mut parts) = (0, open + 1, vec![]);
        for (at, c) in pattern.char_indices().skip(open) {
            depth += i32::from(c == '(') - i32::from(c == ')');
            if depth == 0 || depth == 1 && c == '|' {
                parts.push(&pattern[from..at]);
                from = at + 1;
            }
            if depth == 0 {
                break;
            }
        }
        parts
            .iter()
            .flat_map(|part| {
                alternatives(&format!("{}{part}{}", &pattern[..open], &pattern[from..]))
            })
            .collect()
    }

    #[tokio::test]
    async fn exclusions_and_imports_are_mounted_routes() {
        use crate::public::inventory::{mounted, offline};
        let changes: Vec<_> = mounted(&offline().await)
            .into_iter()
            .filter_map(|route| {
                let (method, path) = route.split_once(' ')?;
                (!matches!(method, "GET" | "OPTIONS" | "ANY"))
                    .then(|| (method.parse::<Method>().unwrap(), path.to_owned()))
            })
            .collect();
        let short = |path: &str| {
            let path = path.strip_prefix("/api/")?;
            Some(path.strip_prefix("v1/").unwrap_or(path).to_owned())
        };
        let unused: Vec<_> = EXCLUDED
            .patterns()
            .iter()
            .flat_map(|p| alternatives(p))
            .filter(|p| {
                let rule = regex::Regex::new(p).unwrap();
                !changes
                    .iter()
                    .any(|(_, path)| short(path).is_some_and(|p| rule.is_match(&p)))
            })
            .collect();
        // This server has no operator routes. The browser app has the same list.
        assert_eq!(unused, ["^admin/"], "No route has these paths");

        let imports: Vec<_> = changes
            .iter()
            .filter(|(method, path)| path.contains("/imports/{id}/") && counts(method, path))
            .map(|(_, path)| path.as_str())
            .collect();
        // Known difference: the app finishes an import with
        // `/api/v1/{books,watching}/imports/{id}/start`, which does not count.
        assert_eq!(
            imports,
            [
                "/api/reading/imports/{id}/confirm",
                "/api/watching/imports/{id}/confirm"
            ]
        );
        for area in ["books", "watching"] {
            let start = (Method::POST, format!("/api/v1/{area}/imports/{{id}}/start"));
            assert!(changes.contains(&start));
            assert!(!counts(&start.0, &start.1));
        }
    }
}
