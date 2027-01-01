//! The steps of a sync that fill the lists: plays, the top songs and artists, the names
//! of the playlists, and details that are missing.
use super::{now, run::Run};
use crate::{
    core::{
        catalog::{Catalog, Plays, is_id},
        spotify::{Error, Result, Spotify},
        sync::Change,
        time::DAY,
    },
    inbound::insights_on,
};
use serde_json::{Value, json};

impl<S: Spotify> Run<'_, S> {
    pub(super) async fn plays(&mut self) -> Result<()> {
        let latest = self.progress.cursor.after();
        // While the place of some plays is missing, known plays are read again for it.
        let known = if insights_on() && self.start.sources {
            0
        } else {
            latest
        };
        let mut after = (now() - i64::from(self.days) * DAY).max(known);
        let mut plays = Plays::new(after, latest);
        for _ in 0..20 {
            let page = self
                .get(&format!("me/player/recently-played?limit=50&after={after}"))
                .await?;
            let Some(next) = plays.add(&page, after, now())? else {
                break;
            };
            after = next;
        }
        let mut cursor = self.progress.cursor.clone();
        cursor.set_after(plays.latest);
        let rows = plays.rows();
        let items = plays.catalog.seal(|text| self.key.seal(text))?;
        let data = json!({"insights":insights_on(),"plays":rows,"items":items,"cursor":cursor});
        let added: u64 = self.step("plays", data).await?;
        self.progress.cursor = cursor;
        self.progress.changes.push(Change {
            kind: "play".into(),
            added,
            ..Change::default()
        });
        self.progress.skipped = (rows.len() as u64).saturating_sub(added);
        Ok(())
    }
    pub(super) async fn playlist_list(&mut self, c: &mut Catalog) -> Result<Vec<Value>> {
        let mut found = vec![];
        for offset in (0..=100_000).step_by(50) {
            let page = self
                .get(&format!("me/playlists?limit=50&offset={offset}"))
                .await?;
            if !c.playlists(&page, offset, &mut found)? {
                return Ok(found);
            }
        }
        Err(Error::Unavailable)
    }
    /// Reads every list again. Returns the playlists.
    pub(super) async fn lists(&mut self) -> Result<Vec<Value>> {
        let mut c = Catalog::default();
        for range in ["short_term", "medium_term", "long_term"] {
            for k in ["track", "artist"] {
                let page = self
                    .get(&format!("me/top/{k}s?limit=50&time_range={range}"))
                    .await?;
                c.top(k, range, &page)?;
            }
        }
        let list = self.playlist_list(&mut c).await?;
        let items = c.seal(|text| self.key.seal(text))?;
        let data = json!({"items":items,"entries":c.places()});
        let changes: Vec<Change> = self.step("lists", data).await?;
        self.progress.changes.extend(changes);
        Ok(list)
    }
    /// Stores details, and where the next run goes on.
    pub(super) async fn store(&self, c: &Catalog) -> Result<()> {
        let items = c.seal(|text| self.key.seal(text))?;
        let data = json!({"items":items,"cursor":self.progress.cursor});
        self.tell("catalog", data).await
    }
    /// Asks for the details of songs that lost them or never had any.
    pub(super) async fn refill(&mut self) -> Result<()> {
        let skip = json!({"skip":self.progress.cursor.unavailable()});
        let missing: Vec<String> = self.step("missing", skip).await?;
        let ids: Vec<_> = missing.iter().filter(|id| is_id(id)).collect();
        for chunk in ids.chunks(50) {
            let asked = chunk.iter().map(|id| id.as_str()).collect::<Vec<_>>();
            let page = match self.get(&format!("tracks?ids={}", asked.join(","))).await {
                Err(Error::Missing | Error::Denied(403)) => break,
                v => v?,
            };
            let mut c = Catalog::default();
            for v in page["tracks"].as_array().ok_or(Error::Unavailable)? {
                if !v["id"].is_null() {
                    c.track(v)?
                }
            }
            let unknown = asked.into_iter().filter(|id| !c.has_track(id));
            self.progress.cursor.add_unavailable(unknown, now());
            self.store(&c).await?;
        }
        Ok(())
    }
}
