//! Owner-only sync history: what can be asked for, and how a sync is shown. Only typed counts
//! leave here, never provider errors or account identifiers.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use kamille_shared::{dates::iso, ids::parse_uuid, pagination::param};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use uuid::Uuid;

pub(crate) const CALENDAR: &str = "google-calendar";

// Use the registry names, independent of the connection's current status.
pub(crate) fn name(slug: &str) -> Option<&'static str> {
    Some(match slug {
        "github" => "GitHub",
        CALENDAR => "Google Calendar",
        "hardcover" => "Hardcover",
        "hevy" => "Hevy",
        "spotify" => "Spotify",
        "strava" => "Strava",
        "todoist" => "Todoist",
        "whoop" => "Whoop",
        _ => return None,
    })
}

/// Who asks. The app does not know Google Calendar.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum View {
    Website,
    App,
    /// The app, about one service. So no item says which one it is.
    OneService,
}

/// What somebody asks the history for.
pub(crate) struct Search<'a> {
    pub provider: Option<&'a str>,
    pub run: Option<Uuid>,
    /// Also the syncs that found nothing.
    pub all: bool,
    pub limit: usize,
    pub after: Option<Position>,
}

/// The first field of the app that has a wrong value.
pub(crate) fn wrong_field(params: &[(String, String)]) -> Option<&'static str> {
    ["service", "cursor", "include", "limit"]
        .into_iter()
        .find(|key| {
            param(params, key).is_some_and(|v| {
                Search::read(&[(key.to_string(), v.to_string())], View::App).is_none()
            })
        })
}

impl<'a> Search<'a> {
    pub fn read(params: &'a [(String, String)], view: View) -> Option<Self> {
        let app = view != View::Website;
        // The app gets the first value of a field, and fields that nobody knows do not
        // matter. The website may send neither.
        if !app {
            for (i, (key, _)) in params.iter().enumerate() {
                if !matches!(
                    key.as_str(),
                    "provider" | "run" | "all" | "limit" | "cursor"
                ) || param(&params[..i], key).is_some()
                {
                    return None;
                }
            }
        }
        let provider = param(params, if app { "service" } else { "provider" });
        if let Some(slug) = provider {
            name(slug)?;
            if app && slug == CALENDAR {
                return None;
            }
        }
        let after = match param(params, "cursor") {
            Some(value) => Some(decode(value)?),
            None => None,
        };
        let run = match (app, param(params, "run")) {
            (false, Some(value)) => Some(parse_uuid(value)?),
            _ => None,
        };
        let all = match (app, param(params, if app { "include" } else { "all" })) {
            (_, None) | (true, Some("changes")) | (false, Some("0" | "false")) => false,
            (true, Some("all")) | (false, Some("1" | "true")) => true,
            _ => return None,
        };
        let raw = param(params, "limit").unwrap_or(if app { "20" } else { "10" });
        if raw.len() > (if app { 3 } else { 2 }) || !raw.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let limit = raw.parse::<usize>().ok()?;
        if limit == 0 || limit > (if app { 100 } else { 50 }) {
            return None;
        }
        Some(Self {
            provider,
            run,
            all,
            limit: limit.min(50),
            after,
        })
    }
}

/// Where a page ends: when that sync began, and its id.
pub(crate) type Position = (NaiveDateTime, Uuid);
const TIME: &str = "%Y-%m-%dT%H:%M:%S%.6f";

fn encode((time, id): Position) -> String {
    URL_SAFE_NO_PAD.encode(format!("{}|{id}", time.format(TIME)))
}

fn decode(raw: &str) -> Option<Position> {
    // 26 timestamp bytes, one separator and 36 UUID bytes. Buffer.from
    // also ignores one dangling base64 digit after the last complete group.
    if !(84..=85).contains(&raw.len())
        || !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return None;
    }
    let bytes = URL_SAFE_NO_PAD.decode(&raw[..84]).ok()?;
    let (time, id) = std::str::from_utf8(&bytes).ok()?.split_once('|')?;
    let date = NaiveDateTime::parse_from_str(time, TIME).ok()?;
    if time != date.format(TIME).to_string()
        || time.starts_with("0000")
        || time.contains(":60.")
        || id.len() != 36
    {
        return None;
    }
    Some((date, Uuid::parse_str(id).ok()?))
}

