//! What the SQL functions of the jobs answer. They answer JSON, and `outbound` turns it
//! into these types, all in this file.
//!
//! Most answers come after the change is saved. One that does not fit would then lose a
//! claimed job or leave a run open, so a field that may be `null` or missing has a default.
use super::spotify::text;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use uuid::Uuid;

/// For a field that can be `null`.
fn or_empty<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(
    data: D,
) -> std::result::Result<T, D::Error> {
    Ok(Option::deserialize(data)?.unwrap_or_default())
}

/// Somebody who comes back from Spotify with a code.
#[derive(Deserialize)]
pub(crate) struct Ticket {
    pub id: Uuid,
    #[serde(default, deserialize_with = "or_empty")]
    pub user: String,
    #[serde(default, deserialize_with = "or_empty")]
    pub operation: String,
    pub cipher: Option<String>,
    pub nonce: Option<String>,
}

/// A sync that a person asked for. Both are missing when another run is not over yet or
/// Spotify said to wait.
#[derive(Deserialize)]
pub(crate) struct Requested {
    pub account: Option<Uuid>,
    pub grant: Option<Start>,
}

/// A run that the database let begin.
#[derive(Deserialize)]
pub(crate) struct Start {
    pub run: Uuid,
    /// None when the connection has lost its tokens.
    pub credential: Option<Uuid>,
    #[serde(default, deserialize_with = "or_empty")]
    scopes: Vec<String>,
    /// JSON, because an older version may have written it. `Cursor` reads it.
    #[serde(default)]
    pub cursor: Value,
    /// Whether the lists are due too, not only the plays.
    #[serde(default, deserialize_with = "or_empty")]
    pub full: bool,
    /// Whether some plays still miss the playlist that they came from.
    #[serde(default, deserialize_with = "or_empty")]
    pub sources: bool,
}
impl Start {
    /// Whether the person let Kamille read the liked songs.
    pub(crate) fn library(&self) -> bool {
        self.scopes.iter().any(|scope| scope == "user-library-read")
    }
}

/// The tokens of a connection, encrypted.
#[derive(Deserialize)]
pub(crate) struct Tokens {
    pub access: Option<String>,
    pub iv: Option<String>,
    pub refresh: Option<String>,
    pub nonce: Option<String>,
    /// Whether the access token works for another minute.
    #[serde(default, deserialize_with = "or_empty")]
    pub fresh: bool,
}

/// What the database did with a page of a playlist.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Page {
    /// It does not have the pages before this one, so the next run begins again.
    pub restart: bool,
    pub added: u64,
    pub removed: u64,
}

/// How far the sync got with a playlist.
#[derive(Default, Deserialize)]
pub(crate) struct Read {
    /// The version that was read whole.
    pub snapshot: Option<String>,
    /// The version that is read in part, and how far.
    pub staged: Option<String>,
    pub offset: Option<u64>,
    /// Spotify does not hand it out.
    pub refused: Option<bool>,
    /// Not before this time, in milliseconds.
    pub retry: Option<i64>,
    /// Some of its details have expired.
    pub due: Option<bool>,
}
impl Read {
    pub(crate) fn refused(&self) -> bool {
        self.refused == Some(true)
    }
    /// The time to wait for, if it is still to come.
    pub(crate) fn waits(&self, now: i64) -> Option<i64> {
        self.retry.filter(|retry| *retry > now)
    }
    /// Whether this version is read whole and nothing of it is missing or expired.
    pub(crate) fn complete(&self, snapshot: &str) -> bool {
        self.snapshot.as_deref() == Some(snapshot)
            && self.due != Some(true)
            && self.staged.is_none()
            && self.retry.is_none()
    }
    /// Where to go on with this version.
    pub(crate) fn staged(&self, snapshot: &str) -> Option<usize> {
        let staged = self.staged.as_deref() == Some(snapshot);
        staged.then(|| self.offset.unwrap_or(0) as usize)
    }
}

/// What the database knows before the playlists are read.
#[derive(Deserialize)]
pub(crate) struct Info {
    /// Since when friends see what is added to playlists. Goes back as it came.
    pub feed: Option<String>,
    /// The same for the liked songs.
    pub liked: Option<String>,
    /// Who the person is for Spotify.
    pub user: Option<String>,
    pub at: String,
    #[serde(deserialize_with = "or_empty")]
    snapshots: BTreeMap<String, Option<String>>,
    #[serde(deserialize_with = "or_empty")]
    read: BTreeMap<String, Read>,
    /// Whether a playlist needs work although the lists are not due.
    pub needed: bool,
    /// Playlists that plays came from and that no list has.
    pub unknown: Vec<String>,
}
impl Info {
    pub(crate) fn read(&self, playlist: &str) -> &Read {
        const NEW: &Read = &Read {
            snapshot: None,
            staged: None,
            offset: None,
            refused: None,
            retry: None,
            due: None,
        };
        self.read.get(playlist).unwrap_or(NEW)
    }
    pub(crate) fn refuse(&mut self, playlist: &str) {
        self.read.entry(playlist.to_owned()).or_default().refused = Some(true);
    }
    /// Whether the feed has the additions of this version.
    pub(crate) fn shared(&self, playlist: &str, snapshot: &str) -> bool {
        let shared = self.snapshots.get(playlist);
        shared.is_some_and(|shared| shared.as_deref() == Some(snapshot))
    }
    pub(crate) fn share(&mut self, playlist: &str, snapshot: &str) {
        let snapshot = Some(snapshot.to_owned());
        self.snapshots.insert(playlist.to_owned(), snapshot);
    }
    /// Whether the person added this entry to the playlist.
    pub(crate) fn added(&self, row: &Value) -> bool {
        let by = text(&row["added_by"]["id"]);
        by.is_some() && by == self.user.as_deref()
    }
    /// Whether friends may see what the person adds to this playlist: only when the feed
    /// is on, and only for a public playlist of the person.
    pub(crate) fn watched(&self, playlist: &Value) -> bool {
        let owner = text(&playlist["owner"]["id"]);
        self.feed.is_some()
            && owner.is_some()
            && self.user.as_deref() == owner
            && playlist["public"] == true
            && text(&playlist["snapshot_id"]).is_some()
    }
}

/// How many entries of a kind a run changed, for the history of the connection.
#[derive(Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct Change {
    pub kind: String,
    #[serde(skip_serializing_if = "none")]
    pub added: u64,
    #[serde(skip_serializing_if = "none")]
    pub removed: u64,
    #[serde(skip_serializing_if = "none")]
    pub updated: u64,
    #[serde(skip_serializing_if = "none")]
    pub failed: u64,
}
fn none(count: &u64) -> bool {
    *count == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The run is saved before its answer is read, and stays open if that fails. So these
    /// fields may be missing or `null`, and the cursor may be anything. Without a `run`, or
    /// with another field of the wrong type, it still fails.
    #[test]
    fn a_run_starts_with_little() {
        let run = Uuid::from_u128(1);
        for start in [
            json!({"run":run}),
            json!({"run":run,"credential":null,"scopes":null,"cursor":null,"full":null,"sources":null}),
            json!({"run":run,"cursor":"from an older version"}),
        ] {
            let start: Start = serde_json::from_value(start).unwrap();
            assert_eq!(start.run, run);
            assert!(start.credential.is_none() && !start.library() && !start.full);
        }
        let none: Requested = serde_json::from_value(json!({})).unwrap();
        assert!(none.grant.is_none());
        let ticket = json!({"id":run,"user":null,"operation":null,"cipher":null,"nonce":null});
        assert_eq!(serde_json::from_value::<Ticket>(ticket).unwrap().id, run);
    }
}
