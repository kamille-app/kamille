//! APNs delivery. Job data contains identifiers only. Resolve the signed-in
//! device, recipient and current visibility in one call immediately before send.
use super::{Runtime, connect_database};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use bullmq::{
    Job, Queue, Worker, WorkerOptions,
    options::RedisConnectionOptions,
    types::{BackoffStrategy, RemoveOnFinish},
};
use chrono::{DateTime, Utc};
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    env,
    sync::{Arc, Mutex},
    time::Duration,
};
use uuid::Uuid;

const MINUTE: i64 = 60_000;
fn retry(status: u16, reason: &str, attempt: u32) -> Option<i64> {
    let factor = 1_i64 << attempt.min(5);
    match (status, reason) {
        (500.., _) => Some(15 * MINUTE * factor),
        (_, "TooManyProviderTokenUpdates") => Some(20 * MINUTE),
        (429, _) => Some(MINUTE * factor),
        (_, "IdleTimeout") => Some(30_000 * factor),
        _ => None,
    }
}

fn excerpt(raw: &str) -> String {
    let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= 140 {
        return text;
    }
    format!("{}…", text.chars().take(139).collect::<String>().trim_end())
}
fn compose(d: &Value) -> Option<Value> {
    let badge = d["badge"].as_i64()?;
    if d["id"].is_null() {
        return Some(json!({"aps":{"badge":badge}}));
    }
    let actor = ["actor", "username"]
        .iter()
        .find_map(|k| d[*k].as_str().map(excerpt).filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "Someone".into());
    let mut path = None;
    let post = if let Some(update) = d["update"].as_str() {
        let key = url::form_urlencoded::byte_serialize(update.as_bytes()).collect::<String>();
        path = Some(format!("/dashboard/feed?update={key}"));
        "update"
    } else {
        if let Some(activity) = d["activity"].as_str() {
            path = Some(format!("/dashboard/fitness/workouts/{activity}"));
        }
        "workout"
    };
    let (thread, title, body): (&str, String, String) = match d["kind"].as_str()? {
        "likes" => (
            "like",
            "New like".into(),
            format!("{actor} liked your {post}."),
        ),
        "comments" => {
            let comment = excerpt(d["comment"].as_str()?);
            let what = format!("{actor} commented on your {post}");
            if comment.is_empty() {
                ("comment", "New comment".into(), format!("{what}."))
            } else {
                ("comment", what, comment)
            }
        }
        "followRequests" => {
            path = Some("/dashboard/settings/social#friend-requests".into());
            (
                "friend_request",
                "Friend request".into(),
                format!("{actor} sent you a friend request."),
            )
        }
        "follows" => {
            path = d["username"]
                .as_str()
                .filter(|s| {
                    (3..=30).contains(&s.len())
                        && s.bytes().all(|c| {
                            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-')
                        })
                })
                .map(|s| format!("/u/{s}"));
            (
                "friend_accepted",
                "Friend request accepted".into(),
                format!("{actor} accepted your friend request."),
            )
        }
        "syncFailures" | "reconnectNeeded" => {
            let slug = d["provider"].as_str()?;
            let service = match slug {
                "hevy" => "Hevy",
                "strava" => "Strava",
                "spotify" => "Spotify",
                "github" => "GitHub",
                "hardcover" => "Hardcover",
                "todoist" => "Todoist",
                "google-calendar" => return None,
                _ => "A connected service",
            };
            path = Some("/dashboard/integrations".into());
            if d["kind"] == "syncFailures" {
                (
                    "sync_failed",
                    "Sync failed".into(),
                    format!("{service} did not sync."),
                )
            } else {
                if service != "A connected service" {
                    path = Some(format!("/dashboard/integrations#{slug}"));
                }
                (
                    "reconnect_needed",
                    "Connection ended".into(),
                    format!("{service} needs to be reconnected."),
                )
            }
        }
        "importFinished" => {
            let source = match d["source"].as_str()? {
                "goodreads" => {
                    path = Some("/dashboard/books".into());
                    "Goodreads"
                }
                "letterboxd" => {
                    path = Some("/dashboard/movies".into());
                    "Letterboxd"
                }
                _ => return None,
            };
            let status = if d["failed"] == true {
                "failed"
            } else {
                "finished"
            };
            (
                "import_finished",
                format!("Import {status}"),
                format!("Your {source} import {status}."),
            )
        }
        "checkInReady" => {
            path = Some("/dashboard/health?tab=strategy".into());
            (
                "check_in_ready",
                "Weekly check-in".into(),
                "Your weekly check-in is ready.".into(),
            )
        }
        "moderation" => (
            "moderation",
            "Kamille".into(),
            "An admin changed something you shared. Open Kamille to see.".into(),
        ),
        _ => return None,
    };
    Some(
        json!({"aps":{"alert":{"title":title,"body":body},"badge":badge,"sound":"default","thread-id":thread},
        "notificationId":d["id"],"url":path.map(|s|format!("{}{s}",crate::origin::public()))}),
    )
}