/// What a sync did with one kind of thing, as the workers write it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Change {
    kind: String,
    #[serde(default, deserialize_with = "count")]
    added: Option<u64>,
    #[serde(default, deserialize_with = "count")]
    updated: Option<u64>,
    #[serde(default, deserialize_with = "count")]
    removed: Option<u64>,
    #[serde(default, deserialize_with = "count")]
    changed: Option<u64>,
    #[serde(default, deserialize_with = "count")]
    sent: Option<u64>,
    #[serde(default, deserialize_with = "count")]
    failed: Option<u64>,
    #[serde(default, deserialize_with = "count")]
    send_failed: Option<u64>,
}
/// A count may be missing. One that is `null` makes the whole summary unusable, like any other
/// that is no number.
fn count<'de, D: Deserializer<'de>>(value: D) -> Result<Option<u64>, D::Error> {
    u64::deserialize(value).map(Some)
}

fn number(n: u64) -> String {
    match n {
        1_000_000 => "1,000,000".to_owned(),
        1000.. => format!("{},{:03}", n / 1000, n % 1000),
        _ => n.to_string(),
    }
}

/// The changes and the problems of a sync in words. Nothing if this version does not
/// understand all of it. Only the first verb per kind names the object, in each list.
pub(crate) fn describe(
    summary: &[Change],
    provider: &str,
) -> Option<(Option<String>, Option<String>)> {
    let mut changes = Vec::new();
    let mut problems = Vec::new();
    let mut seen = Vec::new();
    for change in summary {
        if seen.contains(&&change.kind) {
            return None;
        }
        seen.push(&change.kind);
        let (one, many) = match change.kind.as_str() {
            "workout" => ("workout", "workouts"),
            "workout_export" => ("workout for Hevy", "workouts for Hevy"),
            "routine" => ("routine", "routines"),
            "routine_folder" => ("routine folder", "routine folders"),
            "exercise" => ("exercise", "exercises"),
            "measurement" => ("measurement", "measurements"),
            "activity" => ("activity", "activities"),
            "activity_details" => ("activity's details", "activities' details"),
            "whoop_day" => ("day", "days"),
            "play" => ("play", "plays"),
            "ranking" => ("top list", "top lists"),
            "playlist" => ("playlist", "playlists"),
            "playlist_song" => ("playlist song", "playlist songs"),
            "playlist_feed" => ("playlist song for the Feed", "playlist songs for the Feed"),
            "liked_song" => ("liked song", "liked songs"),
            "music_insight" => ("music insight", "music insights"),
            "task" => ("task", "tasks"),
            "project" => ("project", "projects"),
            "section" => ("section", "sections"),
            "label" => ("label", "labels"),
            "book" => ("book", "books"),
            "reading_session" => ("reading session", "reading sessions"),
            "contribution" => ("contribution", "contributions"),
            "calendar" => ("calendar", "calendars"),
            "event" => ("event", "events"),
            "change" => ("change", "changes"),
            _ => return None,
        };
        let append = |list: &mut Vec<String>, counts: &[(Option<u64>, &str)]| {
            let mut first = true;
            for &(count, verb) in counts {
                let n = count.unwrap_or(0);
                if n > 1_000_000 {
                    return None;
                }
                if n == 0 {
                    continue;
                }
                let value = number(n);
                let label = if n == 1 { one } else { many };
                list.push(if first {
                    format!("{value} {label} {verb}")
                } else {
                    format!("{value} {verb}")
                });
                first = false;
            }
            Some(())
        };
        let found = [change.added, change.updated, change.removed, change.changed];
        // Rankings collapse to a single phrase, and nothing sends them anywhere.
        if change.kind == "ranking" {
            if change.sent.is_some() {
                return None;
            }
            if found.iter().flatten().any(|&n| n > 0) {
                let first = changes.is_empty();
                let words = ["top lists updated", "Top lists updated"];
                changes.push(words[usize::from(first)].to_owned());
            }
        } else {
            append(
                &mut changes,
                &[
                    (change.added, "added"),
                    (change.updated, "updated"),
                    (change.removed, "removed"),
                    (change.changed, "changed"),
                    (change.sent, &format!("sent to {provider}")),
                ],
            )?;
        }
        append(
            &mut problems,
            &[
                (change.failed, "couldn't be imported"),
                (
                    change.send_failed,
                    &format!("couldn't be sent to {provider}"),
                ),
            ],
        )?;
    }
    let words = |phrases: Vec<String>| (!phrases.is_empty()).then(|| phrases.join(", "));
    Some((words(changes), words(problems)))
}

