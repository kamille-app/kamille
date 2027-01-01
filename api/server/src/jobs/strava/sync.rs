use super::*;
use chrono::{Days, SecondsFormat};
use std::collections::HashSet;

fn instant(v: &Value) -> Option<DateTime<Utc>> {
    text(v)?.parse().ok()
}
fn iso(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}
fn resume(mut c: Value, now: DateTime<Utc>) -> (Value, bool) {
    let notes = if c["details"].is_object() {
        c["details"].take()
    } else {
        json!({})
    };
    let Some(through) = instant(&c["through"]).filter(|t| *t >= now - Days::new(60)) else {
        let t = iso(now);
        return (
            json!({"through":t,"older":{"before":t,"page":1},"lateAt":t,"details":notes,"isCatchingUp":true}),
            true,
        );
    };
    let mut next = json!({"through":iso(through),"older":null,"details":notes});
    for k in ["lateAt", "isCatchingUp"] {
        if let Some(v) = c.get(k) {
            next[k] = v.clone()
        }
    }
    if instant(&c["older"]["before"]).is_some()
        && c["older"]["page"]
            .as_u64()
            .is_some_and(|v| (1..1000000).contains(&v))
    {
        next["older"] = c["older"].take()
    }
    (next, false)
}
fn skip(n: &Value, now: DateTime<Utc>) -> bool {
    let tries = n["tries"].as_u64().unwrap_or(0);
    tries >= 8 || (tries >= 5 && instant(&n["triedAt"]).is_some_and(|t| t > now - Days::new(7)))
}
#[derive(Default)]
struct Stats {
    added: u64,
    updated: u64,
    skipped: u64,
    failed: u64,
}
impl<S: Covers> Run<'_, S> {
    fn report(c: &mut Value, s: &Stats, changed: Option<&str>) -> Value {
        if let Some(usage) = quota::usage() {
            c["usage"] = usage
        }
        let mut changes = vec![];
        if s.added + s.updated > 0 {
            let mut x = json!({"kind":"activity"});
            if s.added > 0 {
                x["added"] = json!(s.added)
            }
            if s.updated > 0 {
                x["updated"] = json!(s.updated)
            }
            changes.push(x);
        }
        if s.failed > 0 {
            changes.push(json!({"kind":"activity_details","failed":s.failed}));
        }
        json!({"cursor":c,"changed":changed.into_iter().collect::<Vec<_>>(),"summary":{"v":1,"changes":changes},
 "stats":{"inserted":s.added,"updated":s.updated,"skipped":s.skipped,"detailsFailed":s.failed}})
    }
    async fn progress(&self, c: &mut Value, s: &Stats, changed: Option<&str>) -> Result<()> {
        let data = Self::report(c, s, changed);
        self.step("progress", data).await?;
        Ok(())
    }
    async fn page(&mut self, filter: &str, page: u64) -> Result<Vec<Value>> {
        let data = self
            .get(&format!(
                "athlete/activities?per_page=100&{filter}&page={page}"
            ))
            .await?;
        let Value::Array(items) = data else {
            return Err(Error::Failed);
        };
        if items
            .iter()
            .any(|w| w["id"].as_u64().is_none_or(|n| n == 0))
        {
            return Err(Error::Failed);
        }
        Ok(items)
    }
    async fn save(&self, items: Vec<Value>, recent: bool, stats: &mut Stats) -> Result<()> {
        let counts = self
            .step("page", json!({"items":items,"recent":recent}))
            .await?;
        for kind in counts.as_array().ok_or(Error::Failed)? {
            match kind.as_str() {
                Some("inserted") => stats.added += 1,
                Some("updated") => stats.updated += 1,
                Some("skipped") => stats.skipped += 1,
                _ => return Err(Error::Failed),
            }
        }
        Ok(())
    }
    /// Gives what the last step of the run stores.
    pub(super) async fn sync(&mut self, stored: Value, left: &mut i64) -> Result<Value> {
        let now = Utc::now();
        let (mut c, fresh) = resume(stored, now);
        let mut s = Stats::default();
        self.access = self.token(None).await?;
        if !fresh {
            let late =
                instant(&c["lateAt"]).is_none_or(|t| t <= now - Days::new(1)) && quota::room(50);
            let after = instant(&c["through"]).ok_or(Error::Failed)?.timestamp()
                - 86400 * if late { 60 } else { 7 };
            let mut seen = HashSet::new();
            for page in 1.. {
                let mut list = self.page(&format!("after={after}"), page).await?;
                let short = list.len() < 50;
                list.retain(|w| seen.insert(w["id"].as_u64()));
                if list.is_empty() {
                    break;
                }
                self.save(list, true, &mut s).await?;
                if short && !late {
                    break;
                }
            }
            if late {
                c["lateAt"] = json!(iso(now));
            }
            c["through"] = json!(iso(now));
            self.progress(&mut c, &s, None).await?;
        }
        if let Some(before) = instant(&c["older"]["before"]) {
            let filter = format!(
                "before={}",
                (before.timestamp_millis() + 999).div_euclid(1000)
            );
            let first = c["older"]["page"]
                .as_u64()
                .unwrap_or(1)
                .saturating_sub(1)
                .max(1);
            for page in first..first + 10 {
                if !(fresh && page == 1 || quota::room(50) && (*left > 0 || page == first + 1)) {
                    break;
                }
                *left -= 1;
                let list = self.page(&filter, page).await?;
                let done = list.is_empty();
                self.save(list, false, &mut s).await?;
                if done {
                    c["older"] = Value::Null
                } else {
                    c["older"]["page"] = json!(page + 1)
                }
                self.progress(&mut c, &s, None).await?;
                if done {
                    break;
                }
            }
        }
        let mut share = (!c["older"].is_null()).then_some(50);
        let mut finished = true;
        let notes = c["details"].as_object().ok_or(Error::Failed)?;
        let retry = notes.keys().collect::<Vec<_>>();
        let skipped = notes
            .iter()
            .filter(|(_, n)| skip(n, now))
            .map(|(id, _)| id)
            .collect::<Vec<_>>();
        let pending = self
            .step("pending", json!({"retry":retry,"skip":skipped}))
            .await?;
        for v in pending.as_array().ok_or(Error::Failed)? {
            if self.failures >= 3 {
                finished = false;
                break;
            }
            let id = text(v).ok_or(Error::Failed)?;
            let known = self.step("known", json!({"id":id})).await?;
            let recent = known["recent"] == true;
            let budget = if recent { 80 } else { 50 };
            if !quota::room(budget) || (!recent && *left <= 0) {
                share = Some(budget);
                finished = false;
                break;
            }
            let tries = c["details"][id]["tries"].as_u64().unwrap_or(0);
            c["details"][id] = json!({"tries":tries+1,"triedAt":iso(Utc::now())});
            self.progress(&mut c, &s, Some(id)).await?;
            let before = self.requests;
            let result = self.detail(id, &known, false).await;
            if !recent {
                *left -= self.requests - before
            }
            match result {
                Ok((true, _, _)) => {
                    c["details"].as_object_mut().unwrap().remove(id);
                }
                Err(e @ (Error::Rate | Error::Auth | Error::Stale)) => {
                    c["details"][id]["tries"] = json!(tries);
                    self.progress(&mut c, &s, Some(id)).await?;
                    return Err(e);
                }
                _ => s.failed += 1,
            }
            self.progress(&mut c, &s, Some(id)).await?;
        }
        if share == Some(50) {
            c["isCatchingUp"] = json!(true)
        } else if finished {
            c.as_object_mut().unwrap().remove("isCatchingUp");
        }
        if let Some(share) = share {
            c["continuesAt"] = json!(quota::next(share));
        }
        Ok(Self::report(&mut c, &s, None))
    }
}
#[test]
fn interrupted_pass_keeps_retries_and_restarts_old_windows() {
    let now: DateTime<Utc> = "2026-01-01T00:00:00Z".parse().unwrap();
    let (c, fresh) = resume(
        json!({"through":"2025-08-01T00:00:00Z","details":{"42":{"tries":5,"triedAt":iso(now)}}}),
        now,
    );
    assert!(fresh && skip(&c["details"]["42"], now));
    assert!(!skip(&c["details"]["42"], now + Days::new(7)));
    let (next, fresh) = resume(c, now);
    assert!(!fresh);
    assert_eq!(next["older"]["page"], 1);
    assert!(skip(&json!({"tries":8}), now));
}
