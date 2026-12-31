//! Scheduled one-way calendar sync. A provider response is never logged or
//! passed to the Redis job. Each page set is complete before replacing rows.
mod client;
pub(super) mod connection;
mod parse;
#[cfg(all(test, feature = "queue-rehearsal"))]
mod rehearsal;

use crate::{identity::notification_email, integration_key::Key};
use chrono::{NaiveDate, Utc};
use client::Google;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use uuid::Uuid;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Error {
    Auth,
    Unauthorized,
    Rate,
    Disabled,
    Refused,
    Failed,
    Overtaken,
}
type Result<T> = std::result::Result<T, Error>;

struct Run<'a> {
    db: &'a PgPool,
    google: &'a Google,
    key: &'a Key,
    account: Uuid,
    run: Uuid,
    today: NaiveDate,
    grant: Value,
    access: Option<String>,
}

fn summary(done: &[Uuid], stats: &Value, sources: &Value) -> Value {
    let mut changes = vec![];
    let mut n = 0;
    for (kind, rows) in [("event", stats), ("calendar", sources)] {
        let mut change = json!({"kind":kind});
        for field in ["added", "updated", "removed", "failed"] {
            let value = match (kind, field) {
                ("event", "added") => &stats["inserted"],
                ("calendar", "failed") => &stats["failedCalendars"],
                _ => &rows[field],
            }
            .as_u64()
            .unwrap_or(0);
            if value > 0 {
                change[field] = json!(value);
                if field != "failed" {
                    n += value;
                }
            }
        }
        if change.as_object().unwrap().len() > 1 {
            changes.push(change);
        }
    }
    json!({"done":done,"stats":stats,"summary":{"v":1,"changes":changes},"changes":n})
}

impl Run<'_> {
    async fn step(&self, op: &str, input: Value) -> Result<Value> {
        sqlx::query_scalar::<_, Option<Value>>(
            "SELECT public.kamille_worker_calendar_step($1,$2,$3,$4,$5)",
        )
        .bind(self.account)
        .bind(self.run)
        .bind(self.grant["refresh"].as_str())
        .bind(op)
        .bind(input)
        .fetch_one(self.db)
        .await
        .map_err(|_| Error::Failed)?
        .ok_or(Error::Overtaken)
    }
    async fn renew(&mut self) -> Result<()> {
        let enc = self.grant["refresh"].as_str().ok_or(Error::Auth)?;
        let iv = self.grant["nonce"].as_str().ok_or(Error::Auth)?;
        let refresh = self.key.open(enc, iv).ok_or(Error::Failed)?;
        let reply = self.google.renew(&refresh).await?;
        let access = reply["access_token"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(Error::Failed)?;
        let seconds = reply["expires_in"]
            .as_f64()
            .filter(|s| *s > 0.0 && *s <= 86400.)
            .ok_or(Error::Failed)?;
        let (access_enc, nonce) = self.key.seal(access).ok_or(Error::Failed)?;
        let mut update = json!({"access":access_enc,"iv":nonce,"seconds":seconds,"type":reply["token_type"].as_str().unwrap_or("Bearer")});
        if let Some(rotated) = reply["refresh_token"].as_str().filter(|s| !s.is_empty()) {
            let (new, iv) = self.key.seal(rotated).ok_or(Error::Failed)?;
            update["refresh"] = json!(new);
            update["nonce"] = json!(iv);
        }
        self.step("token", update.clone()).await?;
        if update["refresh"].is_string() {
            self.grant = update;
        }
        self.access = Some(access.to_owned());
        Ok(())
    }
    async fn list(&mut self, id: Option<&str>) -> Result<Value> {
        for attempt in 0..2 {
            if self.access.is_none() {
                self.renew().await?;
            }
            match self
                .google
                .list(self.access.as_deref().ok_or(Error::Failed)?, id, self.today)
                .await
            {
                Err(Error::Unauthorized) if attempt == 0 => self.access = None,
                Err(Error::Unauthorized) => return Err(Error::Auth),
                result => return result,
            }
        }
        Err(Error::Auth)
    }
    async fn sync(&mut self) -> Result<()> {
        if self.grant["refresh"].as_str().is_none() || self.grant["nonce"].as_str().is_none() {
            return Err(Error::Auth);
        }
        if self.grant["fresh"] == true
            && let (Some(enc), Some(iv)) =
                (self.grant["access"].as_str(), self.grant["iv"].as_str())
        {
            self.access = Some(self.key.open(enc, iv).ok_or(Error::Failed)?);
        }
        let sources = self.list(None).await?;
        if !sources
            .as_array()
            .is_some_and(|rows| rows.iter().any(|r| r["is_primary"] == true))
        {
            return Err(Error::Failed);
        }
        let calendars = self.step("sources", sources).await?;
        let mut stats =
            json!({"inserted":0,"updated":0,"removed":0,"skipped":0,"failedCalendars":0});
        let mut done = vec![];
        loop {
            let next = self
                .step("next", summary(&done, &stats, &calendars))
                .await?;
            let Some(raw) = next["id"].as_str() else {
                return Ok(());
            };
            let id = Uuid::parse_str(raw).map_err(|_| Error::Failed)?;
            done.push(id);
            let external = next["external"].as_str().ok_or(Error::Failed)?;
            match self.list(Some(external)).await {
                Ok(events) => {
                    let changed = self
                        .step("events", json!({"source":id,"events":events}))
                        .await?;
                    for key in ["inserted", "updated", "removed", "skipped"] {
                        stats[key] = json!(
                            stats[key].as_u64().unwrap_or(0) + changed[key].as_u64().unwrap_or(0)
                        );
                    }
                }
                Err(Error::Refused) => {
                    stats["failedCalendars"] =
                        json!(stats["failedCalendars"].as_u64().unwrap_or(0) + 1)
                }
                Err(err) => return Err(err),
            }
        }
    }
    async fn fail(&self, error: Error) -> Result<()> {
        let code = match error {
            Error::Rate => "rate",
            Error::Auth => "auth",
            Error::Disabled => "disabled",
            _ => "failed",
        };
        let answer = self.step("error", json!({"code":code})).await?;
        if let Some(to) = answer["to"].as_str() {
            let _ = notification_email(
                to,
                "Google Calendar sync failed",
                "Kamille could not sync Google Calendar. Check the connection and try again.",
                "View connections",
                &format!("{}/dashboard/integrations", crate::origin::public()),
            )
            .await;
        }
        Ok(())
    }
}

