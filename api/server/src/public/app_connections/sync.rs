use super::*;
use crate::database;
use axum::{Json, http::header};
use chrono::{DateTime, Utc};
use tokio::time::{Duration, Instant, sleep};

#[derive(Clone, Copy, PartialEq)]
pub(in crate::public) enum Surface {
    General,
    Fitness,
    Books,
    Music,
}

fn refusal(surface: Surface, slug: &str, status: &str, delay: Option<u64>) -> Response {
    let Some(name) = sync_history::name(slug) else {
        return not_found("There is no such connection.");
    };
    let music = surface == Surface::Music;
    let (code,message)=match status{
  "missing" if music=>("spotify_not_connected","Spotify is not connected.".to_string()),
  "reconnect" if music=>("spotify_reconnect","Spotify has to be connected again on the website.".to_string()),
  "missing"=>("not_connected",format!("{name} is not connected.")),
  "reconnect"=>("needs_reconnect",format!("{name} needs to be reconnected.")),
  "running"=>("sync_in_progress",format!("Kamille is reading {name} already.")),
  "cooldown"=>return (StatusCode::TOO_MANY_REQUESTS,[(header::RETRY_AFTER,delay.unwrap_or(60).clamp(1,60).to_string())],
   Json(json!({"error":{"code":"rate_limited","message":"Synced moments ago. Try again soon."}}))).into_response(),
  _=>return unavailable()
 };
    let mut err = json!({"code":code,"message":message});
    if !music {
        err["service"] = json!(slug);
    }
    (StatusCode::CONFLICT, Json(json!({"error":err}))).into_response()
}

async fn ticket(
    writer: &PgPool,
    user: &str,
    op: Uuid,
    slug: &str,
    since: Option<DateTime<Utc>>,
) -> Result<Value, Missed> {
    let request = async move |db: &PgPool, user: &str, slug: &str| {
        sqlx::query_scalar("SELECT public.kamille_api_mobile_sync($1,$2,$3,$4)")
            .bind(user)
            .bind(op)
            .bind(slug)
            .bind(since)
            .persistent(*PREPARE)
            .fetch_one(db)
            .await
    };
    // Task changes keep hold of the connection to Todoist, so this waits for
    // them with the others.
    let result = if slug == "todoist" {
        let (db, owner) = (writer.clone(), user.to_owned());
        lane::run(user, async move { request(&db, &owner, "todoist").await }).await?
    } else {
        request(writer, user, slug).await
    };
    result.map_err(Missed::from)
}

/// The sync is asked for, and only how the connection is now cannot be read. A
/// repeat would ask for another sync.
fn unseen(error: database::Error) -> ApiError {
    ApiError::mobile(error).repeat(Repeat::CheckFirst)
}

async fn request(
    reader: PgPool,
    writer: PgPool,
    user: User,
    slug: &str,
    surface: Surface,
) -> Result<Response, ApiError> {
    if surface == Surface::Fitness && !matches!(slug, "hevy" | "whoop" | "strava") {
        return Ok(not_found("There is no such connection."));
    }
    if provider_action(slug, true).is_err() {
        return Ok(not_found("There is no such connection."));
    }
    if !integrations::configured(slug) {
        return Ok(refusal(surface, slug, "missing", None));
    }
    let op = Uuid::new_v4();
    let result = match ticket(&writer, &user.id, op, slug, None).await {
        Ok(result) => result,
        Err(why) => return Ok(why.app()),
    };
    if result["status"] != "queued" {
        return Ok(refusal(
            surface,
            slug,
            result["status"].as_str().unwrap_or_default(),
            result["delay"].as_u64(),
        ));
    }
    let since = serde_json::from_value::<DateTime<Utc>>(result["since"].clone())
        .map_err(|_| ApiError::Mobile)?;
    let deadline = Instant::now() + Duration::from_secs(7);
    let mut pause = Duration::from_millis(100);
    // Re-read a single accepted request. Never resubmit or cancel on timeout.
    let finished = loop {
        sleep(pause).await;
        // The request is accepted, so a look that fails ends nothing. A client
        // that asked again would ask for another sync.
        let result = ticket(&writer, &user.id, op, slug, Some(since))
            .await
            .unwrap_or_else(|_| json!({"status":"running"}));
        match result["status"].as_str() {
            Some("done") => break result,
            Some("running" | "waiting") if Instant::now() >= deadline => break Value::Null,
            Some("running" | "waiting") => pause = (pause * 2).min(Duration::from_millis(500)),
            other => return Ok(refusal(surface, slug, other.unwrap_or_default(), None)),
        }
    };
    if surface == Surface::Music {
        let status = kamille_music::music_status(&writer, &user.id).await;
        return Ok(Json(status.map_err(unseen)?).into_response());
    }
    let Some(mut connection) = mobile_settings::direct_connections(
        &reader,
        &user.id,
        provider_headers(),
        Some(&writer),
        &[slug],
    )
    .await
    // The sync goes on, and a repeat would ask for another one.
    .map_err(|e| e.repeat(Repeat::CheckFirst))?
    .into_iter()
    .find(|v| v["service"] == slug) else {
        return Ok(refusal(surface, slug, "missing", None));
    };
    if !connection["canSync"].as_bool().unwrap_or(false) {
        let state = if connection["state"] == "needs_reconnect" {
            "reconnect"
        } else {
            "missing"
        };
        return Ok(refusal(surface, slug, state, None));
    }
    if finished.is_null() {
        connection["isSyncing"] = json!(true)
    }
    if surface == Surface::Books {
        connection
            .as_object_mut()
            .unwrap()
            .remove("erasedOnDisconnect");
    }
    let problems = sync_history::describe(
        &finished["summary"],
        sync_history::name(slug).unwrap_or_default(),
    )
    .and_then(|(_, problem)| problem);
    Ok(
        Json(json!({"connection":connection,"changes":finished["changes"],"problems":problems}))
            .into_response(),
    )
}
pub(in crate::public) async fn run(
    reader: PgPool,
    writer: PgPool,
    user: User,
    slug: &str,
    surface: Surface,
) -> Response {
    request(reader, writer, user, slug, surface)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::contract::busy;

    #[test]
    fn a_sync_that_was_asked_for_is_not_asked_for_again() {
        let reply = unseen(sqlx::Error::PoolTimedOut.into()).into_response();
        assert_eq!(busy(&reply), Some(Repeat::CheckFirst));
        assert_eq!(reply.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(!reply.headers().contains_key(header::RETRY_AFTER));
        let reply = unseen(database::Error::Unusable).into_response();
        assert_eq!(reply.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }
}
