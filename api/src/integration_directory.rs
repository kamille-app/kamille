use crate::{ApiError, User, database::PREPARE};
use axum::{
    Extension, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{NaiveDateTime, SecondsFormat};
use serde_json::{Map, Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/integrations/accounts", get(accounts::<false>))
        .route("/api/integrations/providers", get(providers))
}
fn iso(time: NaiveDateTime) -> String {
    time.and_utc().to_rfc3339_opts(SecondsFormat::Millis, true)
}

#[derive(FromRow)]
struct Account {
    id: Uuid,
    provider_slug: String,
    status: String,
    last_synced_at: Option<NaiveDateTime>,
    display_name: String,
    category: String,
    last_status: Option<String>,
    send_workouts: Option<bool>,
    continues_at: Option<String>,
    catching_up: bool,
    interrupted: bool,
    needs_bun: bool,
}

pub(crate) async fn accounts<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    let rows=sqlx::query_as::<_,Account>("SELECT id,provider_slug,status,last_synced_at,display_name,category,last_status,send_workouts,continues_at,catching_up,interrupted,needs_bun FROM public.kamille_api_account_directory WHERE user_id=$1 ORDER BY provider_slug")
        .bind(&user.id).persistent(*PREPARE).fetch_all(&pool).await.map_err(|e|ApiError::database(e,"Failed to fetch accounts"))?;
    let mut accounts = Vec::with_capacity(rows.len());
    for r in rows {
        if r.needs_bun && !DIRECT {
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        let settings = match r.send_workouts {
            Some(send) => json!({"sendWorkouts":send}),
            None => json!({}),
        };
        let sync = if r.interrupted {
            json!({"lastStatus":"error","lastError":"The sync was interrupted"})
        } else {
            json!({"lastStatus":r.last_status,"lastError":null})
        };
        let mut row = json!({"id":r.id,"providerSlug":r.provider_slug,"externalAccountId":null,"status":r.status,"settings":settings,
            "lastSyncedAt":r.last_synced_at.map(iso),"lastError":null,
            "provider":{"slug":r.provider_slug,"displayName":r.display_name,"category":r.category},
            "syncContinuesAt":r.continues_at,"sync":sync});
        if DIRECT && r.needs_bun {
            let hints = sqlx::query_scalar::<_,Value>("SELECT to_jsonb(h) FROM public.kamille_api_account_hints h WHERE user_id=$1 AND id=$2")
                .bind(&user.id).bind(r.id).persistent(*PREPARE).fetch_one(&pool).await.map_err(|e|ApiError::database(e,"Failed to fetch accounts"))?;
            row["externalAccountId"] = hints["calendar_address"].clone();
            let message = json!("The sync failed. Kamille tries again on the next sync.");
            if hints["has_error"] == true {
                row["lastError"] = message.clone();
            }
            if !r.interrupted && hints["sync_error"] == true {
                row["sync"]["lastError"] = message;
            }
            if let (Some(what), Some(at)) = (
                hints["waiting"].as_str(),
                hints["retry_at"]
                    .as_str()
                    .and_then(|v| v.parse().ok())
                    .and_then(chrono::DateTime::from_timestamp_millis),
            ) {
                let mut chars = what.chars();
                let what = chars
                    .next()
                    .map(|c| format!("{}{}", c.to_uppercase(), chars.as_str()))
                    .unwrap_or_default();
                row["sync"]["waiting"] = json!({"what":what,"at":iso(at.naive_utc())});
            }
        }
        if r.catching_up {
            row["syncIsCatchingUp"] = Value::Bool(true);
        }
        accounts.push(row);
    }
    Ok(axum::Json(json!({"accounts":accounts})).into_response())
}

#[derive(FromRow)]
struct Provider {
    id: Uuid,
    slug: String,
    display_name: String,
    category: String,
    auth_type: String,
    capabilities: Value,
    oauth_scopes: Option<Vec<String>>,
    website_url: Option<String>,
    docs_url: Option<String>,
    enabled: bool,
    created_at: NaiveDateTime,
    updated_at: NaiveDateTime,
}

pub(crate) async fn providers(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    // Runtime configuration comes from the web service. Eligibility is always
    // checked separately against the signed user, never a client header.
    let Some(bits) = headers
        .get("x-kamille-providers")
        .map(|h| h.as_bytes())
        .filter(|s| s.len() == 3 && s.iter().all(|&b| matches!(b, b'0' | b'1')))
    else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    directory(pool, user, |slug, enabled| match slug {
        "github" if bits[0] == b'0' => None,
        "hardcover" => Some(enabled && bits[1] == b'1'),
        "google-calendar" => Some(enabled && bits[2] == b'1'),
        _ => Some(enabled),
    })
    .await
}

pub(crate) async fn directory(
    pool: PgPool,
    user: User,
    availability: impl Fn(&str, bool) -> Option<bool>,
) -> Result<Response, ApiError> {
    let rows=sqlx::query_as::<_,Provider>("SELECT id,slug,display_name,category,auth_type,capabilities,oauth_scopes,website_url,docs_url,enabled,created_at,updated_at
      FROM public.integration_providers WHERE deleted_at IS NULL AND (slug<>'google-calendar' OR EXISTS (SELECT FROM public.kamille_api_calendar_enabled WHERE user_id=$1))")
        .bind(&user.id).persistent(*PREPARE).fetch_all(&pool).await.map_err(|e|ApiError::database(e,"Failed to fetch providers"))?;
    let mut grouped = Map::new();
    for p in rows {
        let Some(enabled) = availability(&p.slug, p.enabled) else {
            continue;
        };
        let items = grouped
            .entry(p.category.clone())
            .or_insert_with(|| json!([]));
        if let Value::Array(items) = items {
            items.push(json!({"id":p.id,"slug":p.slug,"displayName":p.display_name,"category":p.category,"authType":p.auth_type,
            "capabilities":p.capabilities,"oauthScopes":p.oauth_scopes,"websiteUrl":p.website_url,"docsUrl":p.docs_url,
            "enabled":enabled,"deletedAt":null,"createdAt":iso(p.created_at),"updatedAt":iso(p.updated_at)}));
        }
    }
    Ok(axum::Json(Value::Object(grouped)).into_response())
}
