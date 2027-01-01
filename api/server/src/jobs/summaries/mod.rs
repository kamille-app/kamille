//! Claim a scheduled window only once its content is ready. An ambiguous
//! provider response must never turn into a second send.
mod render;
use crate::identity::Delivery;
#[cfg(not(all(test, feature = "queue-rehearsal")))]
use crate::identity::summary_email;
// A rehearsal hands the message to its stand-in. The real sender stays off.
#[cfg(all(test, feature = "queue-rehearsal"))]
use super::consumers::summary_email;
use chrono::{Datelike, Days, NaiveDate, Weekday};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

const PERIODS: [&str; 3] = ["daily", "weekly", "monthly"];
fn text(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}
fn hash(email: &str) -> String {
    hex::encode(Sha256::digest(email.trim().to_lowercase()))
}
fn enabled(n: &Value, p: &str) -> bool {
    if n["summaries"].is_null() {
        n["summary"] == p
    } else {
        n["summaries"][p] == true
    }
}
fn due(n: &Value, today: NaiveDate, p: &str) -> bool {
    if !enabled(n, p) || n["hour"].as_i64().unwrap_or(0) < 7 {
        return false;
    }
    if (p == "weekly" && today.weekday() != Weekday::Mon) || (p == "monthly" && today.day() != 1) {
        return false;
    }
    let through = if n["through"].is_string() && n["summary"] == p {
        &n["through"]
    } else {
        &n["through"][p]
    };
    text(through)
        .and_then(|v| v.parse::<NaiveDate>().ok())
        .is_none_or(|d| today.pred_opt().is_some_and(|end| d < end))
}
#[derive(Clone, Copy)]
struct Period<'a> {
    name: &'a str,
    start: NaiveDate,
    end: NaiveDate,
}
impl<'a> Period<'a> {
    fn before(name: &'a str, date: NaiveDate) -> Option<Self> {
        let end = if name == "monthly" {
            date.with_day(1)?
        } else {
            date
        }
        .pred_opt()?;
        let start = match name {
            "daily" => end,
            "weekly" => end.checked_sub_days(Days::new(6))?,
            "monthly" => end.with_day(1)?,
            _ => return None,
        };
        Some(Self { name, start, end })
    }
}
struct Recipient<'a> {
    db: &'a PgPool,
    meta: &'a Value,
    ticket: Option<Uuid>,
    user: &'a str,
    today: NaiveDate,
}
impl<'a> Recipient<'a> {
    fn new(db: &'a PgPool, meta: &'a Value, ticket: Option<Uuid>) -> Result<Self, ()> {
        Ok(Self {
            db,
            meta,
            ticket,
            user: text(&meta["id"]).ok_or(())?,
            today: text(&meta["date"]).ok_or(())?.parse().map_err(|_| ())?,
        })
    }
    async fn state(&self, op: &str, d: &Value) -> Result<Option<Value>, ()> {
        sqlx::query_scalar("SELECT public.kamille_worker_summary_state($1,$2,$3)")
            .bind(self.user)
            .bind(op)
            .bind(d)
            .fetch_one(self.db)
            .await
            .map_err(|_| ())
    }
    async fn load(&self, w: Period<'_>, morning: bool) -> Result<Value, ()> {
        sqlx::query_scalar::<_, Option<Value>>(
            "SELECT public.kamille_worker_summary_window($1,$2,$3,$4,$5,$6)",
        )
        .bind(self.user)
        .bind(w.start)
        .bind(w.end)
        .bind(self.meta["zone"].as_str().ok_or(())?)
        .bind(morning.then_some(self.today))
        .bind(self.ticket)
        .fetch_one(self.db)
        .await
        .map_err(|_| ())?
        .ok_or(())
    }
    async fn send(&self, w: Period<'_>) -> Result<&'static str, ()> {
        let schedule = self.ticket.is_none();
        let email = text(&self.meta["email"]).ok_or(())?;
        let mut d = json!({"period":w.name,"end":w.end,"email":email,"hash":hash(email),"ticket":self.ticket,"trouble":self.meta["trouble"]});
        let mut data = self.load(w, w.name == "daily").await?;
        let empty = ![
            "activities",
            "cycles",
            "meals",
            "checkins",
            "weight",
            "watched",
            "episodes",
            "finished",
        ]
        .iter()
        .any(|k| data[k].as_array().is_some_and(|a| !a.is_empty()));
        if empty {
            if schedule && self.state("claim", &d).await?.is_none() {
                return Ok("skip");
            }
            return Ok("skippedEmpty");
        }
        if schedule
            && w.name == "daily"
            && self.meta["hour"].as_i64().is_some_and(|h| h < 10)
            && data["connected"] == true
            && data["morning"].is_null()
        {
            return Ok("waitingForWhoop");
        }
        let previous = if w.name != "daily"
            && let Some(prev) = Period::before(w.name, w.start)
        {
            self.load(prev, false).await.unwrap_or_default()
        } else {
            Value::Null
        };
        if w.name == "daily"
            && data["weather"]["high"].is_null()
            && let (Some(lat), Some(lon)) = (
                data["weather"]["lat"].as_i64(),
                data["weather"]["lon"].as_i64(),
            )
            && let Some(result) = crate::weather_provider::fetch(
                lat as i32,
                lon as i32,
                self.today,
                self.today,
                false,
                chrono::Utc::now().naive_utc(),
            )
            .await
            && let Some(day) = result["days"].as_array().and_then(|a| a.first())
        {
            for (key, field) in [
                ("low", "low"),
                ("high", "high"),
                ("precipitation", "mm"),
                ("code", "code"),
            ] {
                data["weather"][key] = day[field].clone();
            }
        }
        let (subject, html, plain) = render::message(self.meta, w, &data, &previous)?;
        let Some(claim) = self
            .state(if schedule { "claim" } else { "demand" }, &d)
            .await?
        else {
            return Ok("skip");
        };
        d["previous"] = claim["previous"].clone();
        let delivery = summary_email(email, &subject, html, plain).await;
        let action = match delivery {
            Delivery::Sent => {
                if self.meta["trouble"].is_object() {
                    let _ = self.state("clear", &d).await;
                }
                return Ok("sent");
            }
            Delivery::Permanent => "bounced",
            Delivery::Suppressed => "suppressed",
            Delivery::NotSent => "release",
            Delivery::Unknown => return Err(()),
        };
        if schedule {
            self.state(action, &d).await?;
            if delivery == Delivery::Permanent {
                return Ok("skip");
            }
        }
        Err(())
    }
}
async fn recipients(db: &PgPool, ticket: Option<Uuid>) -> Result<Vec<Value>, ()> {
    sqlx::query_scalar("SELECT * FROM public.kamille_worker_summary_candidates($1)")
        .bind(ticket)
        .fetch_all(db)
        .await
        .map_err(|_| ())
}
pub(super) async fn poll(db: &PgPool) -> Result<Value, ()> {
    let mut counts = json!({"checked":0,"sent":0,"skippedEmpty":0,"waitingForWhoop":0});
    let mut problems = 0;
    for n in recipients(db, None).await? {
        let Some(email) = text(&n["email"]) else {
            continue;
        };
        if n["trouble"]["stopped"] == true && n["trouble"]["address"] == hash(email) {
            continue;
        }
        let recipient = Recipient::new(db, &n, None)?;
        for p in PERIODS {
            if !due(&n, recipient.today, p) {
                continue;
            }
            let w = Period::before(p, recipient.today).ok_or(())?;
            counts["checked"] = json!(counts["checked"].as_u64().unwrap() + 1);
            match recipient.send(w).await {
                Ok("skip") => (),
                Ok(k) => counts[k] = json!(counts[k].as_u64().unwrap() + 1),
                Err(_) => problems += 1,
            }
        }
    }
    if problems > 0 {
        tracing::warn!(problems, "Summary deliveries could not be confirmed");
        super::record_problem(db, "summary-emails").await
    }
    if counts["waitingForWhoop"] == 0 {
        counts.as_object_mut().unwrap().remove("waitingForWhoop");
    }
    Ok(counts)
}
async fn demand(db: &PgPool, ticket: Uuid, requested: Option<&str>) -> Result<Value, ()> {
    let mut candidates = recipients(db, Some(ticket)).await?;
    let Some(n) = candidates.pop() else {
        return Ok(json!({"result":"missing"}));
    };
    if n["email"].is_null() {
        return Ok(json!({"result":"verify"}));
    }
    let recipient = Recipient::new(db, &n, Some(ticket))?;
    let period = requested
        .or_else(|| PERIODS.into_iter().find(|p| enabled(&n, p)))
        .unwrap_or("weekly");
    let w = Period::before(period, recipient.today).ok_or(())?;
    let sent = match recipient.send(w).await? {
        "sent" => true,
        "skippedEmpty" => false,
        _ => return Err(()),
    };
    Ok(json!({"period":period,"sent":sent,"empty":!sent,"start":w.start,"end":w.end}))
}
pub(super) async fn drain(db: &PgPool) -> Result<bool, ()> {
    let Some(j) = sqlx::query_scalar::<_, Option<Value>>(
        "SELECT public.kamille_worker_summary_request(NULL,NULL)",
    )
    .fetch_one(db)
    .await
    .map_err(|_| ())?
    else {
        return Ok(false);
    };
    let ticket = serde_json::from_value::<Uuid>(j["ticket"].clone()).map_err(|_| ())?;
    let answer = if j["user"].is_null() {
        poll(db).await
    } else {
        demand(db, ticket, text(&j["period"])).await
    };
    sqlx::query("SELECT public.kamille_worker_summary_request($1,$2)")
        .bind(ticket)
        .bind(answer.unwrap_or_else(|_| json!({"result":"failed"})))
        .execute(db)
        .await
        .map_err(|_| ())?;
    Ok(true)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_periods() {
        let today = "2021-03-01".parse().unwrap();
        let mut n = json!({"summary":"daily","summaries":{"daily":true,"monthly":true,"weekly":true},"through":"2021-02-28","hour":7});
        assert!(!due(&n, today, "daily"));
        assert!(due(&n, today, "weekly"));
        assert!(due(&n, today, "monthly"));
        let w = Period::before("monthly", today).unwrap();
        assert_eq!(w.start.to_string(), "2021-02-01");
        assert_eq!(w.end.to_string(), "2021-02-28");
        n["hour"] = json!(6);
        assert!(!due(&n, today, "monthly"));
        n["summaries"] = json!({});
        assert!(!enabled(&n, "daily"));
        assert_eq!(hash("A@b.test "), hash("a@b.test"));
    }
}
