//! Control the Sync now flow of the website and the app. Credentials and provider I/O stay with
//! the adapters, which still enforce their exclusive account run locks.
use crate::{database::PREPARE, write_auth::VerifiedWrite};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::post,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/integrations/github/sync", post(sync))
        .route("/api/integrations/google-calendar/sync", post(sync))
        .route("/api/integrations/hardcover/sync", post(sync))
        .route("/api/integrations/hevy/sync", post(sync))
        .route("/api/integrations/spotify/sync", post(sync))
        .route("/api/integrations/strava/sync", post(sync))
        .route("/api/integrations/todoist/sync", post(sync))
        .route("/api/integrations/whoop/sync", post(sync))
        .route("/api/v1/books/sync", post(sync))
        .route("/api/v1/music/sync", post(sync))
        .route("/api/v1/fitness/connections/{service}/sync", post(sync))
        .route("/api/v1/connections/{service}/sync", post(sync))
        .layer(DefaultBodyLimit::max(128))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Command {
    phase: Phase,
}
#[derive(Deserialize, Copy, Clone)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Admit,
    Progress,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    started: Option<i64>,
    run: Option<Uuid>,
}

fn response(phase: Phase, state: Run, now: i64) -> Value {
    match phase {
        Phase::Admit => {
            let wait = state
                .started
                .map_or(0, |t| t.saturating_add(60000).saturating_sub(now).max(0));
            json!({"retryAfter":wait.saturating_add(999)/1000})
        }
        Phase::Progress => {
            let id = state
                .run
                .filter(|_| state.started.is_some_and(|start| start > now - 900000));
            json!({"runId":id})
        }
    }
}

// Only the signed path names the service. The app has no Google Calendar, and
// its Fitness address knows only the services that are part of Fitness. Books
// and Music have one service each.
fn provider(path: &str) -> Option<&str> {
    match path {
        "/api/v1/books/sync" => return Some("hardcover"),
        "/api/v1/music/sync" => return Some("spotify"),
        _ => {}
    }
    if let Some(rest) = path.strip_prefix("/api/v1/fitness/connections/") {
        return rest
            .strip_suffix("/sync")
            .filter(|name| matches!(*name, "hevy" | "strava" | "whoop"));
    }
    let Some(rest) = path.strip_prefix("/api/v1/connections/") else {
        return path.split('/').nth(3);
    };
    rest.strip_suffix("/sync").filter(|name| {
        matches!(
            *name,
            "github" | "hardcover" | "hevy" | "spotify" | "strava" | "todoist" | "whoop"
        )
    })
}

async fn sync(
    State(pool): State<PgPool>,
    Extension(v): Extension<VerifiedWrite>,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Ok(Command { phase }) = serde_json::from_slice::<Command>(&body) else {
        return (StatusCode::BAD_REQUEST, Json(json!({"code":"bad_request"}))).into_response();
    };
    let Some(provider) = provider(uri.path()) else {
        return (StatusCode::NOT_FOUND, Json(json!({"code":"not_found"}))).into_response();
    };
    let name = match phase {
        Phase::Admit => "admit",
        Phase::Progress => "progress",
    };
    let now = chrono::Utc::now().timestamp_millis();
    let result = sqlx::query_scalar::<_, sqlx::types::Json<Run>>(
        "SELECT public.kamille_api_manual_sync($1,$2,$3,$4)",
    )
    .bind(v.user_id)
    .bind(v.operation_id)
    .bind(provider)
    .bind(name)
    .persistent(*PREPARE)
    .fetch_one(&pool)
    .await;
    match result {
        Ok(state) => Json(response(phase, state.0, now)).into_response(),
        Err(e) if e.as_database_error().and_then(|e| e.code()).as_deref() == Some("K0001") => {
            (StatusCode::CONFLICT, Json(json!({"code":"replay"}))).into_response()
        }
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"code":"internal_error"})),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_fitness_path_names_only_its_own_services() {
        for (name, known) in [
            ("hevy", true),
            ("strava", true),
            ("whoop", true),
            ("github", false),
            ("HEVY", false),
            ("hevy/x", false),
        ] {
            let path = format!("/api/v1/fitness/connections/{name}/sync");
            assert_eq!(provider(&path), known.then_some(name));
        }
    }
    #[test]
    fn books_and_music_have_one_service_each() {
        assert_eq!(provider("/api/v1/books/sync"), Some("hardcover"));
        assert_eq!(provider("/api/v1/music/sync"), Some("spotify"));
    }
    #[test]
    fn the_path_names_the_service_for_each_client() {
        assert_eq!(
            provider("/api/integrations/google-calendar/sync"),
            Some("google-calendar")
        );
        assert_eq!(
            provider("/api/v1/connections/todoist/sync"),
            Some("todoist")
        );
        for other in ["google-calendar", "Todoist", "apple-health", "%74odoist"] {
            assert_eq!(provider(&format!("/api/v1/connections/{other}/sync")), None);
        }
    }
    #[test]
    fn rounds_up_and_drops_stale_progress() {
        let id = Uuid::nil();
        let state = || Run {
            started: Some(100),
            run: Some(id),
        };
        assert_eq!(
            response(Phase::Admit, state(), 60099),
            json!({"retryAfter":1})
        );
        assert_eq!(
            response(Phase::Admit, state(), 60100),
            json!({"retryAfter":0})
        );
        assert_eq!(
            response(Phase::Progress, state(), 900099),
            json!({"runId":id})
        );
        assert_eq!(
            response(Phase::Progress, state(), 900100),
            json!({"runId":null})
        );
    }
}
