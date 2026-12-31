//! A successful page is not a watermark. Continue past known rows when an
//! earlier run missed a workout and do one complete pass every day.
use super::*;
use chrono::TimeDelta;
use std::collections::{BTreeMap, HashSet};

pub(super) struct Walk<'a> {
    old: &'a Value,
    now: DateTime<Utc>,
    through: Option<DateTime<Utc>>,
    newest: Option<DateTime<Utc>>,
    whole: bool,
    resting: bool,
    waiting: HashSet<String>,
    failed: BTreeMap<String, Value>,
}
impl<'a> Walk<'a> {
    pub(super) fn new(old: &'a Value, now: DateTime<Utc>) -> Self {
        let through = time(&old["through"]).filter(|d| *d <= now);
        let whole = through.is_none()
            || time(&old["wholeAt"]).is_none_or(|d| now - d >= TimeDelta::days(1));
        let resting = time(&old["walkAgainAt"]).is_some_and(|d| d > now);
        let mut waiting = HashSet::new();
        let mut failed = BTreeMap::new();
        for row in old["failed"].as_array().into_iter().flatten() {
            if let Some(k) = id(&row["id"]) {
                if row["tries"].as_u64().unwrap_or(0) >= 10
                    && time(&row["triedAt"]).is_some_and(|t| now - t < TimeDelta::days(1))
                {
                    failed.insert(k, row.clone());
                } else {
                    waiting.insert(k);
                }
            }
        }
        Self {
            old,
            now,
            through,
            newest: through,
            whole,
            resting,
            waiting,
            failed,
        }
    }
    pub(super) fn seen(&mut self, k: &str, w: &Value, result: &str) -> bool {
        self.waiting.remove(k);
        let start = time(&w["start_time"]);
        if let Some(t) = start.filter(|t| *t <= self.now) {
            self.newest = self.newest.max(Some(t))
        }
        if result == "failed" {
            let before = self.old["failed"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|x| x["id"] == k)
                .and_then(|x| x["tries"].as_u64())
                .unwrap_or(0);
            self.failed.insert(
                k.into(),
                json!({"id":k,"tries":before.saturating_add(1),"triedAt":self.now}),
            );
        }
        !self.whole
            && self.waiting.is_empty()
            && start.is_some_and(|d| Some(d) <= self.through)
            && matches!(result, "updated" | "skipped" | "passed")
    }
    pub(super) fn resting(&self) -> bool {
        self.resting
    }
    pub(super) fn finish(self) -> (Value, bool) {
        if self.resting {
            return (self.old.clone(), false);
        }
        if self.failed.len() > 100 {
            let mut c = self.old.clone();
            if !c.is_object() {
                c = json!({"through":null,"failed":[]});
            }
            c["walkAgainAt"] = json!(self.now + TimeDelta::days(1));
            return (c, false);
        }
        (
            json!({"through":self.newest,"wholeAt":if self.whole{json!(self.now)}else{self.old["wholeAt"].clone()},"failed":self.failed.into_values().collect::<Vec<_>>()}),
            true,
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skip_only_after_the_hole_and_never_advance_to_future() {
        let now = Utc::now();
        let old = json!({"wholeAt":now,"through":now-TimeDelta::hours(1),"failed":[{"id":"miss","tries":2,"triedAt":now}]});
        let row = json!({"start_time":now-TimeDelta::days(3)});
        let mut walk = Walk::new(&old, now);
        assert!(!walk.seen("other", &row, "skipped"));
        assert!(!walk.seen(
            "future",
            &json!({"start_time":now+TimeDelta::days(2)}),
            "inserted"
        ));
        assert!(!walk.seen("miss", &row, "failed"));
        assert!(!walk.seen("local", &row, "export"));
        assert!(walk.seen("later", &row, "passed"));
        let (c, complete) = walk.finish();
        assert!(complete);
        assert_eq!(c["through"], old["through"]);
        assert_eq!(c["failed"][0]["tries"], 3);
        let mut daily = Walk::new(&old, now + TimeDelta::days(1));
        assert!(!daily.seen("miss", &row, "updated"));
        assert!(!daily.seen("known", &row, "skipped"));
    }
}
