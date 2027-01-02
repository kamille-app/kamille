use super::*;
use crate::database;
use axum::{Json, http::header};
use chrono::{DateTime, SecondsFormat, Utc};
use tokio::time::{Duration, Instant, sleep};

#[derive(Clone, Copy, PartialEq)]
pub(in crate::public) enum Surface {
    General,
    Fitness,
    Books,
    Music,
}

fn refusal(surface: Surface, slug: &str, status: &str, delay: Option<u64>) -> Response {
    let Some(name) = kamille_connections::name(slug) else {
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

/// Spotify asked Kamille to wait. A sync by hand would not start before that, so it is
/// refused and not queued.
pub(in crate::public) struct Wait {
    until: DateTime<Utc>,
    seconds: u64,
}
impl Wait {
    pub(in crate::public) async fn of(
        writer: &PgPool,
        user: &str,
        slug: &str,
    ) -> Result<Option<Self>, database::Error> {
        if slug != "spotify" {
            return Ok(None);
        }
        let until = kamille_music::asked_to_wait(writer, user).await?;
        Ok(until.and_then(|until| Self::at(until, Utc::now())))
    }
    fn at(until: DateTime<Utc>, now: DateTime<Utc>) -> Option<Self> {
        let left = (until - now).num_milliseconds();
        // A day is the longest wait that a sync takes from Spotify.
        let seconds = u64::try_from(left).ok()?.div_ceil(1000).min(86400);
        (seconds > 0).then_some(Self { until, seconds })
    }
    fn sentence(&self) -> String {
        let minutes = self.seconds.div_ceil(60);
        let (n, unit) = if minutes < 120 {
            (minutes, "minute")
        } else {
            (minutes.div_ceil(60), "hour")
        };
        let s = if n == 1 { "" } else { "s" };
        format!("Spotify asked Kamille to wait. Try again in {n} {unit}{s}.")
    }
    fn refuse(&self, body: Value) -> Response {
        let wait = [(header::RETRY_AFTER, self.seconds.to_string())];
        (StatusCode::TOO_MANY_REQUESTS, wait, Json(body)).into_response()
    }
    fn app(&self) -> Response {
        let until = self.until.to_rfc3339_opts(SecondsFormat::Millis, true);
        self.refuse(
            json!({"error":{"code":"rate_limited","message":self.sentence(),"canSyncAt":until}}),
        )
    }
    pub(in crate::public) fn web(&self) -> Response {
        self.refuse(json!({"retryAfter":self.seconds,"error":self.sentence()}))
    }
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
    let wait = Wait::of(&writer, &user.id, slug).await;
    // Nothing is asked for yet.
    if let Some(wait) = wait.map_err(|e| ApiError::mobile(e).repeat(Repeat::Safe))? {
        return Ok(wait.app());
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
            other => {
                // It can have failed because Spotify asked Kamille to wait.
                if let Ok(Some(wait)) = Wait::of(&writer, &user.id, slug).await {
                    return Ok(wait.app());
                }
                return Ok(refusal(surface, slug, other.unwrap_or_default(), None));
            }
        }
    };
    if surface == Surface::Music {
        let status = kamille_music::music_status(&writer, &user.id).await;
        return Ok(Json(status.map_err(unseen)?).into_response());
    }
    let Some(mut connection) = super::details(&reader, &writer, &user.id, &[slug])
        .await
        // The sync goes on, and a repeat would ask for another one.
        .map_err(|e| e.repeat(Repeat::CheckFirst))?
        .into_iter()
        .find(|v| v["service"] == slug)
    else {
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
    let problems = kamille_connections::describe(
        &finished["summary"],
        kamille_connections::name(slug).unwrap_or_default(),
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
    fn a_wait_says_how_long() {
        let now = Utc::now();
        let wait = |ms| Wait::at(now + chrono::Duration::milliseconds(ms), now);
        assert!(wait(0).is_none() && wait(-5000).is_none());
        for (seconds, header, words) in [
            (1, 1, "1 minute"),
            (61, 61, "2 minutes"),
            (119 * 60, 7140, "119 minutes"),
            (119 * 60 + 1, 7141, "2 hours"),
            (40 * 3600, 86400, "24 hours"),
        ] {
            let wait = wait(seconds * 1000).unwrap();
            assert_eq!(wait.seconds, header);
            let sentence = format!("Spotify asked Kamille to wait. Try again in {words}.");
            assert_eq!(wait.sentence(), sentence);
        }
        assert_eq!(wait(1200).unwrap().seconds, 2);
    }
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