struct Key {
    id: String,
    team: String,
    key: EncodingKey,
    cached: Mutex<Option<(i64, String)>>,
}
fn id(name: &str) -> Option<String> {
    let value = env::var(name).ok()?.trim().to_owned();
    (!value.is_empty()
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.')))
    .then_some(value)
}
impl Key {
    fn load(prefix: &str) -> Option<Self> {
        let pem = env::var(format!("{prefix}_KEY")).ok()?.replace("\\n", "\n");
        let contents = pem
            .trim()
            .strip_prefix("-----BEGIN PRIVATE KEY-----")?
            .strip_suffix("-----END PRIVATE KEY-----")?;
        let der = STANDARD
            .decode(contents.split_whitespace().collect::<String>())
            .ok()?;
        Some(Self {
            id: id(&format!("{prefix}_KEY_ID"))?,
            team: id("APNS_TEAM_ID")?,
            key: EncodingKey::from_ec_der(&der),
            cached: Mutex::new(None),
        })
    }
    fn token(&self, renew: bool) -> Option<String> {
        let now = Utc::now().timestamp();
        let mut cache = self.cached.lock().ok()?;
        if let Some((issued, token)) = cache.as_ref() {
            if renew && now - issued < 1200 {
                return None;
            }
            if !renew && now - issued < 2400 {
                return Some(token.clone());
            }
        }
        let token = self.sign(now)?;
        *cache = Some((now, token.clone()));
        Some(token)
    }
    fn sign(&self, now: i64) -> Option<String> {
        let mut header = Header::new(Algorithm::ES256);
        header.kid = Some(self.id.clone());
        header.typ = None;
        jsonwebtoken::encode(&header, &json!({"iss":self.team,"iat":now}), &self.key).ok()
    }
}
struct Client {
    #[cfg(test)]
    test_endpoint: Option<std::net::SocketAddr>,
    http: reqwest::Client,
    topic: String,
    production: Key,
    sandbox: Option<Key>,
}
struct Answer {
    status: u16,
    reason: String,
    gone: Option<DateTime<Utc>>,
}
impl Client {
    fn load() -> Option<Self> {
        let production = Key::load("APNS")?;
        production.token(false)?;
        let sandbox =
            if env::var("APNS_SANDBOX_KEY").is_ok() || env::var("APNS_SANDBOX_KEY_ID").is_ok() {
                let key = Key::load("APNS_SANDBOX")?;
                key.token(false)?;
                Some(key)
            } else {
                None
            };
        Some(Self {
            #[cfg(test)]
            test_endpoint: None,
            http: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .https_only(true)
                .http2_prior_knowledge()
                .timeout(Duration::from_secs(10))
                .build()
                .ok()?,
            topic: id("APNS_BUNDLE_ID")?,
            production,
            sandbox,
        })
    }
    /// The same requests over HTTP/2 without TLS, to the rehearsal's stand-in.
    #[cfg(all(test, feature = "queue-rehearsal"))]
    fn rehearse(self) -> Self {
        Self {
            test_endpoint: Some(kamille_platform::outside::stand_in()),
            http: reqwest::Client::builder()
                .http2_prior_knowledge()
                .timeout(Duration::from_secs(10))
                .build()
                .unwrap(),
            ..self
        }
    }
    async fn send(&self, d: &Value, payload: &Value) -> Result<Answer, &'static str> {
        let (host, key) = match d["env"].as_str() {
            Some("development") => (
                "api.sandbox.push.apple.com",
                self.sandbox.as_ref().unwrap_or(&self.production),
            ),
            Some("production") => ("api.push.apple.com", &self.production),
            _ => return Err("InvalidDevice"),
        };
        let device = d["token"]
            .as_str()
            .filter(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_hexdigit()))
            .ok_or("InvalidDevice")?;
        let url = format!("https://{host}/3/device/{device}");
        #[cfg(test)]
        let url = self
            .test_endpoint
            .map_or(url, |addr| format!("http://{addr}/3/device/{device}"));
        let mut token = key.token(false).ok_or("BadKey")?;
        let request_id = Uuid::new_v4().to_string();
        for refresh in [false, true] {
            let mut req = self
                .http
                .post(&url)
                .bearer_auth(&token)
                .header("apns-id", &request_id)
                .header("apns-topic", &self.topic)
                .header("apns-push-type", "alert")
                .header("apns-priority", if d["id"].is_null() { "5" } else { "10" })
                .header(
                    "apns-expiration",
                    (d["expires"].as_i64().unwrap_or(0) / 1000).to_string(),
                );
            if let Some(id) = d["id"].as_str() {
                req = req.header("apns-collapse-id", id);
            }
            let mut res = req.json(payload).send().await.map_err(|err| {
                if err.is_timeout() {
                    "Timeout"
                } else {
                    "ConnectionError"
                }
            })?;
            let status = res.status().as_u16();
            if status == 200 {
                return Ok(Answer {
                    status,
                    reason: String::new(),
                    gone: None,
                });
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = res.chunk().await.map_err(|_| "ConnectionError")? {
                if bytes.len() + chunk.len() > 8192 {
                    break;
                }
                bytes.extend_from_slice(&chunk);
            }
            let response = serde_json::from_slice::<Value>(&bytes).unwrap_or_default();
            let reason = response["reason"]
                .as_str()
                .filter(|v| {
                    (1..=60).contains(&v.len()) && v.bytes().all(|c| c.is_ascii_alphanumeric())
                })
                .map(str::to_owned)
                .unwrap_or_else(|| format!("Status{status}"));
            if !refresh
                && reason == "ExpiredProviderToken"
                && let Some(new) = key.token(true)
            {
                token = new;
                continue;
            }
            let gone = response["timestamp"]
                .as_i64()
                .and_then(DateTime::from_timestamp_millis);
            return Ok(Answer {
                status,
                reason,
                gone,
            });
        }
        Err("BadKey")
    }
}

