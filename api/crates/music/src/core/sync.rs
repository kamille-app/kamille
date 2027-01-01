//! What a sync decides: which playlists to read and share, and what it tells the
//! database at the end.
use super::{
    answers::{Change, Info, Read},
    catalog::{Catalog, id, image, time},
    spotify::{Error, Result, text},
    time::DAY,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// In which order playlists are read, from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Turn {
    GoOn,
    New,
    Changed,
    Expired,
    /// Refused before, but not lately or not in this version.
    AskAgain,
    /// The last read failed. The database may have this version from that read, but not
    /// what is in it. It comes last, because three failures in a row are the end.
    Failed,
    UpToDate,
    Wait,
}
pub(crate) fn turn(read: &Read, snapshot: &str, manual: bool, now: i64) -> Turn {
    let waits = read.waits(now).is_some();
    let same = read.snapshot.as_deref() == Some(snapshot);
    if read.refused() {
        return if waits && same {
            Turn::Wait
        } else {
            Turn::AskAgain
        };
    }
    if waits && !manual {
        return Turn::Wait;
    }
    if read.staged(snapshot).is_some() {
        Turn::GoOn
    } else if read.snapshot.is_none() {
        Turn::New
    } else if !same {
        Turn::Changed
    } else if read.retry.is_some() {
        // A read that works removes the time.
        Turn::Failed
    } else if read.due == Some(true) {
        Turn::Expired
    } else {
        Turn::UpToDate
    }
}

/// One entry of a playlist, as the database takes it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct Entry {
    at: Option<i64>,
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    enc: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    iv: Option<String>,
}
impl Entry {
    /// Reads a row of a playlist. The details of a song go to the catalog. Those of
    /// anything else stay in the entry, encrypted by `seal`.
    pub(crate) fn of(
        c: &mut Catalog,
        row: &Value,
        seal: impl Fn(&str) -> Option<(String, String)>,
    ) -> Result<Self> {
        let v = if row["item"].is_null() {
            &row["track"]
        } else {
            &row["item"]
        };
        let mut out = Self {
            at: time(&row["added_at"]),
            kind: "unavailable",
            id: None,
            enc: None,
            iv: None,
        };
        let local = row["is_local"] == true || v["is_local"] == true;
        if !local && v["type"] == "track" && c.track(v).is_ok() {
            out.kind = "track";
            out.id = id(&v["id"]).map(str::to_owned);
            return Ok(out);
        }
        let Some(name) = text(&v["name"]) else {
            return Ok(out);
        };
        let mut details = json!({"name":name});
        if local {
            out.kind = "local";
            let artists = v["artists"].as_array().into_iter().flatten();
            let artists: Vec<_> = artists.filter_map(|a| text(&a["name"])).collect();
            if !artists.is_empty() {
                details["artists"] = json!(artists)
            }
            if let Some(album) = text(&v["album"]["name"]) {
                details["album"] = json!(album)
            }
        } else if v["type"] == "episode"
            && let Some(episode) = id(&v["id"])
        {
            out.kind = "episode";
            out.id = Some(episode.to_owned());
            if let Some(show) = text(&v["show"]["name"]) {
                details["show"] = json!(show)
            }
            if let Some(img) = image(v).or_else(|| image(&v["show"])) {
                details["image"] = json!(img)
            }
        }
        let (enc, iv) = seal(&details.to_string()).ok_or(Error::Unavailable)?;
        (out.enc, out.iv) = (Some(enc), Some(iv));
        Ok(out)
    }
    /// Whether the feed can show it. A song without a time has no place there.
    pub(crate) fn is_addition(&self) -> bool {
        self.kind == "track" && self.at.is_some()
    }
}
/// Liked songs have no version at Spotify. Their number and the newest ones make one.
pub(crate) fn fingerprint(total: u64, entries: &[Entry]) -> String {
    let head: Vec<_> = entries
        .iter()
        .take(50)
        .map(|x| {
            format!(
                "{}@{}@{}",
                x.id.as_deref().unwrap_or_default(),
                x.at.map(|at| at.to_string()).unwrap_or_default(),
                x.kind
            )
        })
        .collect();
    format!("{total}:{}", head.join(","))
}

