//! Project only the fields consumed by the activity dashboard. Never persist
//! response bodies, issue text, branch names, or individual commit messages.
use super::sync::{Error, Result};
use chrono::{DateTime, Datelike, Months, TimeDelta, Utc};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) type Time = DateTime<Utc>;
pub(super) fn time(v: &Value) -> Option<Time> {
    v.as_str()?.parse().ok()
}
pub(super) fn quarter(at: Time) -> String {
    format!("{}Q{}", at.year(), at.month0() / 3 + 1)
}
pub(super) fn start(q: &str) -> Result<Time> {
    let (year, part) = q.split_once('Q').ok_or(Error::Failed)?;
    let part = part
        .parse::<u32>()
        .ok()
        .filter(|n| (1..=4).contains(n))
        .ok_or(Error::Failed)?;
    let year = year
        .parse()
        .ok()
        .filter(|n| (1900..=9998).contains(n))
        .ok_or(Error::Failed)?;
    Ok(chrono::NaiveDate::from_ymd_opt(year, part * 3 - 2, 1)
        .ok_or(Error::Failed)?
        .and_time(chrono::NaiveTime::MIN)
        .and_utc())
}
pub(super) fn bounds(q: &str, now: Time) -> Result<(Time, Time)> {
    let from = start(q)?;
    Ok((
        from,
        (from + Months::new(3) - TimeDelta::milliseconds(1)).min(now),
    ))
}
fn text(v: &Value, limit: usize) -> Option<&str> {
    v.as_str()
        .filter(|s| !s.is_empty() && s.len() <= limit && !s.contains('\0'))
}
pub(super) fn next(connection: &Value) -> Result<Value> {
    match connection["pageInfo"]["hasNextPage"].as_bool() {
        Some(true) => Ok(json!(
            text(&connection["pageInfo"]["endCursor"], 1000).ok_or(Error::Failed)?
        )),
        Some(false) => Ok(Value::Null),
        None => Err(Error::Failed),
    }
}
fn array(v: &Value) -> Result<&[Value]> {
    v.as_array().map(Vec::as_slice).ok_or(Error::Failed)
}

