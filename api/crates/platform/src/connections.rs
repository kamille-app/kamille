//! The services that an account can connect, such as Strava. Here is what every feature
//! with such a service needs: whether this installation is set up for it, how the
//! connection is, and the switches and jobs that change it.
use crate::{
    database::{Error, record, scalar},
    integration_key::Key,
    origin::app_origin,
    settings,
};
use chrono::{Duration, NaiveDateTime, SecondsFormat, Utc};
use serde_json::{Value, json};
use sqlx::{FromRow, PgExecutor, PgPool};
use tokio::time::Instant;
use uuid::Uuid;

/// A service, for the functions that change a connection. A feature crate names the ones
/// it changes, and `scripts/crate-layers.py` lists which those may be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ConnectedService {
    Hevy,
    Strava,
    Whoop,
    Spotify,
    Todoist,
    Hardcover,
    Github,
    GoogleCalendar,
}

impl ConnectedService {
    /// For the server, which has the name from the address of a request.
    pub fn from_slug(slug: &str) -> Option<Self> {
        Some(match slug {
            "hevy" => Self::Hevy,
            "strava" => Self::Strava,
            "whoop" => Self::Whoop,
            "spotify" => Self::Spotify,
            "todoist" => Self::Todoist,
            "hardcover" => Self::Hardcover,
            "github" => Self::Github,
            "google-calendar" => Self::GoogleCalendar,
            _ => return None,
        })
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::Hevy => "hevy",
            Self::Strava => "strava",
            Self::Whoop => "whoop",
            Self::Spotify => "spotify",
            Self::Todoist => "todoist",
            Self::Hardcover => "hardcover",
            Self::Github => "github",
            Self::GoogleCalendar => "google-calendar",
        }
    }
}

/// A choice that belongs to a connection. Its name starts with that of the service.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ConnectionSwitch {
    /// Send workouts to Hevy.
    Hevy,
    /// Share the totals of GitHub.
    Github,
    SpotifyPlaylists,
    SpotifyLikedSongs,
}

/// Whether this can be the address of a GitHub App, below `github.com/apps/`.
pub fn valid_slug(slug: &str) -> bool {
    (1..=100).contains(&slug.len())
        && !slug.starts_with('-')
        && !slug.ends_with('-')
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn app_slug(read: impl Fn(&str) -> Option<String>) -> Option<String> {
    settings::credentials_from("github", &read)?;
    read("GITHUB_APP_SLUG")
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| valid_slug(s))
}

/// The address of the installation's GitHub App, if GitHub can be connected.
pub fn github_slug() -> Option<String> {
    Key::load()?;
    app_slug(settings::read)
}

// Hevy takes a personal API key at connect time. All eight services encrypt
// the grant before handing it to a worker. Never send client settings to JS.
fn configured_with(slug: &str, has_key: bool, read: impl Fn(&str) -> Option<String>) -> bool {
    has_key
        && match slug {
            "hevy" => true,
            "github" => app_slug(read).is_some(),
            _ => settings::credentials_from(slug, read).is_some(),
        }
}

/// Whether this installation is set up for a service.
pub fn configured(slug: &str) -> bool {
    configured_with(slug, Key::load().is_some(), settings::read)
}

/// A service as the installation offers it.
#[derive(FromRow)]
pub struct Provider {
    pub display_name: String,
    pub enabled: bool,
}

/// Nothing if the service was taken away.
pub async fn provider(pool: &PgPool, slug: &str) -> Result<Option<Provider>, Error> {
    Ok(record(
        "SELECT display_name, enabled FROM public.integration_providers
          WHERE slug = $1 AND deleted_at IS NULL",
    )
    .bind(slug)
    .fetch_optional(pool)
    .await?)
}

