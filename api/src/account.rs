use axum::{Extension, Json, Router, extract::State, routing::get};
use serde::Serialize;
use sqlx::{FromRow, PgPool};

use crate::{ApiError, User};

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/account/storage", get(storage))
}

// Match UPLOAD_LIMITS.storedBytes and STORAGE_GROUPS in the web app.
const LIMIT_BYTES: i64 = 5 * 1024 * 1024 * 1024;
const GROUPS: [&str; 8] = [
    "meal", "recipe", "food", "progress", "profile", "other", "copied", "variants",
];

#[derive(Serialize)]
struct StorageResponse {
    storage: AccountStorage,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AccountStorage {
    pub(crate) groups: Vec<StorageGroup>,
    pub(crate) used_bytes: i64,
    pub(crate) limit_bytes: i64,
    total_bytes: i64,
    total_files: i64,
}

#[derive(FromRow, Serialize)]
pub(crate) struct StorageGroup {
    pub(crate) key: String,
    pub(crate) files: i64,
    pub(crate) bytes: i64,
}

impl AccountStorage {
    fn from_groups(mut groups: Vec<StorageGroup>) -> Self {
        groups.sort_by_key(|group| GROUPS.iter().position(|key| *key == group.key));
        let mut used_bytes = 0;
        let mut total_bytes = 0;
        let mut total_files = 0;
        for group in &groups {
            total_files += group.files;
            total_bytes += group.bytes;
            if !matches!(group.key.as_str(), "copied" | "variants") {
                used_bytes += group.bytes;
            }
        }
        Self {
            groups,
            used_bytes,
            limit_bytes: LIMIT_BYTES,
            total_bytes,
            total_files,
        }
    }
}

async fn storage(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<StorageResponse>, ApiError> {
    let storage = storage_of(&pool, &user.id)
        .await
        .map_err(|e| ApiError::database(e, "Could not read storage right now."))?;
    Ok(Json(StorageResponse { storage }))
}

pub(crate) async fn storage_of(pool: &PgPool, user: &str) -> Result<AccountStorage, sqlx::Error> {
    // Mirror readAccountStorage. Filter parents before either sum so that
    // deleted files and originals being replaced also lose their variants.
    let groups = sqlx::query_as::<_, StorageGroup>(
        "WITH stored AS (
             SELECT id, size_bytes, source, split_part(folder, '/', 3) AS category
             FROM storage_files
             WHERE user_id = $1 AND deleted_at IS NULL
               AND NOT (source = 'user_upload' AND status = 'uploaded'
                        AND split_part(folder, '/', 3) IN ('meal', 'recipe-upload', 'food-upload'))
         )
         SELECT CASE
                  WHEN source <> 'user_upload' THEN 'copied'
                  WHEN category IN ('meal', 'progress', 'profile') THEN category
                  WHEN category IN ('recipe', 'recipe-upload') THEN 'recipe'
                  WHEN category IN ('food', 'food-upload') THEN 'food'
                  ELSE 'other'
                END AS key,
                count(*) AS files, greatest(sum(size_bytes), 0)::bigint AS bytes
         FROM stored
         GROUP BY 1
         UNION ALL
         SELECT 'variants', count(*), greatest(sum(v.size_bytes), 0)::bigint
         FROM stored s JOIN storage_file_variants v ON v.file_id = s.id
         HAVING count(*) > 0",
    )
    .bind(user)
    .persistent(*crate::database::PREPARE)
    .fetch_all(pool)
    .await?;
    Ok(AccountStorage::from_groups(groups))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn copies_and_variants_are_displayed_but_only_uploads_count_toward_the_limit() {
        let group = |key: &str, files, bytes| StorageGroup {
            key: key.into(),
            files,
            bytes,
        };
        let storage = AccountStorage::from_groups(vec![
            group("variants", 2, 12),
            group("profile", 1, 5),
            group("copied", 1, 90),
            group("meal", 3, 15),
        ]);
        assert_eq!(
            json!(storage),
            json!({
                "groups": [
                    {"key": "meal", "files": 3, "bytes": 15},
                    {"key": "profile", "files": 1, "bytes": 5},
                    {"key": "copied", "files": 1, "bytes": 90},
                    {"key": "variants", "files": 2, "bytes": 12},
                ],
                "usedBytes": 20, "limitBytes": 5_368_709_120_i64,
                "totalBytes": 122, "totalFiles": 7
            })
        );
    }
}