/// Whose playlist it is, as the database takes it. `me` is the person for Spotify.
pub(crate) fn owner(
    me: &str,
    playlist: &str,
    v: &Value,
    seal: impl Fn(&str) -> Option<(String, String)>,
) -> Result<Value> {
    let owner = text(&v["owner"]["id"]);
    let kind = match owner {
        None => "unknown",
        Some(x) if x == me => "you",
        Some("spotify") => "spotify",
        _ => "other",
    };
    let mut out = json!({"id":playlist,"owner":kind});
    if let Some(name) = v["name"].as_str() {
        let details = json!({"ownerId":owner,"ownerName":v["owner"]["display_name"],"name":name,"image":image(v)});
        let (enc, iv) = seal(&details.to_string()).ok_or(Error::Unavailable)?;
        out["enc"] = json!(enc);
        out["iv"] = json!(iv);
    }
    Ok(out)
}

/// Where the next run goes on. It comes from the database as an earlier version may have
/// left it, so what cannot be read counts as missing.
#[derive(Clone, Serialize)]
pub(crate) struct Cursor(Value);
impl Cursor {
    pub(crate) fn of(mut stored: Value, now: i64) -> Self {
        if !stored.is_object() {
            stored = json!({})
        }
        if let Some(songs) = stored["unavailable"].as_array_mut() {
            songs.retain(|song| song["checkedAt"].as_i64().is_some_and(|at| at > now - DAY))
        }
        Self(stored)
    }
    /// The newest play that is known, in milliseconds.
    pub(crate) fn after(&self) -> i64 {
        self.0["after"].as_i64().unwrap_or(0)
    }
    pub(crate) fn set_after(&mut self, at: i64) {
        self.0["after"] = json!(at);
    }
    /// Songs that Spotify had no details for within the last day.
    pub(crate) fn unavailable(&self) -> Vec<&str> {
        let songs = self.0["unavailable"].as_array().into_iter().flatten();
        songs.filter_map(|song| id(&song["id"])).collect()
    }
    pub(crate) fn add_unavailable<'a>(&mut self, ids: impl Iterator<Item = &'a str>, now: i64) {
        let mut songs = match self.0["unavailable"].take() {
            Value::Array(songs) => songs,
            _ => vec![],
        };
        songs.extend(ids.map(|id| json!({"id":id,"checkedAt":now})));
        songs.drain(..songs.len().saturating_sub(1000));
        self.0["unavailable"] = json!(songs);
    }
}

/// What a run has done so far.
pub(crate) struct Progress {
    pub cursor: Cursor,
    pub changes: Vec<Change>,
    /// Songs that came into playlists and left them. It counts at once, because too many
    /// requests or the end of the time can stop the run at any playlist.
    pub songs: Change,
    /// Plays that were known already.
    pub skipped: u64,
    /// Playlists that could not be read.
    pub failed: BTreeSet<String>,
    /// Other parts that could not be read.
    pub incomplete: BTreeSet<&'static str>,
    waiting: BTreeSet<&'static str>,
    retry: i64,
}
impl Progress {
    pub(crate) fn new(cursor: Cursor) -> Self {
        Self {
            cursor,
            changes: vec![],
            songs: Change {
                kind: "playlist_song".into(),
                ..Change::default()
            },
            skipped: 0,
            failed: BTreeSet::new(),
            incomplete: BTreeSet::new(),
            waiting: BTreeSet::new(),
            retry: i64::MAX,
        }
    }
    /// A part of the sync has to wait until this time.
    pub(crate) fn wait(&mut self, what: &'static str, until: i64) {
        self.waiting.insert(what);
        self.retry = self.retry.min(until);
    }
    /// What the database stores at the end of the run.
    pub(crate) fn report(&mut self, out: Result<()>, full: bool, now: i64) -> Value {
        let mut wait = None;
        let code = match out {
            Err(Error::Grant) => "grant",
            Err(Error::Denied(_)) => "denied",
            Err(Error::Rate(seconds) | Error::Quota(seconds)) => {
                let until = now + 1000 * seconds;
                self.cursor.0["retryAt"] = json!(until);
                wait = Some(("Spotify", until));
                "rate"
            }
            Err(_) => "error",
            Ok(()) => "ok",
        };
        self.changes.push(std::mem::take(&mut self.songs));
        if !self.failed.is_empty() {
            let failed = self.failed.len() as u64;
            if let Some(change) = self.changes.iter_mut().find(|v| v.kind == "playlist") {
                change.failed = failed
            } else {
                self.changes.push(Change {
                    kind: "playlist".into(),
                    failed,
                    ..Change::default()
                })
            }
        }
        let (mut inserted, mut updated, mut changed) = (0, 0, 0);
        for change in &self.changes {
            let count = change.added + change.removed + change.updated;
            changed += count;
            match change.kind.as_str() {
                "play" => inserted = count,
                // The playlist itself counts already.
                "playlist_song" => {}
                _ => updated += count,
            }
        }
        self.changes
            .retain(|v| v.added + v.removed + v.updated + v.failed > 0);
        let mut summary = json!({"v":1,"changes":self.changes});
        if !self.waiting.is_empty() {
            summary["waiting"] = json!(self.waiting);
            wait = wait.or(Some(("Spotify playlist updates", self.retry)));
        }
        // The connection shows it with the time.
        if let Some((what, at)) = wait {
            self.cursor.0["waiting"] = json!({"what":what,"at":at})
        }
        if !self.incomplete.is_empty() {
            summary["incomplete"] = json!(self.incomplete)
        }
        json!({"code":code,"cursor":self.cursor,"full":full,
            "stats":{"inserted":inserted,"updated":updated,"skipped":self.skipped},
            "summary":summary,"changed":changed,"failed":self.failed.len()+self.incomplete.len()})
    }
}