fn iso(time: NaiveDateTime) -> String {
    time.and_utc().to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// A service and how the account's connection to it is.
#[derive(FromRow)]
pub struct Connection {
    pub service: String,
    name: String,
    pub state: String,
    last_synced_at: Option<NaiveDateTime>,
    problem: Option<String>,
    running_since: Option<NaiveDateTime>,
    last_manual: Option<NaiveDateTime>,
}

impl Connection {
    pub fn is_linked(&self) -> bool {
        !matches!(self.state.as_str(), "not_connected" | "unavailable")
    }

    /// Whether it can be read again at all, now or after a wait.
    pub fn can_sync(&self) -> bool {
        self.is_linked() && self.state != "needs_reconnect"
    }

    /// As the app shows it beside other things.
    pub fn brief(&self) -> Value {
        let problem = problem(&self.name, &self.state, self.problem.as_deref());
        json!({
            "service": self.service,
            "name": self.name,
            "state": self.state,
            "lastSyncedAt": self.last_synced_at.filter(|_| self.is_linked()).map(iso),
            "error": problem,
            "manageUrl": format!("{}/dashboard/integrations#{}", app_origin(), self.service),
        })
    }

    /// As the app shows it on a page about connections. Only the feature knows what
    /// disconnecting would erase, and adds it.
    pub fn full(&self, now: NaiveDateTime) -> Value {
        let recent = |time| time > now - Duration::minutes(15);
        let again = self
            .last_manual
            .and_then(|time| time.checked_add_signed(Duration::minutes(1)))
            .filter(|&time| self.can_sync() && time > now);
        let mut item = self.brief();
        item["isSyncing"] = json!(self.is_linked() && self.running_since.is_some_and(recent));
        item["canSync"] = json!(self.can_sync());
        item["canSyncAt"] = json!(again.map(iso));
        item["erasedOnDisconnect"] = Value::Null;
        item
    }
}

/// The connections of an account, those that it has first. `services` leaves the others
/// out. A single one is there even if it is unavailable.
pub async fn connections(
    pool: &PgPool,
    user: &str,
    services: &[&str],
) -> Result<Vec<Connection>, Error> {
    let found: Vec<Connection> = record(
        "SELECT p.slug AS service, p.display_name AS name,
                CASE WHEN NOT p.enabled OR (p.slug='hardcover' AND NOT $3) THEN 'unavailable'
                  WHEN d.interrupted AND a.settings_state<>'needs_reconnect' THEN 'sync_failed'
                  ELSE coalesce(a.settings_state,'not_connected') END AS state,
                a.last_synced_at, a.running_since, a.last_manual,
                CASE WHEN d.interrupted THEN 'interrupted' ELSE a.settings_problem END AS problem
           FROM public.integration_providers p LEFT JOIN public.kamille_api_service_connections a
             ON a.provider_slug=p.slug AND a.user_id=$1
           LEFT JOIN public.kamille_api_account_directory d
             ON d.provider_slug=a.provider_slug AND d.user_id=a.user_id
          WHERE p.deleted_at IS NULL
            AND p.slug IN ('hevy','strava','whoop','spotify','todoist','hardcover','github')
            AND (p.slug<>'github' OR $2)",
    )
    .bind(user)
    .bind(configured("github"))
    .bind(configured("hardcover"))
    .fetch_all(pool)
    .await?;
    let mut connections = Vec::new();
    for mut connection in found {
        let service = connection.service.as_str();
        if !services.is_empty() && !services.contains(&service) {
            continue;
        }
        if !configured(service) {
            connection.state = "unavailable".into();
        }
        if connection.state != "unavailable" || services.len() == 1 {
            connections.push(connection);
        }
    }
    connections.sort_by_key(|c| (!c.is_linked(), c.name.to_lowercase()));
    Ok(connections)
}

/// Whether an account has to connect Hardcover again before it can search there. Nothing
/// without a connection.
pub async fn needs_reconnect(pool: &PgPool, user: &str) -> sqlx::Result<Option<bool>> {
    scalar("SELECT needs_reconnect FROM public.kamille_api_book_connection WHERE user_id=$1")
        .bind(user)
        .fetch_optional(pool)
        .await
}

/// A service that got too many requests. The website knows the state by these words.
pub fn slowed(name: &str) -> String {
    format!("{name} asked Kamille to slow down. Kamille tries again later.")
}

/// Why a connection does not work, in a sentence. Never echo provider errors, including
/// unknown or partial sync messages.
fn problem(name: &str, state: &str, reason: Option<&str>) -> Option<String> {
    let code = match state {
        "needs_reconnect" => "auth",
        "rate_limited" => "limited",
        "sync_failed" => reason.unwrap_or(""),
        _ => return None,
    };
    Some(match code {
        "auth" => format!("{name} needs to be reconnected."),
        "limited" => slowed(name),
        "interrupted" => "The sync was interrupted. Kamille tries again on the next sync.".into(),
        "busy" => "Another sync was already running.".into(),
        "cancelled" => format!("{name} was disconnected during the sync."),
        "offline" => format!("{name} didn't respond. Kamille tries again on the next sync."),
        "configuration" => format!("{name} sync isn't set up on this server."),
        _ => "The sync failed. Kamille tries again on the next sync.".into(),
    })
}

/// Turns a choice on or off. `false` if the service is not connected. Settings in an old form are `Unusable`.
pub async fn switch(
    db: impl PgExecutor<'_>,
    user: &str,
    switch: ConnectionSwitch,
    on: bool,
) -> Result<bool, Error> {
    let kind = match switch {
        ConnectionSwitch::Hevy => "hevy",
        ConnectionSwitch::Github => "github",
        ConnectionSwitch::SpotifyPlaylists => "playlist",
        ConnectionSwitch::SpotifyLikedSongs => "liked",
    };
    let saved: Value = scalar("SELECT public.kamille_api_write_integration_switch($1,$2,$3,$4)")
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(kind)
        .bind(on)
        .fetch_one(db)
        .await?;
    if saved["code"] == "not_connected" {
        return Ok(false);
    }
    if saved["enabled"] == on {
        Ok(true)
    } else {
        Err(Error::Unusable)
    }
}

/// Disconnect Hevy or Spotify, which need no request to the service. `false` if Hevy was
/// not connected. The others take a `job`.
pub async fn disconnect(
    pool: &PgPool,
    user: &str,
    service: ConnectedService,
) -> Result<bool, Error> {
    let reply: Value = scalar("SELECT public.kamille_api_disconnect_provider($1,$2,$3)")
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(service.slug())
        .fetch_one(pool)
        .await?;
    reply["disconnected"].as_bool().ok_or(Error::Unusable)
}

/// Why a job for a service has no result.
pub enum Undone {
    /// Another change of the connection is going on.
    Busy,
    /// The account may not use this service.
    Hidden,
    /// The service or the worker did not answer, or there is no key to encrypt with.
    Unavailable,
    Database(Error),
}
impl From<sqlx::Error> for Undone {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error.into())
    }
}
/// How long a person waits for the answer of a worker.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(33);
/// The longest time between two looks at whether it is there.
const LOOK: std::time::Duration = std::time::Duration::from_secs(1);
/// The database gives a worker no request that is older than this.
const OLDEST: std::time::Duration = std::time::Duration::from_secs(20);

