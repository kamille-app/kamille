use axum::{
    Extension, Json,
    extract::State,
    response::{IntoResponse, Response},
};
use chrono::{NaiveDateTime, SecondsFormat};
use kamille_platform::{
    connections::{configured, slowed},
    database::PREPARE,
    integration_key::Key,
    reply::ApiError,
};
use kamille_shared::auth::User;
use serde_json::{Map, Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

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

pub(super) async fn accounts(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    let rows=sqlx::query_as::<_,Account>("SELECT id,provider_slug,status,last_synced_at,display_name,category,last_status,send_workouts,continues_at,catching_up,interrupted,needs_bun FROM public.kamille_api_account_directory WHERE user_id=$1 ORDER BY provider_slug")
        .bind(&user.id).persistent(*PREPARE).fetch_all(&pool).await.map_err(|e|ApiError::database(e,"Failed to fetch accounts"))?;
    let mut accounts = Vec::with_capacity(rows.len());
    for r in rows {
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
        if r.needs_bun {
            let hints = sqlx::query_scalar::<_,Value>("SELECT to_jsonb(h)||jsonb_build_object('limited',EXISTS(SELECT FROM public.kamille_api_service_connections c WHERE c.user_id=$1 AND c.provider_slug=$3 AND c.settings_state='rate_limited')) FROM public.kamille_api_account_hints h WHERE user_id=$1 AND id=$2")
                .bind(&user.id).bind(r.id).bind(&r.provider_slug).persistent(*PREPARE).fetch_one(&pool).await.map_err(|e|ApiError::database(e,"Failed to fetch accounts"))?;
            row["externalAccountId"] = hints["calendar_address"].clone();
            let message = json!("The sync failed. Kamille tries again on the next sync.");
            if hints["has_error"] == true {
                row["lastError"] = message.clone();
            }
            if !r.interrupted && hints["sync_error"] == true {
                // Spotify records too many requests as a failure, and the others as a state.
                let limited = hints["limited"] == true && r.last_status.as_deref() == Some("error");
                row["sync"]["lastError"] = if limited {
                    json!(slowed(&r.display_name))
                } else {
                    message
                };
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

async fn directory(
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

/// The services that an account can connect here. Nothing if they cannot be read.
pub async fn available(pool: &PgPool, user: &str) -> Vec<String> {
    if Key::load().is_none() {
        return Vec::new();
    }
    let rows = sqlx::query_scalar::<_, String>(
        "SELECT slug FROM public.integration_providers WHERE enabled AND deleted_at IS NULL
         AND (slug <> 'google-calendar' OR EXISTS (SELECT FROM public.kamille_api_calendar_enabled WHERE user_id=$1))
         ORDER BY slug",
    ).bind(user).persistent(*PREPARE).fetch_all(pool).await;
    match rows {
        Ok(rows) => rows.into_iter().filter(|slug| configured(slug)).collect(),
        Err(_) => {
            tracing::warn!("Failed to load available integrations");
            Vec::new()
        }
    }
}

pub(super) async fn providers(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    directory(pool, user, |slug, enabled| {
        (enabled && configured(slug)).then_some(true)
    })
    .await
}

pub(super) async fn github_available(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Json<Value> {
    let enabled = available(&pool, &user.id)
        .await
        .iter()
        .any(|s| s == "github");
    Json(json!({"available":enabled}))
}
