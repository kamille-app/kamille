//! Mobile Hardcover status. Bun owns registry seeding, provider configuration
//! and sync error presentation. The reader only sees the owner's summary.
use axum::{
    Extension, Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{NaiveDateTime, SecondsFormat};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};

use crate::{ApiError, User, database::PREPARE, health_reads::app_origin};

pub fn routes() -> Router<PgPool> {
    Router::new().route("/api/v1/books/connection", get(connection))
}

/// Only from the verified assertion on the relevant book GET routes.
#[derive(Clone, Deserialize)]
pub(crate) struct HardcoverContext {
    pub(crate) configured: bool,
    pub(crate) catalog: bool,
}

#[derive(FromRow, Clone)]
struct Connection {
    display_name: String,
    enabled: bool,
    // No view row means there is no linked account.
    needs_reconnect: Option<bool>,
    last_synced_at: Option<NaiveDateTime>,
    is_syncing: bool,
    can_sync_at: Option<NaiveDateTime>,
    needs_bun: bool,
}

fn iso(time: NaiveDateTime) -> String {
    time.and_utc().to_rfc3339_opts(SecondsFormat::Millis, true)
}

impl Connection {
    fn present(&self, context: &HardcoverContext) -> Option<Value> {
        let available = self.enabled && context.configured;
        let linked = available && self.needs_reconnect.is_some();
        let can_sync = available && self.needs_reconnect == Some(false);
        let state = match (available, self.needs_reconnect) {
            (false, _) => "unavailable",
            (_, None) => "not_connected",
            (_, Some(true)) => "needs_reconnect",
            (_, Some(false)) if self.needs_bun => return None,
            (_, Some(false)) => "connected",
        };
        let error = (linked && !can_sync)
            .then(|| format!("{} needs to be reconnected.", self.display_name));
        Some(json!({
            "service": "hardcover",
            "name": self.display_name,
            "state": state,
            "lastSyncedAt": self.last_synced_at.filter(|_| linked).map(iso),
            "error": error,
            "manageUrl": format!("{}/dashboard/integrations#hardcover", app_origin()),
            "isSyncing": linked && self.is_syncing,
            "canSync": can_sync,
            "canSyncAt": self.can_sync_at.filter(|_| can_sync).map(iso),
            "canSearch": can_sync || context.catalog,
        }))
    }
}

async fn connection(
    #[cfg(feature = "native-auth")] direct: Option<Extension<crate::public::Writer>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    context: Option<Extension<HardcoverContext>>,
) -> Result<Response, ApiError> {
    let Some(Extension(context)) = context else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let row = sqlx::query_as::<_, Connection>(
        "SELECT p.display_name, p.enabled, a.needs_reconnect, a.last_synced_at,
                coalesce(a.is_syncing, false) AS is_syncing, a.can_sync_at,
                coalesce(a.needs_bun, false) AS needs_bun
           FROM public.integration_providers p
           LEFT JOIN public.kamille_api_book_connection a ON a.user_id = $1
          WHERE p.slug = 'hardcover' AND p.deleted_at IS NULL",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(ApiError::mobile)?;
    #[cfg(feature = "native-auth")]
    if direct.is_some()
        && crate::public::app_imports::enabled_for(true)
        && let Some(record) = row.as_ref()
        && record.needs_bun
        && record.needs_reconnect == Some(false)
    {
        let mut record = record.clone();
        record.needs_bun = false;
        if let Some(mut body) = record.present(&context) {
            if body["canSync"] == true {
                body["error"] = json!("The sync failed. Kamille tries again on the next sync.");
            }
            return Ok(Json(body).into_response());
        }
        return Ok(StatusCode::SERVICE_UNAVAILABLE.into_response());
    }
    let Some(body) = row.and_then(|row| row.present(&context)) else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    Ok(Json(body).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linked() -> Connection {
        Connection {
            display_name: "Hardcover".into(),
            enabled: true,
            needs_reconnect: Some(false),
            last_synced_at: Some("2026-12-22T18:07:09.123456".parse().unwrap()),
            is_syncing: true,
            can_sync_at: Some("2026-12-22T18:32:04".parse().unwrap()),
            needs_bun: false,
        }
    }

    const CONFIGURED: HardcoverContext = HardcoverContext {
        configured: true,
        catalog: false,
    };

    #[test]
    fn cooldown_does_not_disable_sync_or_search() {
        let body = linked().present(&CONFIGURED).unwrap();
        assert_eq!(body["state"], "connected");
        assert_eq!(body["lastSyncedAt"], "2026-12-22T18:07:09.123Z");
        assert_eq!(body["canSyncAt"], "2026-12-22T18:32:04.000Z");
        assert_eq!(body["isSyncing"], true);
        assert_eq!(body["canSync"], true);
        assert_eq!(body["canSearch"], true);
        assert!(body["error"].is_null());
    }

    #[test]
    fn reconnect_keeps_linked_status_but_cannot_sync() {
        let mut row = linked();
        row.needs_bun = true;
        assert!(row.present(&CONFIGURED).is_none());
        row.needs_reconnect = Some(true);
        let body = row.present(&CONFIGURED).unwrap();
        assert_eq!(body["state"], "needs_reconnect");
        assert_eq!(body["error"], "Hardcover needs to be reconnected.");
        assert_eq!(body["lastSyncedAt"], "2026-12-22T18:07:09.123Z");
        assert_eq!(body["isSyncing"], true);
        assert_eq!(body["canSync"], false);
        assert_eq!(body["canSearch"], false);
        assert!(body["canSyncAt"].is_null());
    }

    #[test]
    fn disabled_or_unlinked_hides_account_and_uses_catalog_only() {
        let catalog = HardcoverContext {
            configured: false,
            catalog: true,
        };
        let mut row = linked();
        row.needs_bun = true;
        let body = row.present(&catalog).unwrap();
        assert_eq!(body["state"], "unavailable");
        assert_eq!(body["canSearch"], true);
        assert_eq!(body["canSync"], false);
        assert_eq!(body["isSyncing"], false);
        for key in ["lastSyncedAt", "error", "canSyncAt"] {
            assert_eq!(body.get(key), Some(&Value::Null));
        }
        row.enabled = false;
        assert_eq!(row.present(&CONFIGURED).unwrap()["state"], "unavailable");
        row.enabled = true;
        row.needs_reconnect = None;
        let body = row.present(&CONFIGURED).unwrap();
        assert_eq!(body["state"], "not_connected");
        assert_eq!(body["canSearch"], false);
    }
}