/// Until when an answer still reaches the person. Ask as soon as the worker has the request,
/// with the packet of `job`. It says when the person began to wait. A request that does not say
/// so counts as the oldest one that a worker can get.
pub fn waits_until(cipher: Option<&str>, nonce: Option<&str>) -> Instant {
    let packet = || {
        let packet = Key::load()?.open(cipher?, nonce?)?;
        serde_json::from_str::<Value>(&packet).ok()
    };
    Instant::now() + waits(packet().and_then(asked), Utc::now().timestamp_millis())
}
/// What a worker gets, before it is encrypted. It says when the person began to wait.
fn packet(user: &str, id: Uuid, service: &str, operation: &str, data: Value) -> Value {
    json!({"user":user,"id":id,"provider":service,"operation":operation,
        "asked":Utc::now().timestamp_millis(),"data":data})
}
fn asked(packet: Value) -> Option<i64> {
    packet["asked"].as_i64()
}
/// The clocks of two machines may differ, so a request is never younger than now or older than
/// it can be.
fn waits(asked: Option<i64>, now: i64) -> std::time::Duration {
    let age = asked.map(|asked| u64::try_from(now.saturating_sub(asked)).unwrap_or(0));
    let age = age.map_or(OLDEST, std::time::Duration::from_millis);
    PATIENCE - LOOK - age.min(OLDEST)
}

/// Look for the answer of the worker until it is there. A look that fails has not found it yet:
/// the worker saves the connection as soon as the database is back, and the person should hear of
/// that. If nobody can look until the end of `PATIENCE`, this is the error of the last look.
async fn answer<F>(look: impl Fn() -> F) -> Result<Value, Undone>
where
    F: Future<Output = sqlx::Result<Value>>,
{
    let until = Instant::now() + PATIENCE;
    let mut delay = std::time::Duration::from_millis(100);
    loop {
        tokio::time::sleep(delay).await;
        delay = (delay * 2).min(LOOK);
        let seen = look().await;
        match seen {
            Ok(result) if result["result"] != "pending" => return Ok(result),
            _ if Instant::now() <= until => {}
            Ok(_) => return Err(Undone::Unavailable),
            Err(error) => return Err(error.into()),
        }
    }
}

/// Let a worker talk to the service, and wait for its answer: `link`, `unlink`, `feed`,
/// `calendar`, or `drain`, which nobody waits for. `data` is encrypted.
///
/// Nothing here logs an error of the database. A caller that shows no more than a failure
/// turns it into an `ApiError` first, which does.
pub async fn job(
    pool: &PgPool,
    user: &str,
    service: ConnectedService,
    operation: &str,
    data: Option<Value>,
) -> Result<Value, Undone> {
    let service = service.slug();
    let id = Uuid::new_v4();
    let payload = if let Some(data) = data {
        let packet = packet(user, id, service, operation, data);
        let (cipher, nonce) = Key::load()
            .and_then(|k| k.seal(&packet.to_string()))
            .ok_or(Undone::Unavailable)?;
        json!({"cipher":cipher,"nonce":nonce})
    } else {
        json!({})
    };
    let submit = |action: String, body: Value| {
        scalar::<Value>("SELECT public.kamille_api_provider_job($1,$2,$3,$4,$5)")
            .bind(user)
            .bind(id)
            .bind(service)
            .bind(action)
            .bind(body)
            .fetch_one(pool)
    };
    let mut result = submit(operation.to_owned(), payload).await?;
    if result["result"] == "pending" && operation != "drain" {
        result = answer(|| submit("result".into(), json!({}))).await?;
    }
    match result["result"].as_str() {
        Some("busy") => Err(Undone::Busy),
        Some("hidden") => Err(Undone::Hidden),
        Some("failed" | "gone") | None => Err(Undone::Unavailable),
        _ => Ok(result),
    }
}

#[cfg(test)]
mod tests;