/// A sync as the database has it.
pub(crate) struct Run {
    pub provider: String,
    pub id: Uuid,
    pub started: NaiveDateTime,
    pub finished: Option<NaiveDateTime>,
    pub status: String,
    /// Nothing if it wrote none, or one that this version does not understand.
    pub summary: Option<Vec<Change>>,
}
impl Run {
    /// The item, and whether it says more than that nothing was new. Nothing if this
    /// version cannot show the sync.
    fn present(&self, view: View, now: DateTime<Utc>) -> Option<(Value, bool)> {
        if view != View::Website && self.provider == CALENDAR {
            return None;
        }
        let provider = name(&self.provider)?;
        let words = self
            .summary
            .as_ref()
            .and_then(|summary| describe(summary, provider))
            .unwrap_or_default();
        let stale =
            self.status == "running" && now - self.started.and_utc() > Duration::minutes(15);
        let status = if stale {
            "failed"
        } else {
            self.status.as_str()
        };
        let error = match status {
            "running" | "done" => None,
            "failed" if stale => {
                Some("The sync was interrupted. Kamille tries again on the next sync.")
            }
            "failed" => Some("The sync failed. Kamille tries again on the next sync."),
            _ => return None,
        };
        let (changes, problems) = if status == "running" {
            (None, None)
        } else {
            words
        };
        let keep = status != "done" || changes.is_some() || problems.is_some();
        let mut item = json!({
            "id": self.id, "startedAt": iso(self.started), "finishedAt": self.finished.map(iso),
            "status": status, "changes": changes, "problems": problems, "error": error,
        });
        match view {
            View::Website => {
                item["provider"] = json!(self.provider);
                item["providerName"] = json!(provider);
            }
            View::App => {
                item["service"] = json!(self.provider);
                item["name"] = json!(provider);
            }
            View::OneService => {}
        }
        Some((item, keep))
    }
}

