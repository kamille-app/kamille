//! The steps of a sync that read what is in the playlists, and tell the feed what was
//! added to the shared ones.
use super::{now, run::Run};
use crate::{
    core::{
        catalog::{Catalog, id, is_id, items, once},
        playlists::LIKED,
        spotify::{Error, Result, Spotify, text},
        sync::{Change, Entry, Info, Pass, Turn, fingerprint, owner, turn},
    },
    inbound::insights_on,
};
use serde::Deserialize;
use serde_json::{Value, json};

/// What the database did with a page.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Stored {
    /// It does not have the pages before this one, so the next run begins again.
    restart: bool,
    added: u64,
    removed: u64,
}

impl<S: Spotify> Run<'_, S> {
    fn entry(&self, c: &mut Catalog, row: &Value) -> Result<Entry> {
        Entry::of(c, row, |text| self.key.seal(text))
    }
    async fn page(&mut self, pid: &str, offset: usize) -> Result<Value> {
        let path = if pid == LIKED {
            format!("me/tracks?limit=50&offset={offset}")
        } else {
            format!(
                "playlists/{pid}/items?limit=100&offset={offset}&additional_types=track,episode"
            )
        };
        self.get(&path).await
    }
    async fn read_tracks(
        &mut self,
        pass: &mut Pass,
        pid: &str,
        snapshot: &str,
        share: bool,
    ) -> Result<()> {
        let liked = pid == LIKED;
        let mut snap = snapshot.to_owned();
        let mut offset = match pass.info.read(pid).staged(snapshot) {
            Some(offset) if !liked => offset,
            _ => 0,
        };
        let mut additions = vec![];
        let mut whole = offset == 0;
        let min = if liked { 0 } else { pass.reserve };
        let limit = if liked { 20000 } else { 10000 };
        while pass.pages > min && offset < limit {
            pass.pages -= 1;
            let page = self.page(pid, offset).await?;
            let mut c = Catalog::default();
            let rows = items(&page)?;
            let entries = rows
                .iter()
                .map(|row| self.entry(&mut c, row))
                .collect::<Result<Vec<_>>>()?;
            let end = offset + entries.len();
            let done = rows.is_empty() || text(&page["next"]).is_none() || end >= limit;
            let sealed = c.seal(|text| self.key.seal(text))?;
            pass.errors = 0;
            if share {
                for (row, e) in rows.iter().zip(&entries) {
                    if e.is_addition() && (liked || pass.info.added(row)) {
                        additions.push(e.clone())
                    }
                }
            }
            if liked && offset == 0 {
                snap = fingerprint(page["total"].as_u64().unwrap_or(end as u64), &entries);
                if share {
                    self.tell("feed",json!({"liked":pass.info.liked,"partial":true,"additions":additions,"snapshot":snap,"playlist":pid,"items":sealed})).await?;
                }
                if let Some(staged) = pass.info.read(pid).staged(&snap).filter(|n| *n > 0) {
                    offset = staged;
                    whole = false;
                    continue;
                }
                if pass.info.read(pid).complete(&snap) {
                    return Ok(());
                }
            }
            let stored: Stored = self.step("page",json!({"playlist":pid,"snapshot":snap,"offset":offset,"done":done,"items":sealed,"entries":entries})).await?;
            if stored.restart {
                break;
            }
            if done {
                pass.added += stored.added;
                pass.removed += stored.removed;
                if share && (whole || liked) {
                    self.tell("feed",json!({"liked":pass.info.liked,"feed":pass.info.feed,"user":pass.info.user,"public":!liked,"playlist":pid,"snapshot":snap,"additions":additions})).await?;
                    pass.info.share(pid, &snap);
                }
                return Ok(());
            }
            offset = end;
        }
        Ok(())
    }
    async fn attempt(&mut self, pass: &mut Pass, pid: &str, snap: &str, share: bool) -> Result<()> {
        match self.read_tracks(pass, pid, snap, share).await {
            Ok(()) => Ok(()),
            Err(Error::Denied(403) | Error::Missing) => {
                pass.errors = 0;
                if share {
                    pass.feed_complete = false
                }
                self.tell("refuse", json!({"playlist":pid,"snapshot":snap}))
                    .await?;
                pass.info.refuse(pid);
                Ok(())
            }
            Err(Error::Unavailable | Error::Denied(401)) => {
                self.tell("defer", json!({"playlist":pid,"snapshot":snap}))
                    .await?;
                if pid == LIKED {
                    self.progress.incomplete.insert("liked_song");
                } else {
                    self.progress.failed.insert(pid.to_owned());
                }
                pass.fail()
            }
            Err(e) => Err(e),
        }
    }
    /// Reads a playlist only for what the person added. This is for one that is read
    /// whole, but in parts or before it was shared.
    async fn feed_only(&mut self, pass: &mut Pass, pid: &str, snap: &str) -> Result<()> {
        let mut c = Catalog::default();
        let mut adds = vec![];
        let mut offset = 0;
        while pass.feed_pages > 0 && offset < 10000 {
            pass.feed_pages -= 1;
            let page = self.page(pid, offset).await?;
            let rows = items(&page)?;
            for row in rows {
                if !pass.info.added(row) {
                    continue;
                }
                let e = self.entry(&mut c, row)?;
                if e.is_addition() {
                    adds.push(e)
                }
            }
            if rows.is_empty() || text(&page["next"]).is_none() {
                let items = c.seal(|text| self.key.seal(text))?;
                self.tell("feed",json!({"items":items,"feed":pass.info.feed,"user":pass.info.user,"public":true,"playlist":pid,"snapshot":snap,"additions":adds})).await?;
                return Ok(());
            }
            offset += rows.len();
        }
        pass.feed_complete = false;
        Ok(())
    }
    /// `list` has the playlists if this run has read them already.
    pub(super) async fn playlists(&mut self, mut list: Option<Vec<Value>>) -> Result<()> {
        let mut info: Info = self.step("info", json!({"insights":insights_on()})).await?;
        let library = self.start.library();
        if list.is_none() && (info.needed || info.feed.is_some()) {
            let mut c = Catalog::default();
            list = Some(self.playlist_list(&mut c).await?);
            self.store(&c).await?;
        }
        let mut unknown = std::mem::take(&mut info.unknown);
        unknown.retain(|pid| is_id(pid));
        if info.user.is_none()
            && (info.feed.is_some() || insights_on() && (list.is_some() || !unknown.is_empty()))
        {
            let me = self.get("me").await?;
            info.user = Some(text(&me["id"]).ok_or(Error::Unavailable)?.to_owned());
        }
        let me = info.user.clone().unwrap_or_default();
        let mut pass = Pass::new(info, library);
        let mut owners = vec![];
        let mut watched_ids = vec![];
        let mut watched_list = vec![];
        let (mut list, seen) = match list {
            Some(list) => {
                let (list, seen) = once(list);
                let data = json!({"ids":seen,"feed":pass.info.feed,"user":me});
                self.tell("listed", data).await?;
                (list, seen)
            }
            None => Default::default(),
        };
        let snapshot = |row: &Value| text(&row["snapshot_id"]).unwrap_or_default().to_owned();
        list.sort_by_key(|row| {
            let read = pass.info.read(id(&row["id"]).unwrap());
            turn(read, &snapshot(row), self.manual, now())
        });
        let mut retrying = true;
        for row in &list {
            let pid = id(&row["id"]).unwrap();
            if insights_on() {
                owners.push(owner(&me, pid, row, |text| self.key.seal(text))?)
            }
            let share = pass.info.watched(row);
            let snap = snapshot(row);
            if share {
                watched_ids.push(pid.to_owned());
                watched_list.push((pid.to_owned(), snap.clone()))
            }
            let read = pass.info.read(pid);
            let turn = turn(read, &snap, self.manual, now());
            if turn == Turn::Wait && !read.refused() {
                let until = read.retry.unwrap_or(i64::MAX);
                self.progress.wait("playlist", until)
            }
            if turn == Turn::Failed && !retrying {
                continue;
            }
            if turn < Turn::UpToDate && pass.pages > pass.reserve {
                match self.attempt(&mut pass, pid, &snap, share).await {
                    // The liked songs and the feed still get their turn.
                    Err(Error::Stopped) if turn == Turn::Failed => {
                        retrying = false;
                        pass.errors = 0;
                    }
                    result => result?,
                }
            }
        }
        if pass.added + pass.removed > 0 {
            self.progress.changes.push(Change {
                kind: "playlist_song".into(),
                added: pass.added,
                removed: pass.removed,
                ..Change::default()
            })
        }
        if library {
            let read = pass.info.read(LIKED);
            let waits = read.waits(now());
            if let Some(until) = waits.filter(|_| !self.manual || read.refused()) {
                if !read.refused() {
                    self.progress.wait("liked_song", until)
                }
            } else {
                let share = pass.info.liked.is_some();
                self.attempt(&mut pass, LIKED, "", share).await?
            }
        }
        for (pid, snap) in watched_list {
            if pass.info.shared(&pid, &snap) {
                continue;
            }
            if pass.info.read(&pid).refused() || self.progress.failed.contains(&pid) {
                pass.feed_complete = false;
                continue;
            }
            match self.feed_only(&mut pass, &pid, &snap).await {
                Ok(()) => pass.errors = 0,
                Err(Error::Missing | Error::Denied(403)) => pass.feed_complete = false,
                Err(Error::Unavailable) => {
                    pass.feed_complete = false;
                    self.progress.failed.insert(pid);
                    pass.fail()?
                }
                Err(e) => return Err(e),
            }
        }
        if pass.feed_complete && pass.info.feed.is_some() {
            let data = json!({"watched":watched_ids,"feed":pass.info.feed,"at":pass.info.at});
            self.tell("checked", data).await?;
        }
        if insights_on() {
            for pid in unknown {
                if seen.contains(&pid) {
                    continue;
                }
                let row = match self
                    .get(&format!("playlists/{pid}?fields=id,name,images,owner"))
                    .await
                {
                    Ok(r) => r,
                    Err(Error::Missing | Error::Denied(403)) => Value::Null,
                    Err(Error::Stopped) => break,
                    Err(Error::Denied(_) | Error::Unavailable) => {
                        self.progress.incomplete.insert("music_insight");
                        break;
                    }
                    Err(e) => return Err(e),
                };
                owners.push(owner(&me, &pid, &row, |text| self.key.seal(text))?);
            }
            if !owners.is_empty() {
                self.tell("owners", json!({"owners":owners})).await?;
            }
        }
        Ok(())
    }
}
