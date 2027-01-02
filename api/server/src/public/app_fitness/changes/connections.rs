//! Connecting and disconnecting the services of fitness in the app, and a sync by hand. This
//! goes to the connections when they move.
use super::*;
use crate::{
    not_found,
    public::{app_connections::sync, features::CONNECTIONS},
};
use kamille_platform::connections::{self, ConnectedService};

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/fitness/connections/{service}",
            put(|asked: Asked<false, true>| change(asked, true)),
        )
        .route(
            "/api/v1/fitness/connections/{service}",
            delete(|asked: Asked<false, false>| change(asked, false)),
        )
        .route("/api/v1/fitness/connections/{service}/sync", post(sync_now))
}

/// A repeat would ask for another sync, so this says itself when that is safe.
async fn sync_now(asked: Asked<false, false>) -> Response {
    let (reader, writer) = (asked.reader.clone(), asked.writer.clone());
    let surface = sync::Surface::Fitness;
    sync::run(reader, writer, asked.user.clone(), slug(&asked), surface).await
}

fn slug<const BODY: bool>(asked: &Asked<false, BODY>) -> &str {
    asked
        .params
        .get("service")
        .map(String::as_str)
        .unwrap_or_default()
}

async fn change<const BODY: bool>(asked: Asked<false, BODY>, connect: bool) -> Response {
    again(run(&asked, connect).await)
}

async fn run<const BODY: bool>(asked: &Asked<false, BODY>, connect: bool) -> Response {
    let (writer, user) = (&asked.writer, &asked.user.id);
    let slug = slug(asked);
    let service = match slug {
        "hevy" => ConnectedService::Hevy,
        "strava" => ConnectedService::Strava,
        "whoop" => ConnectedService::Whoop,
        _ => return not_found("There is no such connection."),
    };
    if !connect {
        // Mobile DELETE is idempotent, including when the connection was already removed.
        let done = if slug == "hevy" {
            connections::disconnect(writer, user, service).await.is_ok()
        } else {
            connections::job(writer, user, service, "unlink", None)
                .await
                .map_err(crate::ApiError::from)
                .is_ok_and(|v| matches!(v["result"].as_str(), Some("ok" | "missing")))
        };
        return if done {
            StatusCode::NO_CONTENT.into_response()
        } else {
            unavailable()
        };
    }
    let Some(key) = asked
        .input
        .fields
        .get("apiKey")
        .and_then(Value::as_str)
        .map(js_trim)
        .filter(|s| !s.is_empty() && s.encode_utf16().count() <= 200)
    else {
        return invalid(
            true,
            "apiKey",
            "Enter an API key of at most 200 characters.",
        );
    };
    if slug != "hevy" {
        return problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "This service is connected on the website.",
        );
    }
    let result = connections::job(writer, user, service, "link", Some(json!({"code":key})))
        .await
        .map_err(crate::ApiError::from);
    match result.as_ref().ok().and_then(|v| v["result"].as_str()) {
        Some("invalid") => invalid(
            true,
            "apiKey",
            "Hevy didn't accept that API key. Check it and try again.",
        ),
        Some("ok") => {
            let reader = &asked.reader;
            let now =
                kamille_connections::connections(reader, writer, user, &[slug], &CONNECTIONS).await;
            match now {
                Ok(mut rows) if rows.len() == 1 => Json(rows.remove(0)).into_response(),
                _ => unavailable(),
            }
        }
        _ => problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "Couldn't reach Hevy to check the key. Try again shortly.",
        ),
    }
}