fn transient(ms: i64) -> bullmq::Error {
    bullmq::Error::ProcessingError(format!("push retry {ms}"))
}
fn backoff(kind: &str, message: &str) -> i64 {
    if kind != "asked" {
        return -1;
    }
    message
        .rsplit_once("push retry ")
        .and_then(|(_, tail)| tail.parse::<i64>().ok())
        .filter(|ms| (1..=28_800_000).contains(ms))
        .unwrap_or(30_000)
}
async fn count(
    db: &PgPool,
    kind: &str,
    result: &str,
    device: Uuid,
    d: &Value,
    until: Option<DateTime<Utc>>,
) -> bullmq::Result<bool> {
    sqlx::query_scalar("SELECT public.kamille_worker_push_result($1,$2,$3,$4,$5)")
        .bind(kind)
        .bind(result)
        .bind(device)
        .bind(d["token"].as_str())
        .bind(until)
        .fetch_one(db)
        .await
        .map_err(|_| transient(30_000))
}
async fn process(job: &Job, db: &PgPool, client: &Client) -> bullmq::Result<Value> {
    let data = job.data();
    let malformed = || bullmq::Error::Unrecoverable("invalid push job".into());
    let uuid = |field: &str| {
        data[field]
            .as_str()
            .and_then(|value| Uuid::parse_str(value).ok())
            .ok_or_else(malformed)
    };
    let device = uuid("deviceId")?;
    let (kind, notice, at) = match job.name() {
        "push-alert" => (
            "alert",
            Some(uuid("notificationId")?),
            Some(data["at"].as_i64().ok_or_else(malformed)?),
        ),
        "push-badge" => ("badge", None, None),
        _ => return Err(malformed()),
    };
    let d: Value = sqlx::query_scalar("SELECT public.kamille_worker_push($1,$2,$3)")
        .bind(device)
        .bind(notice)
        .bind(at)
        .fetch_one(db)
        .await
        .map_err(|_| transient(30_000))?;
    if let Some(skip) = d["skipped"].as_str() {
        return Ok(json!({"skipped":skip}));
    }
    let payload = compose(&d).ok_or_else(malformed)?;
    let attempt = job.attempts_made();
    let answer = match client.send(&d, &payload).await {
        Ok(a) => a,
        Err(reason) => {
            count(db, kind, reason, device, &d, None).await?;
            if matches!(reason, "BadKey" | "InvalidDevice") {
                return Ok(json!({"refused":reason}));
            }
            return Err(transient(
                [30000, 300000, 1800000, 7200000, 18000000][attempt.min(4) as usize],
            ));
        }
    };
    if answer.status == 200 {
        // Accounting failure after acceptance must never trigger another send.
        if count(db, kind, "sent", device, &d, None).await.is_err() {
            tracing::warn!("could not count accepted push");
        }
        return Ok(json!({"sent":true}));
    }
    let reason = answer.reason;
    if answer.status == 410
        || matches!(
            reason.as_str(),
            "Unregistered" | "ExpiredToken" | "BadDeviceToken"
        )
    {
        let registered = d["registered"]
            .as_str()
            .and_then(|ts| ts.parse::<DateTime<Utc>>().ok())
            .ok_or_else(malformed)?;
        let removed = count(
            db,
            kind,
            &reason,
            device,
            &d,
            Some(answer.gone.unwrap_or(registered).min(registered)),
        )
        .await?;
        return Ok(json!({"refused":reason,"removed":removed}));
    }
    count(db, kind, &reason, device, &d, None).await?;
    if let Some(ms) = retry(answer.status, &reason, attempt) {
        return Err(transient(ms));
    }
    Ok(json!({"refused":reason}))
}

