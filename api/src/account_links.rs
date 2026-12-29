//! Website sign-in methods and connected apps. Both views omit credentials.
use axum::{
    Extension, Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::NaiveDateTime;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{ApiError, User, about::clean_name, activity_stats::iso, database::PREPARE};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/profile/get-accounts", get(accounts::<false>))
        .route("/api/oauth/grants", get(grants::<false>))
}

#[derive(FromRow)]
struct Account {
    id: String,
    provider_id: String,
    created_at: NaiveDateTime,
}

pub(crate) async fn accounts<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    // Bun has no ORDER BY. Two distinct IDs are enough to make order ambiguous.
    let rows = sqlx::query_as::<_, Account>(
        "SELECT id, provider_id, created_at
           FROM public.kamille_api_profile_accounts
          WHERE user_id = $1 LIMIT CASE WHEN $2 THEN NULL ELSE 2 END",
    )
    .bind(user.id)
    .bind(DIRECT)
    .persistent(*PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to get accounts"))?;
    if !DIRECT && rows.len() > 1 {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let accounts: Vec<_> = rows
        .into_iter()
        .map(|row| {
            json!({
                "id": row.id,
                "providerId": row.provider_id,
                "createdAt": iso(row.created_at),
            })
        })
        .collect();
    Ok(Json(json!({ "accounts": accounts })).into_response())
}

#[derive(FromRow)]
struct Grant {
    id: Uuid,
    client_name: String,
    client_uri: Option<String>,
    scopes: String,
    created_at: NaiveDateTime,
    last_used_at: Option<NaiveDateTime>,
}

fn grant_body(rows: &[Grant]) -> Option<Value> {
    // listOAuthGrants has no secondary sort. The same Bun fallback also
    // applies appName to registrations that may need normalization.
    if rows
        .windows(2)
        .any(|pair| pair[0].created_at == pair[1].created_at)
        || rows.iter().any(|row| !clean_name(&row.client_name))
    {
        return None;
    }
    Some(render_grants(rows, false))
}
fn render_grants(rows: &[Grant], direct: bool) -> Value {
    let grants: Vec<_> = rows
        .iter()
        .map(|row| {
            json!({
                "id": row.id,
                "clientName": if direct {app_name(&row.client_name)} else {row.client_name.clone()},
                "clientUri": row.client_uri,
                "scopes": row.scopes.split(' ').collect::<Vec<_>>(),
                "createdAt": iso(row.created_at),
                "lastUsedAt": row.last_used_at.map(iso),
            })
        })
        .collect();
    json!({ "grants": grants })
}

pub(crate) async fn grants<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    let rows = sqlx::query_as::<_, Grant>(
        "SELECT id, client_name, client_uri, scopes, created_at, last_used_at
           FROM public.kamille_api_oauth_grants
          WHERE user_id = $1
          ORDER BY created_at DESC",
    )
    .bind(user.id)
    .persistent(*PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to list oauth grants"))?;
    if DIRECT {
        return Ok(Json(render_grants(&rows, true)).into_response());
    }
    Ok(match grant_body(&rows) {
        Some(body) => Json(body).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

// Keep the public label safe for use inside a quoted sentence (oauth/app-name.ts).
pub(crate) fn app_name(raw: &str) -> String {
    use regex::Regex;
    use std::sync::LazyLock;
    static FILTERS: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
        vec![
        (Regex::new(r"[\s\u{feff}]+").unwrap()," "),
        (Regex::new(r#"[\p{C}\p{Default_Ignorable_Code_Point}\u2800]"#).unwrap(),""),
        (Regex::new(r#"["\u00ab\u00bb\u02ba\u02dd\u02ee\u02f5\u02f6\u05f4\u201c-\u201f\u2033\u2036\u275d\u275e\u2e42\u300c-\u300f\u3003\u301d-\u301f\uff02\u{1f676}-\u{1f678}]"#).unwrap(),""),
        (Regex::new(r#"['`\u00b4\u02b9-\u02bd\u2018-\u201b\u2032\u2035\uff07]{2,}"#).unwrap(),""),
        (Regex::new(r#"(^| )[\p{Mn}\p{Me}]+"#).unwrap(),"$1"),
        (Regex::new(r#"([\p{Mn}\p{Me}]{2})[\p{Mn}\p{Me}]+"#).unwrap(),"$1"),
        (Regex::new(" {2,}").unwrap()," "),
    ]
    });
    let mut name = raw.to_owned();
    for (pattern, with) in FILTERS.iter() {
        name = pattern.replace_all(&name, *with).into_owned();
    }
    let short: String = name.trim().chars().take(60).collect();
    match short.trim() {
        "" => "MCP client",
        s => s,
    }
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_sanitizes_names() {
        assert_eq!(app_name("  \u{202e}Unseen  “name” "), "Unseen name");
        assert_eq!(app_name("“”"), "MCP client");
        assert_eq!(app_name(&"é".repeat(100)), "é".repeat(60));
    }
    fn grant(name: &str) -> Grant {
        Grant {
            id: Uuid::nil(),
            client_name: name.into(),
            client_uri: None,
            scopes: "read  write\textra ".into(),
            created_at: "2026-12-20T09:15:00.123456".parse().unwrap(),
            last_used_at: None,
        }
    }

    #[test]
    fn web_grant_preserves_nulls_and_splits_only_on_literal_spaces() {
        assert_eq!(
            grant_body(&[grant("Sam's app")]),
            Some(json!({"grants": [{
                "id": Uuid::nil(),
                "clientName": "Sam's app",
                "clientUri": null,
                "scopes": ["read", "", "write\textra", ""],
                "createdAt": "2026-12-20T09:15:00.123Z",
                "lastUsedAt": null,
            }]}))
        );
    }

    #[test]
    fn ambiguous_order_and_legacy_names_defer_to_bun() {
        assert!(grant_body(&[grant("One"), grant("Two")]).is_none());
        assert!(grant_body(&[grant("Old\u{202e} app")]).is_none());
    }
}
