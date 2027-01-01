//! One sync of one account, from what the database gave it to what it stores at the end.
use super::{now, prune};
use crate::{
    core::{
        answers::{Start, Tokens},
        spotify::{Ask, Error, Grant, Result, Spotify, text},
        sync::{Cursor, Progress},
    },
    outbound::{
        tokens::{access, encrypt, refresh},
        worker,
    },
};
use kamille_platform::{
    integration_key::Key,
    jobs::tokens::{Saved, Saves},
};
use serde::de::{DeserializeOwned, IgnoredAny};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::time::Duration;
use tokio::time::Instant;
use uuid::Uuid;

pub(super) struct Run<'a, S> {
    spotify: &'a S,
    db: &'a PgPool,
    pub key: &'a Key,
    account: Uuid,
    pub start: Start,
    /// A person asked for it and waits.
    pub manual: bool,
    /// How long the cache keeps what it gets.
    pub days: i32,
    deadline: Option<Instant>,
    pause: Option<Instant>,
    access: Option<String>,
    saves: Saves,
    pub progress: Progress,
}
impl<'a, S: Spotify> Run<'a, S> {
    pub(super) fn new(
        db: &'a PgPool,
        spotify: &'a S,
        key: &'a Key,
        account: Uuid,
        mut start: Start,
        manual: bool,
    ) -> Self {
        let cursor = Cursor::of(start.cursor.take(), now());
        let saves = Saves::of(start.run);
        Self {
            spotify,
            db,
            key,
            account,
            start,
            manual,
            days: 30,
            deadline: None,
            pause: None,
            access: None,
            saves,
            progress: Progress::new(cursor),
        }
    }
    /// Tells the database something, for as long as this run is the current one.
    pub(super) async fn step<T: DeserializeOwned>(&self, op: &str, data: Value) -> Result<T> {
        worker::call(self.db, self.account, op, self.packet(data))
            .await?
            .ok_or(Error::Unavailable)
    }
    fn packet(&self, mut data: Value) -> Value {
        data["run"] = json!(self.start.run);
        data["credential"] = json!(self.start.credential);
        data["days"] = json!(self.days);
        data
    }
    /// The same when the answer does not matter.
    pub(super) async fn tell(&self, op: &str, data: Value) -> Result<()> {
        self.step::<IgnoredAny>(op, data).await.map(|_| ())
    }
    async fn token(&mut self, force: bool) -> Result<String> {
        let stored: Tokens = self.step("read", json!({})).await?;
        if self.start.credential.is_none() {
            return Err(Error::Grant);
        }
        if !force && stored.fresh {
            return access(self.key, &stored);
        }
        let token = refresh(self.key, &stored)?;
        let new = self.spotify.grant(Grant::Refresh(&token)).await?;
        let mut d = encrypt(self.key, &new, Some(&token))?;
        // Without an old one, whatever is there when the save finds nothing to replace is newer.
        let old = stored.iv.unwrap_or_default();
        d["old"] = json!(old);
        self.save(d, old).await?;
        Ok(text(&new["access_token"])
            .ok_or(Error::Unavailable)?
            .to_owned())
    }
    /// Saves renewed tokens, and waits for a busy database.
    async fn save(&mut self, tokens: Value, old: String) -> Result<()> {
        let new = text(&tokens["iv"]).ok_or(Error::Unavailable)?.to_owned();
        let (db, account, tokens) = (self.db.clone(), self.account, self.packet(tokens));
        let attempt = move |_| {
            worker::renew(
                db.clone(),
                account,
                tokens.clone(),
                old.clone(),
                new.clone(),
            )
        };
        match self.saves.save("Spotify", None, attempt).await? {
            Saved::Done => Ok(()),
            Saved::Newer | Saved::Lost => Err(Error::Unavailable),
        }
    }
    /// Asks Spotify for something. Once the time of the run counts, a scheduled one leaves
    /// room between two requests.
    pub(super) async fn get(&mut self, ask: Ask<'_>) -> Result<Value> {
        if let Some(deadline) = self.deadline {
            if let Some(until) = self.pause {
                tokio::time::sleep_until(until).await
            }
            if Instant::now() >= deadline {
                return Err(Error::Stopped);
            }
        }
        let result = self.fetch(ask).await;
        if self.deadline.is_some() && !self.manual {
            self.pause = Some(Instant::now() + Duration::from_millis(400))
        }
        result
    }
    async fn fetch(&mut self, ask: Ask<'_>) -> Result<Value> {
        let access = match self.access.take() {
            Some(access) => access,
            None => self.token(false).await?,
        };
        let access = self.access.insert(access);
        let v = self.spotify.get(access, ask).await;
        if v == Err(Error::Denied(401)) {
            let fresh = self.token(true).await?;
            let fresh = self.access.insert(fresh);
            self.spotify.get(fresh, ask).await
        } else {
            v
        }
    }
    fn full(&self) -> bool {
        self.manual || self.start.full
    }
    pub(super) async fn sync(&mut self) -> Result<()> {
        if self.manual {
            prune(self.db, "spotify", i64::MAX, 1).await?;
        }
        self.plays().await?;
        let playlists = if self.full() {
            Some(self.lists().await?)
        } else {
            None
        };
        self.refill().await?;
        self.limit();
        match self.playlists(playlists).await {
            Err(Error::Stopped) => Ok(()),
            x => x,
        }
    }
    /// From here on the run may stop at any request. The next one goes on.
    fn limit(&mut self) {
        let seconds = if self.manual { 15 } else { 75 };
        self.deadline = Some(Instant::now() + Duration::from_secs(seconds));
    }
    pub(super) async fn finish(mut self, out: Result<()>) -> Result<()> {
        let full = self.full();
        let report = self.progress.report(out, full, now());
        let report = self.packet(report);
        let op = if out.is_err() { "error" } else { "finish" };
        let ended = self.saves.close().await;
        worker::end(self.db, self.account, op, report, ended).await?;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs no database as long as the run has a token.
    struct Fake;
    impl Spotify for Fake {
        async fn grant(&self, _: Grant<'_>) -> Result<Value> {
            unreachable!()
        }
        async fn get(&self, access: &str, _: Ask<'_>) -> Result<Value> {
            tokio::time::sleep(Duration::from_millis(100)).await;
            Ok(json!(access))
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_scheduled_run_leaves_room_and_every_run_ends() {
        let db = PgPool::connect_lazy("postgres://127.0.0.1:1/none").unwrap();
        let key = Key::parse("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=").unwrap();
        // A request takes 100 ms, and a scheduled run waits 400 ms after each.
        for (manual, requests, seconds) in [(false, 150, 75), (true, 150, 15)] {
            let start = json!({"run":Uuid::nil(),"credential":null,"scopes":[],"cursor":{},
                "full":false,"sources":false});
            let start = serde_json::from_value(start).unwrap();
            let mut run = Run::new(&db, &Fake, &key, Uuid::nil(), start, manual);
            run.access = Some("token".into());
            let begin = Instant::now();
            // Before the limit nothing waits.
            for _ in 0..3 {
                assert_eq!(run.get(Ask::Me).await, Ok(json!("token")));
            }
            assert_eq!(begin.elapsed().as_millis() / 10, 30);
            run.limit();
            let begin = Instant::now();
            let mut count = 0;
            while run.get(Ask::Me).await.is_ok() {
                count += 1;
                if count == 1 {
                    // There is nothing to leave room after yet.
                    assert_eq!(begin.elapsed().as_millis() / 10, 10);
                }
            }
            assert_eq!(run.get(Ask::Me).await, Err(Error::Stopped));
            assert_eq!((count, begin.elapsed().as_secs()), (requests, seconds));
        }
    }
}