/// Return variable names only. A signature check never contacts Apple.
pub fn diagnostics() -> (Vec<&'static str>, Vec<&'static str>) {
    let mut missing = Vec::new();
    let mut bad = Vec::new();
    if !env::var("APNS_KEY").is_ok_and(|s| {
        s.contains("-----BEGIN PRIVATE KEY-----") && s.contains("-----END PRIVATE KEY-----")
    }) {
        missing.push("APNS_KEY")
    }
    for name in ["APNS_KEY_ID", "APNS_TEAM_ID", "APNS_BUNDLE_ID"] {
        if id(name).is_none() {
            missing.push(name)
        }
    }
    if missing.is_empty() {
        if Key::load("APNS").and_then(|key| key.token(false)).is_none() {
            bad.push("APNS_KEY")
        }
        if (env::var_os("APNS_SANDBOX_KEY").is_some()
            || env::var_os("APNS_SANDBOX_KEY_ID").is_some())
            && Key::load("APNS_SANDBOX")
                .and_then(|key| key.token(false))
                .is_none()
        {
            bad.push("APNS_SANDBOX_KEY")
        }
    }
    (missing, bad)
}

/// Queue the push messages of a notification.
pub(super) async fn alert(push: &Queue, item: &Value) -> Result<(), ()> {
    kamille_platform::jobs::alert(item, |data| async move {
        push.add("push-alert", data)
            .attempts(6)
            .backoff(BackoffStrategy::Custom("asked".into()))
            .remove_on_complete(RemoveOnFinish::Count(100))
            .remove_on_fail(RemoveOnFinish::Count(200))
            .await
            .map(drop)
            .map_err(drop)
    })
    .await
}