#[derive(Default)]
pub(super) struct Page {
    repos: BTreeMap<String, Value>,
    activities: BTreeMap<(&'static str, String), Value>,
    commits: Vec<Value>,
    pulls: BTreeMap<String, Value>,
    pub after: Value,
    pub oldest: Option<Time>,
    pub restricted: u64,
    pub meta: Value,
}
impl Page {
    pub fn body(mut self) -> Value {
        self.commits.extend(self.activities.into_values());
        self.meta["repos"] = Value::Array(self.repos.into_values().collect());
        self.meta["events"] = Value::Array(self.commits);
        if !self.pulls.is_empty() {
            self.meta["pulls"] = Value::Array(self.pulls.into_values().collect())
        }
        self.meta
    }
    fn keep<'a>(&mut self, r: &'a Value) -> Option<&'a str> {
        let id = text(&r["id"], 200)?;
        let name = text(&r["nameWithOwner"], 300)?;
        self.repos.insert(
            id.to_owned(),
            json!({"id":id,"name":name,"private":r["isPrivate"]==true}),
        );
        Some(id)
    }
    fn event(&mut self, kind: &'static str, id: &str, repo: &str, at: Time, n: u64) {
        self.activities.insert(
            (kind, id.to_owned()),
            json!({"kind":kind,"id":id,"repo":repo,"at_time":at,"n":n}),
        );
    }
    fn commit(&mut self, repo: &str, at: Time, bucket: &str, n: u64) {
        self.commits
            .push(json!({"kind":"commit","repo":repo,"at_time":at,"n":n,"bucket":bucket}));
    }
    /// Add the next page of the same history, to save both at once.
    pub fn extend(&mut self, next: Self) {
        self.repos.extend(next.repos);
        self.commits.extend(next.commits);
    }
    pub fn list(field: &str, v: &Value) -> Result<Self> {
        let conn = &v["viewer"][field];
        let mut page = Self {
            after: next(conn)?,
            ..Self::default()
        };
        for node in array(&conn["nodes"])? {
            let opened = time(&node["createdAt"]);
            let modified = time(&node["updatedAt"]);
            page.oldest = (if field == "issues" { opened } else { modified }).or(page.oldest);
            let (Some(id), Some(at), Some(repo)) = (
                text(&node["id"], 200),
                opened,
                page.keep(&node["repository"]),
            ) else {
                continue;
            };
            if field == "pullRequests" {
                let (Some(num), Some(modified)) = (node["number"].as_u64(), modified) else {
                    continue;
                };
                let merged = time(&node["mergedAt"]);
                let state = match node["state"].as_str() {
                    _ if merged.is_some() => "merged",
                    Some("MERGED") => "merged",
                    Some("CLOSED") => "closed",
                    Some("OPEN") => "open",
                    _ => continue,
                };
                let closed = time(&node["closedAt"]).filter(|_| state == "closed");
                let title: String = node["title"]
                    .as_str()
                    .unwrap_or_default()
                    .chars()
                    .filter(|c| *c != '\0')
                    .take(300)
                    .collect();
                page.pulls.insert(id.into(),json!({"id":id,"repo":repo,"num":num,"title":title,"state":state,"draft":node["isDraft"]==true,"opened":at,"closed":closed,"merged":merged,"modified":modified}));
                page.event("pr_opened", id, repo, at, 1);
                page.activities.remove(&("pr_closed", id.to_owned()));
                page.activities.remove(&("pr_merged", id.to_owned()));
                if let Some(t) = closed {
                    page.event("pr_closed", id, repo, t, 1)
                }
                if let Some(t) = merged {
                    page.event("pr_merged", id, repo, t, 1)
                }
            } else {
                page.event(
                    if field == "issues" {
                        "issue_opened"
                    } else {
                        "comment"
                    },
                    id,
                    repo,
                    at,
                    1,
                );
            }
        }
        Ok(page)
    }
    pub fn contributions(v: &Value, q: &str, first: bool) -> Result<Self> {
        let c = &v["viewer"]["contributionsCollection"];
        let reviews = &c["pullRequestReviewContributions"];
        let mut page = Self {
            after: next(reviews)?,
            restricted: c["restrictedContributionsCount"].as_u64().unwrap_or(0),
            ..Self::default()
        };
        if first {
            page.meta["replace"] = json!(q);
            for row in array(&c["commitContributionsByRepository"])? {
                let Some(repo) = page.keep(&row["repository"]) else {
                    continue;
                };
                for day in array(&row["contributions"]["nodes"])? {
                    if let (Some(at), Some(n)) = (
                        time(&day["occurredAt"]),
                        day["commitCount"].as_u64().filter(|n| *n > 0),
                    ) {
                        page.commit(repo, at, q, n);
                    }
                }
            }
        }
        for node in array(&reviews["nodes"])? {
            let r = &node["pullRequestReview"];
            if !matches!(
                r["state"].as_str(),
                Some("APPROVED" | "CHANGES_REQUESTED" | "COMMENTED" | "DISMISSED")
            ) {
                continue;
            }
            let (Some(id), Some(repo), Some(at)) = (
                text(&r["id"], 200),
                page.keep(&node["repository"]),
                time(&r["submittedAt"]).or_else(|| time(&node["occurredAt"])),
            ) else {
                continue;
            };
            page.event("review", id, repo, at, 1);
            if let Some(n) = r["comments"]["totalCount"].as_u64().filter(|n| *n > 0) {
                page.event("review_comment", id, repo, at, n)
            }
        }
        Ok(page)
    }
    pub fn private(
        v: &Value,
        id: &str,
        from: Time,
        to: Time,
        all: bool,
        first: bool,
    ) -> Result<Option<Self>> {
        let r = &v["repository"];
        if r["id"] != id || r["isPrivate"] != true || r["isFork"] == true {
            return Ok(None);
        }
        let mut page = Self::default();
        if page.keep(r).is_none() {
            return Ok(None);
        }
        if first {
            page.meta["replace_private"] = json!(id);
            if !all {
                page.meta["from_window"] = json!(format!("private:{}", quarter(from)));
            }
        } else {
            page.meta["add"] = json!(true);
        }
        let h = &r["defaultBranchRef"]["target"]["history"];
        if !r["defaultBranchRef"].is_null() {
            page.after = next(h)?;
            for node in array(&h["nodes"])? {
                if let Some(at) = time(&node["authoredDate"]).filter(|t| *t >= from && *t <= to) {
                    page.commit(id, at, &format!("private:{}", quarter(at)), 1);
                }
            }
        }
        Ok(Some(page))
    }
}
pub(super) fn fingerprint(data: &Value) -> Result<String> {
    let mut ids = array(&data["installations"])?
        .iter()
        .map(|v| {
            format!(
                "{}:{}:{}:{}",
                v["id"].as_u64().map(|i| i.to_string()).unwrap_or_default(),
                text(&v["account"]["login"], 100).unwrap_or_default(),
                text(&v["repository_selection"], 20).unwrap_or_default(),
                text(&v["updated_at"], 40).unwrap_or_default()
            )
        })
        .collect::<Vec<_>>();
    ids.sort();
    Ok(ids.join("|"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contribution_pages_keep_counts_and_drop_content() {
        let v = json!({"viewer":{"contributionsCollection":{"restrictedContributionsCount":4,
        "commitContributionsByRepository":[{"repository":{"id":"r","nameWithOwner":"a/b","isPrivate":false},"contributions":{"nodes":[{"occurredAt":"2026-03-20T00:00:00Z","commitCount":5}]}}],
        "pullRequestReviewContributions":{"nodes":[{"occurredAt":"2026-01-01T00:00:00Z","repository":{"id":"r","nameWithOwner":"a/b"},
        "pullRequestReview":{"id":"x","comments":{"totalCount":3},"state":"APPROVED","body":"sensitive"}}],"pageInfo":{"hasNextPage":true,"endCursor":"next"}}}}});
        let page = Page::contributions(&v, "2026Q1", true).unwrap();
        assert_eq!(page.after, "next");
        let data = page.body();
        assert!(!data.to_string().contains("sensitive"));
        assert_eq!(data["events"].as_array().unwrap().len(), 3);
        assert_eq!(data["events"][0]["n"], 5);
        assert_eq!(data["replace"], "2026Q1");
        assert!(Page::contributions(&Value::Null, "2026Q1", true).is_err());
    }
    #[test]
    fn window_boundaries() {
        let end = start("2027Q1").unwrap();
        assert_eq!(quarter(end - TimeDelta::milliseconds(1)), "2026Q4");
        assert_eq!(
            bounds("2026Q4", end).unwrap().1,
            end - TimeDelta::milliseconds(1)
        );
        assert!(start("2026Q5").is_err());
    }
}