async fn run_one(
    db: &PgPool,
    google: &Google,
    key: &Key,
    account: Uuid,
    run: Uuid,
    grant: Value,
) -> Result<()> {
    let mut job = Run {
        db,
        google,
        key,
        account,
        run,
        grant,
        access: None,
        today: Utc::now().date_naive(),
    };
    let result = tokio::time::timeout(Duration::from_secs(12 * 60), job.sync())
        .await
        .unwrap_or(Err(Error::Failed));
    if let Err(error) = result
        && error != Error::Overtaken
    {
        job.fail(error).await?;
    }
    result
}

pub(super) async fn request(db: &PgPool) -> std::result::Result<bool, ()> {
    let Some(task) =
        sqlx::query_scalar::<_, Option<Value>>("SELECT public.kamille_worker_calendar_request()")
            .fetch_one(db)
            .await
            .map_err(|_| ())?
    else {
        return Ok(false);
    };
    if task["grant"].is_null() {
        return Ok(true);
    }
    let account = serde_json::from_value(task["account"].clone()).map_err(|_| ())?;
    let grant = task["grant"].clone();
    let run = serde_json::from_value(grant["run"].clone()).map_err(|_| ())?;
    let ok = match (Google::configured(), Key::load()) {
        (Ok(Some(google)), Some(key)) => run_one(db, &google, &key, account, run, grant)
            .await
            .is_ok(),
        _ => {
            sqlx::query(r#"SELECT public.kamille_worker_calendar_step($1,$2,$3,'error','{"code":"failed"}')"#)
       .bind(account).bind(run).bind(grant["refresh"].as_str()).execute(db).await.map_err(|_|())?;
            false
        }
    };
    if let Some(answer) = task["answer"].as_str() {
        sqlx::query("SELECT public.kamille_worker_calendar_answer($1,$2)")
            .bind(answer.parse::<Uuid>().map_err(|_| ())?)
            .bind(ok)
            .execute(db)
            .await
            .map_err(|_| ())?;
    }
    Ok(true)
}

pub(super) async fn poll(db: &PgPool) -> std::result::Result<Value, ()> {
    let counts = json!({"checked":0,"failed":0,"synced":0,"deferred":0,"busy":0});
    let Some(google) = Google::configured().map_err(|_| ())? else {
        return Ok(counts);
    };
    let key = Key::load().ok_or(())?;
    run_poll(db, &google, &key).await
}
async fn run_poll(db: &PgPool, google: &Google, key: &Key) -> std::result::Result<Value, ()> {
    let mut counts = json!({"checked":0,"failed":0,"synced":0,"deferred":0,"busy":0});
    let targets =
        sqlx::query_scalar::<_, Uuid>("SELECT * FROM public.kamille_worker_calendar_targets()")
            .fetch_all(db)
            .await
            .map_err(|_| ())?;
    counts["checked"] = json!(targets.len());
    if targets.is_empty() {
        return Ok(counts);
    }

    let mut problems = vec![];
    for account in targets {
        let grant = sqlx::query_scalar::<_, Option<Value>>(
            "SELECT public.kamille_worker_calendar_start($1)",
        )
        .bind(account)
        .fetch_one(db)
        .await
        .map_err(|_| ())?;
        let outcome = if let Some(grant) = grant {
            let run = serde_json::from_value(grant["run"].clone()).map_err(|_| ())?;
            match run_one(db, google, key, account, run, grant).await {
                Ok(()) => "synced",
                Err(error) => {
                    if !matches!(error, Error::Rate | Error::Overtaken) {
                        problems.push(run);
                    }
                    "failed"
                }
            }
        } else {
            "busy"
        };
        counts[outcome] = json!(counts[outcome].as_u64().unwrap_or(0) + 1);
    }
    if !problems.is_empty() {
        let enabled = match std::env::var("PROBLEM_ALERTS_EMAIL")
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "on" => true,
            "off" => false,
            _ => std::env::var("NODE_ENV").as_deref() == Ok("production"),
        };
        if sqlx::query_scalar::<_, bool>("SELECT public.kamille_worker_calendar_problem($1,$2)")
            .bind(problems)
            .bind(enabled)
            .fetch_one(db)
            .await
            .map_err(|_| ())?
            && crate::identity::worker_alert(db, "google-calendar-poll")
                .await
                .is_err()
        {
            tracing::warn!("could not confirm calendar poll alert delivery");
        }
    }
    Ok(counts)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quiet_and_partial_runs_have_compatible_history() {
        assert_eq!(
            summary(&[], &json!({}), &json!({}))["summary"],
            json!({"v":1,"changes":[]})
        );
        let data = summary(
            &[],
            &json!({"inserted":1,"skipped":4,"failedCalendars":1}),
            &json!({"updated":2}),
        );
        assert_eq!(data["changes"], 3);
        assert_eq!(
            data["summary"]["changes"],
            json!([{"kind":"event","added":1},{"kind":"calendar","updated":2,"failed":1}])
        );
    }
}
