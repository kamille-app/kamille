//! Durable, revision-fenced Hevy exports. Writes are never retried by HTTP.
//! After an ambiguous POST, scan the remote history before creating a copy.
pub(super) mod connection;
pub(super) mod import;
mod payload;
use crate::integration_key::Key;
use bullmq::types::{BackoffStrategy, RemoveOnFinish};
use chrono::{DateTime, Utc};
use kamille_platform::outside;
use reqwest::Method;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use uuid::Uuid;

pub(super) fn enabled() -> bool {
    std::env::var("KAMILLE_RUST_HEVY_EXPORT").as_deref() == Ok("1")
}
#[derive(Debug)]
enum Failure {
    Unknown,
    Refused(u16),
    Stop(&'static str),
    Busy,
    Lost,
    Database,
}
fn id(v: &Value) -> Option<String> {
    let s = if v.is_number() {
        v.to_string()
    } else {
        v.as_str()?.trim().to_owned()
    };
    (!s.is_empty() && s.len() <= 256 && !s.contains('\0')).then_some(s)
}
fn time(v: &Value) -> Option<DateTime<Utc>> {
    v.as_str()?.parse().ok()
}
fn workout_id(v: &Value) -> Option<String> {
    let obj = v.get("workout").unwrap_or(v);
    obj.as_array()
        .map(|l| l.iter().find_map(|x| id(&x["id"])))
        .unwrap_or_else(|| id(&obj["id"]))
}
async fn request(
    client: &reqwest::Client,
    base: &str,
    secret: &str,
    method: Method,
    path: &str,
    body: Option<&Value>,
) -> Result<Value, Failure> {
    let read = method == Method::GET;
    let mut request = client
        .request(method, format!("{}{path}", base))
        .header("api-key", secret)
        .header("content-type", "application/json");
    if let Some(body) = body {
        request = request.json(body)
    }
    let mut response = request.send().await.map_err(|_| Failure::Unknown)?;
    let code = response.status();
    if code.is_client_error() && (code.as_u16() != 429 || read) {
        return Err(Failure::Refused(code.as_u16()));
    }
    if !code.is_success() {
        return Err(Failure::Unknown);
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Unknown)? {
        if data.len() + chunk.len() > 16 * 1024 * 1024 {
            return Err(Failure::Unknown);
        }
        data.extend_from_slice(&chunk);
    }
    match serde_json::from_slice(&data) {
        Ok(v) => Ok(v),
        Err(_) if !read => Ok(Value::Null),
        _ => Err(Failure::Unknown),
    }
}
struct Export<'a> {
    db: &'a PgPool,
    client: &'a reqwest::Client,
    base: &'a str,
    activity: Uuid,
    ticket: Uuid,
    row: Value,
    secret: String,
}
impl Export<'_> {
    async fn step(&self, op: &str, mut args: Value) -> Result<Value, Failure> {
        for field in ["rev", "credential", "iv"] {
            args[field] = self.row[field].clone()
        }
        let result: Option<Value> =
            sqlx::query_scalar("SELECT public.kamille_worker_hevy_export($1,$2,$3,$4,$5)")
                .bind(self.row["user"].as_str())
                .bind(self.activity)
                .bind(self.ticket)
                .bind(op)
                .bind(args)
                .fetch_one(self.db)
                .await
                .map_err(|_| Failure::Database)?;
        result.ok_or(Failure::Lost)
    }
    async fn call(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, Failure> {
        request(self.client, self.base, &self.secret, method, path, body).await
    }
    async fn lookup(&self, target: &Value) -> Result<Option<String>, Failure> {
        let attempted = time(&target["attempted"]).ok_or(Failure::Unknown)?;
        let start = time(&target["start"]).ok_or(Failure::Unknown)?;
        let end = time(&target["end"]).ok_or(Failure::Unknown)?;
        let earliest = attempted - chrono::Duration::minutes(10);
        let title = target["title"].as_str().unwrap_or("").trim();
        let taken = self.step("taken", json!({})).await?;
        let mut seen = taken
            .as_array()
            .ok_or(Failure::Unknown)?
            .iter()
            .filter_map(id)
            .collect::<std::collections::HashSet<_>>();
        let mut best = None;
        let since = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("since", &earliest.to_rfc3339())
            .finish();
        for events in [true, false] {
            for page in 1..=20 {
                self.step("touch", json!({})).await?;
                let path = if events {
                    format!("/v1/workouts/events?page={page}&pageSize=10&{since}")
                } else {
                    format!("/v1/workouts?page={page}&pageSize=10")
                };
                let v = match self.call(Method::GET, &path, None).await {
                    Err(Failure::Refused(404)) if events && page == 1 => break,
                    Err(_) => return Err(Failure::Unknown),
                    Ok(v) => v,
                };
                let rows = if events {
                    v.get("events").or(v.get("workout_events"))
                } else {
                    v.get("workouts").or(v.get("data")).or(Some(&v))
                }
                .and_then(Value::as_array)
                .ok_or(Failure::Unknown)?;
                let mut older = true;
                for event in rows {
                    if events && event["type"] == "deleted" {
                        continue;
                    }
                    let w = event.get("workout").unwrap_or(event);
                    let key = id(&w["id"]).ok_or(Failure::Unknown)?;
                    let from = time(&w["start_time"]).ok_or(Failure::Unknown)?;
                    let to = time(&w["end_time"]).ok_or(Failure::Unknown)?;
                    older &= (start - from).num_milliseconds() > 2000;
                    if !seen.insert(key.clone())
                        || time(&w["created_at"]).is_some_and(|t| t < earliest)
                        || (start - from).num_milliseconds().abs() > 2000
                        || (end - to).num_milliseconds().abs() > 2000
                    {
                        continue;
                    }
                    let candidate = (w["title"].as_str().unwrap_or("").trim() != title, key);
                    if best.as_ref().is_none_or(|v| v > &candidate) {
                        best = Some(candidate);
                    }
                }
                if v["page_count"]
                    .as_u64()
                    .map_or(rows.len() < 10, |n| page >= n)
                    || (!events && older)
                {
                    return Ok(best.map(|(_, s)| s));
                }
                if page == 20 {
                    return best.map(|(_, s)| Some(s)).ok_or(Failure::Unknown);
                }
            }
        }
        Err(Failure::Unknown)
    }
    async fn deliver(&self) -> Result<String, Failure> {
        let mut remote = id(&self.row["remote"]);
        if remote.is_none() && !self.row["attempted"].is_null() {
            remote = self.lookup(&self.row).await?;
            if let Some(copy) = &remote {
                if self.step("adopt", json!({"remote":copy})).await? != true {
                    return Err(Failure::Busy);
                }
                if self.row["posted"] == self.row["rev"] {
                    return Ok(copy.clone());
                }
            }
        }
        let body = self.body().await?;
        if let Some(copy) = remote {
            if !copy
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            {
                return Err(Failure::Stop("Invalid Hevy workout identifier."));
            }
            if self.step("put", json!({"remote":copy})).await? != true {
                return Err(Failure::Busy);
            }
            return match self
                .call(Method::PUT, &format!("/v1/workouts/{copy}"), Some(&body))
                .await
            {
                Ok(_) => Ok(copy),
                Err(Failure::Refused(404)) => {
                    self.step("retry", json!({"missing":true})).await?;
                    Err(Failure::Lost)
                }
                Err(e) => Err(e),
            };
        }
        let w = &body["workout"];
        let mut target = json!({"start":w["start_time"],"end":w["end_time"],"title":w["title"]});
        let stamp = self.step("post", target.clone()).await?;
        if !stamp.is_string() {
            return Err(Failure::Busy);
        }
        target["attempted"] = stamp;
        match self.call(Method::POST, "/v1/workouts", Some(&body)).await {
            Ok(v) => {
                if let Some(key) = workout_id(&v) {
                    return Ok(key);
                }
            }
            Err(e @ Failure::Refused(_)) => return Err(e),
            Err(_) => {}
        }
        self.lookup(&target).await?.ok_or(Failure::Unknown)
    }
    async fn settle(&self, delivery: Result<String, Failure>) -> Result<Option<u64>, Failure> {
        let failure = match delivery {
            Ok(copy) => {
                return Ok(
                    (self.step("finish", json!({"remote":copy})).await? == true).then_some(0)
                );
            }
            Err(Failure::Lost) => return Ok(None),
            Err(Failure::Database) => return Err(Failure::Database),
            Err(e) => e,
        };
        let (reason, limit) = match failure {
            Failure::Stop(s) => (s, 0),
            Failure::Refused(401 | 403) => {
                ("Hevy didn't accept the connection. Check the API key.", 3)
            }
            Failure::Refused(_) => ("Hevy refused this workout.", 3),
            _ => ("Hevy didn't answer.", 17),
        };
        let attempts = self.row["attempts"].as_u64().unwrap_or(0);
        let delay = if matches!(failure, Failure::Busy) {
            Some(5)
        } else if attempts + 1 >= limit {
            None
        } else {
            Some(
                [30, 120, 600, 1800, 3600]
                    .get(attempts as usize)
                    .copied()
                    .unwrap_or(21600),
            )
        };
        let result=self.step("retry",json!({"delay":delay,"message":reason,"refused":matches!(failure,Failure::Refused(_))&&self.row["attempted"].is_null()})).await?;
        Ok(result.as_u64())
    }
}
async fn enqueue(
    queue: &bullmq::Queue,
    user: &str,
    activity: Uuid,
    delay: u64,
) -> bullmq::Result<()> {
    queue
        .add("hevy-export", json!({"userId":user,"activityId":activity}))
        .attempts(1)
        .delay(Duration::from_secs(delay))
        .backoff(BackoffStrategy::Exponential(30000))
        .remove_on_complete(RemoveOnFinish::Count(48))
        .remove_on_fail(RemoveOnFinish::Count(200))
        .await?;
    Ok(())
}
pub(super) async fn run(db: &PgPool, q: &bullmq::Queue, data: &Value) -> bullmq::Result<Value> {
    let actor = data["userId"].as_str().filter(|s| !s.is_empty());
    let failed = || bullmq::Error::Unrecoverable("Hevy export failed".into());
    let Some(activity) = data["activityId"].as_str().filter(|s| !s.is_empty()) else {
        let Some(actor) = actor else {
            return Ok(json!({"skipped":true}));
        };
        let batch: Vec<Uuid> = sqlx::query_scalar("SELECT public.kamille_worker_hevy_due($1)")
            .bind(actor)
            .fetch_all(db)
            .await
            .map_err(|_| failed())?;
        for &aid in &batch {
            enqueue(q, actor, aid, 0).await?
        }
        return Ok(json!({"queued":batch.len()}));
    };
    let activity = activity.parse().map_err(|_| failed())?;
    let key = Key::load().ok_or_else(failed)?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()
        .map_err(|_| failed())?;
    let mut work = Export {
        db,
        client: &client,
        base: outside::service("https://api.hevyapp.com"),
        activity,
        ticket: Uuid::new_v4(),
        row: json!({"user":actor}),
        secret: String::new(),
    };
    work.row = match work.step("claim", json!({})).await {
        Ok(v) => v,
        Err(Failure::Lost) => return Ok(json!({"skipped":true})),
        Err(_) => return Err(failed()),
    };
    let user = work.row["user"].as_str().ok_or_else(failed)?.to_owned();
    let secret = key.open(
        work.row["access"].as_str().unwrap_or(""),
        work.row["iv"].as_str().unwrap_or(""),
    );
    let delivery = if let Some(s) = secret {
        work.secret = s;
        tokio::time::timeout(Duration::from_secs(90), work.deliver())
            .await
            .unwrap_or(Err(Failure::Unknown))
    } else {
        Err(Failure::Unknown)
    };
    match work.settle(delivery).await {
        Ok(Some(delay)) => enqueue(q, &user, activity, delay).await?,
        Ok(None) | Err(Failure::Lost) => {}
        Err(_) => return Err(failed()),
    }
    Ok(json!({"attempted":1}))
}
#[cfg(all(test, feature = "queue-rehearsal"))]
mod rehearsal;