/// A page while it is being filled. The database does not know for every sync whether it
/// found something, so some of what it returns is left out here.
pub(crate) struct Page {
    view: View,
    all: bool,
    limit: usize,
    items: Vec<Value>,
    /// The last sync that is in the page.
    kept: Option<Position>,
    /// The last one that was looked at.
    pub seen: Option<Position>,
    next: Option<Position>,
}
/// What to do after some syncs are in the page.
#[derive(Debug, PartialEq)]
pub(crate) enum Then {
    LookFurther,
    Done,
    /// This version cannot show one of them.
    Unknown,
}
impl Page {
    pub fn new(search: &Search<'_>, view: View) -> Self {
        Self {
            view,
            all: search.all,
            limit: search.limit,
            items: vec![],
            kept: None,
            seen: search.after,
            next: None,
        }
    }
    /// Add the syncs after `seen`. The database was asked for one more than the limit.
    pub fn add(&mut self, runs: &[Run], now: DateTime<Utc>) -> Then {
        for run in runs {
            self.seen = Some((run.started, run.id));
            let Some((item, noteworthy)) = run.present(self.view, now) else {
                return Then::Unknown;
            };
            if self.all || noteworthy {
                if self.items.len() == self.limit {
                    self.next = self.kept;
                    return Then::Done;
                }
                self.items.push(item);
                self.kept = self.seen;
            }
        }
        if runs.len() <= self.limit {
            self.next = None;
            return Then::Done;
        }
        // If nobody looks further, the next page goes on here, even if this one is empty.
        self.next = self.seen;
        Then::LookFurther
    }
    /// The answer. The website also gets the services that have a history, with the first page.
    pub fn answer(self, services: Option<Vec<(&str, &str)>>) -> Value {
        let mut body = json!({"nextCursor":self.next.map(encode)});
        let list = if self.view == View::Website {
            "runs"
        } else {
            "items"
        };
        body[list] = Value::Array(self.items);
        if let Some(mut services) = services {
            services.sort_unstable();
            let service = |(name, slug)| json!({"slug":slug,"name":name});
            body["services"] = services.into_iter().map(service).collect();
        }
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_cursor_preserves_microseconds_and_normalizes_uuid_case() {
        let raw = "2026-03-22T14:00:02.123456|AAAAAAAA-AAAA-AAAA-AAAA-AAAAAAAAAAAA";
        let pair = decode(&URL_SAFE_NO_PAD.encode(raw)).unwrap();
        assert_eq!(encode(pair), URL_SAFE_NO_PAD.encode(raw.replace('A', "a")));
        assert!(decode("wrong").is_none());
    }

    #[test]
    fn validation_defers_to_the_correct_client() {
        assert_eq!(Search::read(&[], View::Website).unwrap().limit, 10);
        assert_eq!(Search::read(&[], View::App).unwrap().limit, 20);
        let repeated = [("limit".into(), "100".into()), ("limit".into(), "0".into())];
        assert_eq!(Search::read(&repeated, View::App).unwrap().limit, 50);
        assert!(Search::read(&repeated, View::Website).is_none());
        for (key, value) in [
            ("service", CALENDAR),
            ("limit", "+1"),
            ("include", "false"),
            ("cursor", "invalid"),
        ] {
            assert!(Search::read(&[(key.into(), value.into())], View::App).is_none());
        }
        for (key, value) in [
            ("provider", "-"),
            ("limit", "51"),
            ("run", "bad"),
            ("all", "yes"),
            ("userId", "other"),
        ] {
            assert!(Search::read(&[(key.into(), value.into())], View::Website).is_none());
        }
    }

    #[test]
    fn history_time_keeps_microseconds_only_in_the_cursor() {
        let time =
            NaiveDateTime::parse_from_str("2025-11-02T05:30:00.123456", "%Y-%m-%dT%H:%M:%S%.6f")
                .unwrap();
        let pair = (time, Uuid::nil());
        let params = [("cursor".into(), encode(pair))];
        assert_eq!(Search::read(&params, View::App).unwrap().after, Some(pair));
        assert_eq!(
            Search::read(&params, View::Website).unwrap().after,
            Some(pair)
        );
        assert_eq!(iso(time), "2025-11-02T05:30:00.123Z");
    }

    #[test]
    fn ranking_and_provider_phrases_follow_summary_order() {
        let summary = |value| serde_json::from_value::<Vec<Change>>(value).unwrap();
        let entries = summary(json!([
            {"kind":"ranking","updated":5,"added":1},
            {"kind":"playlist_song","added":1_000_000,"removed":1,"failed":1,"sendFailed":2}
        ]));
        assert_eq!(
            describe(&entries, "Spotify"),
            Some((
                Some("Top lists updated, 1,000,000 playlist songs added, 1 removed".into()),
                Some("1 playlist song couldn't be imported, 2 couldn't be sent to Spotify".into())
            ))
        );
        let entries = summary(json!([{"kind":"play","added":1},{"kind":"ranking","changed":1}]));
        assert_eq!(
            describe(&entries, "Spotify").unwrap().0.as_deref(),
            Some("1 play added, top lists updated")
        );
    }

    #[test]
    fn mobile_leaves_out_the_calendar_even_on_running_rows() {
        let at = |ms| DateTime::from_timestamp_millis(ms).unwrap();
        let mut row = Run {
            provider: CALENDAR.into(),
            id: Uuid::nil(),
            started: DateTime::UNIX_EPOCH.naive_utc(),
            finished: None,
            status: "running".into(),
            summary: Some(vec![]),
        };
        assert!(row.present(View::App, at(0)).is_none());
        let (live, _) = row.present(View::Website, at(900_000)).unwrap();
        assert_eq!(live["status"], "running");
        assert_eq!(live["providerName"], "Google Calendar");
        assert!(live.get("service").is_none());
        row.provider = "github".into();
        let (stale, _) = row.present(View::App, at(900_001)).unwrap();
        assert_eq!(stale["status"], "failed");
        assert_eq!(stale["name"], "GitHub");
        assert!(stale.get("provider").is_none());
        row.summary = Some(vec![]);
        row.status = "done".into();
        assert!(!row.present(View::Website, at(0)).unwrap().1);
    }

    #[test]
    fn a_summary_that_is_not_understood_is_left_out_whole() {
        let read = |value| serde_json::from_value::<Vec<Change>>(value).ok();
        let words = |value| describe(&read(value)?, "Hevy");
        for wrong in [
            json!({"kind":"play"}),
            json!([{"added":1}]),
            json!([{"kind":"play","added":null}]),
            json!([{"kind":"play","added":-1}]),
            json!([{"kind":"play","added":1.5}]),
            json!([{"kind":"play","added":"1"}]),
            json!([{"kind":"play","added":1_000_001}]),
            json!([{"kind":"play","added":1},{"kind":"play","removed":1}]),
            json!([{"kind":"play","added":1},{"kind":"song","added":1}]),
            json!([{"kind":"ranking","updated":1,"sent":0}]),
        ] {
            assert_eq!(words(wrong.clone()), None, "{wrong}");
        }
        assert_eq!(words(json!([])), Some((None, None)));
        // A field that nobody knows yet does not matter.
        let found = words(json!([{"kind":"play","added":0,"skipped":2}]));
        assert_eq!(found, Some((None, None)));
    }

    #[test]
    fn a_page_ends_after_the_last_item_that_it_shows() {
        let now = DateTime::from_timestamp(3600, 0).unwrap();
        let run = |n: u32, found: bool| Run {
            provider: "hevy".into(),
            id: Uuid::from_u128(n.into()),
            started: DateTime::UNIX_EPOCH.naive_utc() - Duration::minutes(n.into()),
            finished: None,
            status: if found { "failed" } else { "done" }.into(),
            summary: None,
        };
        let search = |limit: &str| [("limit".to_owned(), limit.to_owned())];
        let (two, view) = (search("2"), View::App);
        let new = || Page::new(&Search::read(&two, view).unwrap(), view);
        let next = |page: Page| page.answer(None)["nextCursor"].clone();
        let at = |run: &Run| json!(encode((run.started, run.id)));

        // The third one shows that there is another page, which begins after the second.
        let mut page = new();
        let runs = [run(1, true), run(2, true), run(3, true)];
        assert_eq!(page.add(&runs, now), Then::Done);
        assert_eq!(next(page), at(&runs[1]));
        // Quiet ones are skipped. If nobody looks further, it goes on after the last of them.
        let mut page = new();
        let quiet = [run(1, true), run(2, false), run(3, false)];
        assert_eq!(page.add(&quiet, now), Then::LookFurther);
        assert_eq!(page.seen, Some((quiet[2].started, quiet[2].id)));
        assert_eq!(page.add(&[run(4, true)], now), Then::Done);
        assert_eq!(page.items.len(), 2);
        assert_eq!(next(page), Value::Null);
        let mut page = new();
        page.add(&quiet, now);
        assert_eq!(next(page), at(&quiet[2]));
        // One that this version cannot show.
        let mut strange = run(1, true);
        strange.status = "other".into();
        assert_eq!(new().add(&[strange], now), Then::Unknown);
    }
}