/// What is left to spend on playlists in this run.
pub(crate) struct Pass {
    pub info: Info,
    pub pages: usize,
    /// Pages that are kept for the liked songs.
    pub reserve: usize,
    pub feed_pages: usize,
    /// Whether the feed has the additions of every shared playlist.
    pub feed_complete: bool,
    /// Failures in a row.
    pub errors: usize,
}
impl Pass {
    pub(crate) fn new(info: Info, library: bool) -> Self {
        Self {
            info,
            pages: 60,
            reserve: if library { 5 } else { 0 },
            feed_pages: 100,
            feed_complete: true,
            errors: 0,
        }
    }
    /// Counts a failure. After three in a row the rest waits for the next run.
    pub(crate) fn fail(&mut self) -> Result<()> {
        self.errors += 1;
        if self.errors >= 3 {
            return Err(Error::Stopped);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seal(text: &str) -> Option<(String, String)> {
        Some((text.into(), "iv".into()))
    }
    fn entry(row: Value) -> Entry {
        Entry::of(&mut Catalog::default(), &row, seal).unwrap()
    }
    fn info(changes: Value) -> Info {
        let mut all = json!({"feed":"then","liked":null,"user":"owner","at":"now","snapshots":null,
            "read":null,"needed":false,"unknown":[]});
        let changes = changes.as_object().unwrap().clone();
        all.as_object_mut().unwrap().extend(changes);
        serde_json::from_value(all).unwrap()
    }

    #[test]
    fn never_share_private_or_other_peoples_additions() {
        let mut p = json!({"owner":{"id":"owner"},"public":true,"snapshot_id":"A"});
        assert!(info(json!({})).watched(&p));
        assert!(!info(json!({"feed":null})).watched(&p));
        assert!(!info(json!({"user":null})).watched(&p));
        p["public"] = json!(false);
        assert!(!info(json!({})).watched(&p));
        p["public"] = json!(true);
        p["owner"]["id"] = json!("other");
        assert!(!info(json!({})).watched(&p));
        for nobody in [json!(""), Value::Null] {
            p["owner"]["id"] = nobody.clone();
            assert!(!info(json!({"user":nobody})).watched(&p));
        }
    }

    #[test]
    fn liked_snapshot_uses_position_identity() {
        let song = json!({"added_at":"1970-01-01T00:00:00Z","track":{"id":"a","type":"track",
            "name":"A","album":{"id":"b","name":"B"},"artists":[]}});
        let entries = [entry(song), entry(json!({"track":null}))];
        assert_eq!(fingerprint(3, &entries), "3:a@0@track,@@unavailable");
    }

    #[test]
    fn what_is_no_song_keeps_its_details() {
        let file = json!({"is_local":true,"added_at":"1970-01-01T00:00:01Z","track":{"type":"track",
            "name":"File","artists":[{"name":""},{"name":"Me"}],"album":{"name":""}}});
        let found = entry(file);
        assert!(!found.is_addition());
        assert_eq!(
            json!(found),
            json!({"at":1000,"kind":"local","enc":r#"{"artists":["Me"],"name":"File"}"#,"iv":"iv"})
        );
        let episode = json!({"item":{"type":"episode","id":"E","name":"Talk","show":
            {"name":"Show","images":[{"url":"https://show"}]}}});
        let details = r#"{"image":"https://show","name":"Talk","show":"Show"}"#;
        assert_eq!(
            json!(entry(episode)),
            json!({"at":null,"kind":"episode","id":"E","enc":details,"iv":"iv"})
        );
        // A song that Spotify describes only in part cannot be shown as one.
        let half = json!({"item":{"type":"track","id":"H","name":"Half","artists":[]}});
        assert_eq!(
            json!(entry(half)),
            json!({"at":null,"kind":"unavailable","enc":r#"{"name":"Half"}"#,"iv":"iv"})
        );
    }

    #[test]
    fn unfinished_playlists_come_first_and_refused_ones_last() {
        let read = |changes| serde_json::from_value::<Read>(changes).unwrap();
        for (known, later, by_hand) in [
            (json!({}), Turn::New, Turn::New),
            (json!({"staged":"A","offset":5}), Turn::GoOn, Turn::GoOn),
            (
                json!({"snapshot":"old","staged":"B"}),
                Turn::Changed,
                Turn::Changed,
            ),
            (
                json!({"snapshot":"A","due":true}),
                Turn::Expired,
                Turn::Expired,
            ),
            (
                json!({"snapshot":"A","due":null}),
                Turn::UpToDate,
                Turn::UpToDate,
            ),
            (
                json!({"snapshot":"A","retry":10}),
                Turn::Failed,
                Turn::Failed,
            ),
            // Only a person who asks may go before the time to wait for.
            (json!({"snapshot":"A","retry":11}), Turn::Wait, Turn::Failed),
            (
                json!({"snapshot":"old","retry":11}),
                Turn::Wait,
                Turn::Changed,
            ),
            (
                json!({"snapshot":"A","refused":true,"retry":11}),
                Turn::Wait,
                Turn::Wait,
            ),
            (
                json!({"snapshot":"A","refused":true,"retry":10}),
                Turn::AskAgain,
                Turn::AskAgain,
            ),
            (
                json!({"snapshot":"old","refused":true,"retry":11}),
                Turn::AskAgain,
                Turn::AskAgain,
            ),
        ] {
            let known = read(known);
            assert_eq!(turn(&known, "A", false, 10), later);
            assert_eq!(turn(&known, "A", true, 10), by_hand);
        }
        assert!(Turn::GoOn < Turn::New && Turn::Expired < Turn::Failed);
    }

    #[test]
    fn the_report_counts_what_changed_and_leaves_out_zeros() {
        let mut run = Progress::new(Cursor::of(Value::Null, 0));
        let change = |kind: &str, added, removed| Change {
            kind: kind.into(),
            added,
            removed,
            ..Change::default()
        };
        run.changes = vec![
            change("play", 3, 0),
            change("ranking", 0, 0),
            change("playlist", 1, 1),
        ];
        run.songs.added = 7;
        run.failed.insert("A".into());
        run.incomplete.insert("liked_song");
        run.wait("playlist", 900);
        run.wait("liked_song", 800);
        assert_eq!(
            run.report(Ok(()), true, 100),
            json!({"code":"ok","full":true,"changed":12,"failed":2,
                "cursor":{"unavailable":null,"waiting":{"what":"Spotify playlist updates","at":800}},
                "stats":{"inserted":3,"updated":2,"skipped":0},
                "summary":{"v":1,"waiting":["liked_song","playlist"],"incomplete":["liked_song"],"changes":[
                    {"kind":"play","added":3},{"kind":"playlist","added":1,"removed":1,"failed":1},
                    {"kind":"playlist_song","added":7}]}})
        );
        let mut run = Progress::new(Cursor::of(json!({"after":5}), 0));
        run.failed.insert("A".into());
        let report = run.report(Err(Error::Rate(2)), false, 100);
        assert_eq!(report["code"], "rate");
        assert_eq!(report["cursor"]["retryAt"], 2100);
        assert_eq!(
            report["cursor"]["waiting"],
            json!({"what":"Spotify","at":2100})
        );
        assert_eq!(
            report["summary"]["changes"],
            json!([{"kind":"playlist","failed":1}])
        );
        assert_eq!(report["changed"], 0);
    }

    #[test]
    fn songs_without_details_are_asked_again_after_a_day() {
        let old = json!({"after":7,"unavailable":[{"id":"Old","checkedAt":0},{"id":"New","checkedAt":1}]});
        let mut cursor = Cursor::of(old, DAY);
        assert_eq!(cursor.unavailable(), ["New"]);
        cursor.add_unavailable(["A", "B"].into_iter(), DAY);
        assert_eq!(cursor.unavailable(), ["New", "A", "B"]);
        cursor.add_unavailable(std::iter::repeat_n("C", 999), DAY);
        assert_eq!(cursor.unavailable()[..2], ["B", "C"]);
        assert_eq!(cursor.after(), 7);
        assert_eq!(Cursor::of(json!("odd"), DAY).after(), 0);
    }
}