pub fn configured() -> bool {
    Client::load().is_some()
}
pub async fn start(writable: bool) -> Result<Option<Runtime>, &'static str> {
    match env::var("KAMILLE_RUST_PUSH").as_deref() {
        Ok("0") if writable && super::schedules::standalone() => {
            let url =
                env::var("KAMILLE_PUSH_DATABASE_URL").map_err(|_| "missing push database URL")?;
            let db = connect_database(&url, true).await?;
            return Ok(Some(Runtime {
                workers: vec![],
                pumps: vec![super::effects::Pump::disabled_badges(db.clone())],
                db,
            }));
        }
        Ok("0") | Err(env::VarError::NotPresent) => return Ok(None),
        Ok("1") if writable => {}
        _ => return Err("invalid push configuration"),
    }
    let url = env::var("REDIS_URL").map_err(|_| "missing Redis URL")?;
    if !url.starts_with("redis://") && !url.starts_with("rediss://") {
        return Err("invalid Redis URL");
    }
    let db_url = env::var("KAMILLE_PUSH_DATABASE_URL").map_err(|_| "missing push database URL")?;
    let client = Client::load().ok_or("invalid push credentials")?;
    #[cfg(all(test, feature = "queue-rehearsal"))]
    let client = client.rehearse();
    let client = Arc::new(client);
    let db = connect_database(&db_url, true).await?;
    let conn = RedisConnectionOptions::new().url(url);
    let queue = tokio::time::timeout(
        Duration::from_secs(10),
        super::schedules::connect("kamille-push", &conn),
    )
    .await
    .map_err(|_| "push producer timeout")?
    .map_err(|_| "push queue unavailable")?;
    let pool = db.clone();
    let worker = tokio::time::timeout(
        Duration::from_secs(15),
        Worker::with_options(
            "kamille-push",
            move |job: Job, _| {
                let db = pool.clone();
                let client = client.clone();
                async move {
                    let result = process(&job, &db, &client).await;
                    if let Err(error) = &result {
                        super::report_failure(&db, &job, error).await;
                    }
                    result
                }
            },
            WorkerOptions::new()
                .concurrency(1)
                .connection(conn)
                .backoff_strategy(Arc::new(|_, kind, msg, _| {
                    let delay = backoff(kind, msg);
                    Box::pin(async move { delay })
                })),
        ),
    )
    .await
    .map_err(|_| "push startup timeout")?
    .map_err(|_| "push unavailable")?;
    let pump = super::effects::Pump::badges(db.clone(), queue);
    Ok(Some(Runtime::consume(worker, db, "push", vec![pump])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alerts_only_show_approved_text() {
        let d = json!({"id":"note","badge":3,"kind":"reconnectNeeded","provider":"whoop","token":"secret","title":"private","comment":"private"});
        let p = compose(&d).unwrap();
        assert_eq!(
            p["aps"]["alert"]["body"],
            "A connected service needs to be reconnected."
        );
        assert_eq!(
            p["url"],
            format!("{}/dashboard/integrations", crate::origin::public())
        );
        for value in ["secret", "private", "whoop"] {
            assert!(!p.to_string().contains(value));
        }
        assert_eq!(
            compose(&json!({"badge":2})),
            Some(json!({"aps":{"badge":2}}))
        );
    }
    #[test]
    fn stable_alert_contract() {
        let d = json!({"id":"note","kind":"comments","actor":" Ro\nWan ","update":"book:id:finished","comment":"Hello\nthere","badge":2});
        assert_eq!(
            compose(&d),
            Some(
                json!({"aps":{"alert":{"title":"Ro Wan commented on your update","body":"Hello there"},
            "thread-id":"comment","sound":"default","badge":2},"notificationId":"note","url":format!("{}/dashboard/feed?update=book%3Aid%3Afinished", crate::origin::public())})
            )
        );
        assert_eq!(excerpt(&"🙂".repeat(143)).chars().count(), 140);
    }
    #[test]
    fn retries_use_apple_delays() {
        assert_eq!(retry(503, "", 2), Some(3600000));
        assert_eq!(retry(429, "TooManyProviderTokenUpdates", 3), Some(1200000));
        assert_eq!(retry(429, "", 1), Some(120000));
        assert_eq!(retry(403, "InvalidProviderToken", 1), None);
        assert_eq!(backoff("asked", &transient(120000).to_string()), 120000);
        assert_eq!(backoff("asked", "failure"), 30000);
    }

    #[tokio::test]
    async fn delivers_over_http2_and_reads_rejection_timestamp() {
        use axum::{
            Json, Router,
            http::{HeaderMap, StatusCode, Version},
            routing::post,
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = Router::new().route(
            "/3/device/abcd",
            post(
                |version: Version, headers: HeaderMap, Json(payload): Json<Value>| async move {
                    assert_eq!(version, Version::HTTP_2);
                    assert!(
                        headers["authorization"]
                            .to_str()
                            .unwrap()
                            .starts_with("Bearer ")
                    );
                    assert_eq!(headers["apns-topic"], "app.test");
                    assert_eq!(headers["apns-push-type"], "alert");
                    assert_eq!(headers["apns-expiration"], "12345");
                    assert_eq!(headers["apns-priority"], "10");
                    assert_eq!(headers["apns-collapse-id"], "note");
                    assert_eq!(payload["aps"]["thread-id"], "friend_request");
                    (
                        StatusCode::GONE,
                        Json(json!({"reason":"Unregistered","timestamp":123456789})),
                    )
                },
            ),
        );
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let der = ring::signature::EcdsaKeyPair::generate_pkcs8(
            &ring::signature::ECDSA_P256_SHA256_FIXED_SIGNING,
            &ring::rand::SystemRandom::new(),
        )
        .unwrap();
        let client = Client {
            test_endpoint: Some(addr),
            http: reqwest::Client::builder()
                .no_proxy()
                .http2_prior_knowledge()
                .timeout(Duration::from_secs(4))
                .build()
                .unwrap(),
            topic: "app.test".to_owned(),
            production: Key {
                id: "test".into(),
                team: "test".into(),
                key: EncodingKey::from_ec_der(der.as_ref()),
                cached: Mutex::new(None),
            },
            sandbox: None,
        };
        let d = json!({"env":"development","token":"abcd","expires":12345678,"badge":2,"kind":"followRequests","id":"note"});
        let answer = client.send(&d, &compose(&d).unwrap()).await.unwrap();
        server.abort();
        assert_eq!(answer.status, 410);
        assert_eq!(answer.reason, "Unregistered");
        assert_eq!(answer.gone.unwrap().timestamp_millis(), 123456789);
    }

    // A P-256 key made only for this test, in the three PKCS#8 forms that occur:
    // with curve parameters and public key, with public key, and neither.
    const TEST_KEYS: [&str; 3] = [
        "MIGTAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBHkwdwIBAQQgohYy2H0oWSr5BVuyjC9uCTpNsbpgWrPw9SnQi0MLrgWgCgYIKoZIzj0DAQehRANCAAS2VcsPt6mekhW12mxbSf9YEp5n9bJB1V/jvhGOBDeNpGJ/c3+7b7iKYU4HPV8BFDKh4k1xwEkuYfQ9vXecqE3n",
        "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgohYy2H0oWSr5BVuyjC9uCTpNsbpgWrPw9SnQi0MLrgWhRANCAAS2VcsPt6mekhW12mxbSf9YEp5n9bJB1V/jvhGOBDeNpGJ/c3+7b7iKYU4HPV8BFDKh4k1xwEkuYfQ9vXecqE3n",
        "MEECAQAwEwYHKoZIzj0CAQYIKoZIzj0DAQcEJzAlAgEBBCCiFjLYfShZKvkFW7KML24JOk2xumBas/D1KdCLQwuuBQ==",
    ];
    // Made with jsonwebtoken 10.4. ES256 signatures are deterministic here.
    const TEST_TOKEN: &str = "eyJhbGciOiJFUzI1NiIsImtpZCI6IlRFU1RLRVkifQ.eyJpYXQiOjE3MDAwMDAwMDAsImlzcyI6IlRFU1RURUFNIn0.8n8loREcBZ9n-zF3aBgFZKkaBy9BBujH6G83lFFllZAroQ77VZCWzweAw6_S8XowIev-Mr10SWUfowFoaT0rYg";

    #[test]
    fn signs_provider_tokens_like_the_previous_library() {
        use base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let sign = |der: &[u8]| {
            Key {
                id: "TESTKEY".into(),
                team: "TESTTEAM".into(),
                key: EncodingKey::from_ec_der(der),
                cached: Mutex::new(None),
            }
            .sign(1_700_000_000)
        };
        for key in TEST_KEYS {
            assert_eq!(
                sign(&STANDARD.decode(key).unwrap()).as_deref(),
                Some(TEST_TOKEN)
            );
        }
        assert_eq!(sign(b"not a key"), None);

        // Check the token itself with an independent implementation.
        let (message, signature) = TEST_TOKEN.rsplit_once('.').unwrap();
        let der = STANDARD.decode(TEST_KEYS[1]).unwrap();
        ring::signature::UnparsedPublicKey::new(
            &ring::signature::ECDSA_P256_SHA256_FIXED,
            &der[der.len() - 65..],
        )
        .verify(
            message.as_bytes(),
            &URL_SAFE_NO_PAD.decode(signature).unwrap(),
        )
        .unwrap();
        let (header, claims) = message.split_once('.').unwrap();
        let read = |part: &str| -> Value {
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(part).unwrap()).unwrap()
        };
        assert_eq!(read(header), json!({"alg":"ES256","kid":"TESTKEY"}));
        assert_eq!(read(claims), json!({"iss":"TESTTEAM","iat":1_700_000_000}));
    }
}
