use super::{
    catalog::{self, Catalog, id, image},
    *,
};
const LIKED: &str = "liked-songs";
fn fingerprint(total: u64, entries: &[Value]) -> String {
    let head = entries
        .iter()
        .take(50)
        .map(|x| {
            format!(
                "{}@{}@{}",
                text(&x["id"]).unwrap_or_default(),
                x["at"].as_i64().map(|x| x.to_string()).unwrap_or_default(),
                text(&x["kind"]).unwrap_or_default()
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("{total}:{head}")
}
fn entry(c: &mut Catalog, key: &Key, row: &Value) -> Result<Value> {
    let v = if row["item"].is_null() {
        &row["track"]
    } else {
        &row["item"]
    };
    let at = text(&row["added_at"])
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.timestamp_millis());
    let local = row["is_local"] == true || v["is_local"] == true;
    if !local && v["type"] == "track" && c.track(v).is_ok() {
        return Ok(json!({"at":at,"kind":"track","id":v["id"]}));
    }
    let Some(name) = text(&v["name"]) else {
        return Ok(json!({"at":at,"kind":"unavailable"}));
    };
    let mut details = json!({"name":name});
    let mut out = json!({"at":at,"kind":"unavailable"});
    if local {
        out["kind"] = json!("local");
        let artists = v["artists"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| text(&a["name"]))
            .collect::<Vec<_>>();
        if !artists.is_empty() {
            details["artists"] = json!(artists)
        }
        if let Some(album) = text(&v["album"]["name"]) {
            details["album"] = json!(album)
        }
    } else if v["type"] == "episode" && id(&v["id"]).is_some() {
        out["kind"] = json!("episode");
        out["id"] = v["id"].clone();
        if let Some(show) = text(&v["show"]["name"]) {
            details["show"] = json!(show)
        }
        if let Some(img) = image(v).or_else(|| image(&v["show"])) {
            details["image"] = json!(img)
        }
    }
    let (enc, iv) = key.seal(&details.to_string()).ok_or(Error::Unavailable)?;
    out["enc"] = json!(enc);
    out["iv"] = json!(iv);
    Ok(out)
}
fn owner(key: &Key, me: &str, pid: &str, v: &Value) -> Result<Value> {
    let o = text(&v["owner"]["id"]);
    let kind = match o {
        None => "unknown",
        Some(x) if x == me => "you",
        Some("spotify") => "spotify",
        _ => "other",
    };
    let mut out = json!({"id":pid,"owner":kind});
    if let Some(name) = v["name"].as_str() {
        let (enc,iv)=key.seal(&json!({"ownerId":o,"ownerName":v["owner"]["display_name"],"name":name,"image":image(v)}).to_string()).ok_or(Error::Unavailable)?;
        out["enc"] = json!(enc);
        out["iv"] = json!(iv);
    }
    Ok(out)
}
struct Pass {
    info: Value,
    pages: usize,
    reserve: usize,
    feed_pages: usize,
    added: u64,
    removed: u64,
    feed_complete: bool,
    errors: usize,
}
fn priority(read: &Value, snap: &str, manual: bool) -> usize {
    let waiting = read["retry"].as_i64().is_some_and(|n| n > now());
    if read["refused"] == true {
        return if waiting && read["snapshot"] == snap {
            6
        } else {
            4
        };
    }
    if waiting && !manual {
        return 6;
    }
    if read["staged"] == snap {
        return 0;
    }
    if read["snapshot"].is_null() {
        return 1;
    }
    if read["snapshot"] != snap {
        return 2;
    }
    if read["due"] == true {
        return 3;
    }
    5
}
fn watched(info: &Value, v: &Value) -> bool {
    !info["feed"].is_null()
        && text(&info["user"]).is_some()
        && v["public"] == true
        && info["user"] == v["owner"]["id"]
        && text(&v["snapshot_id"]).is_some()
}
impl Run<'_> {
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
        let read = &pass.info["read"][pid];
        let liked = pid == LIKED;
        let mut snap = snapshot.to_owned();
        let mut offset = if !liked && read["staged"] == snapshot {
            read["offset"].as_u64().unwrap_or(0) as usize
        } else {
            0
        };
        let mut additions = vec![];
        let mut whole = offset == 0;
        let min = if liked { 0 } else { pass.reserve };
        let limit = if liked { 20000 } else { 10000 };
        while pass.pages > min && offset < limit {
            pass.pages -= 1;
            let page = self.page(pid, offset).await?;
            let mut c = Catalog::default();
            let rows = catalog::items(&page)?;
            let entries = rows
                .iter()
                .map(|row| entry(&mut c, &self.api.key, row))
                .collect::<Result<Vec<_>>>()?;
            let end = offset + entries.len();
            let done = rows.is_empty() || text(&page["next"]).is_none() || end >= limit;
            pass.errors = 0;
            if share {
                for (row, e) in rows.iter().zip(&entries) {
                    if e["kind"] == "track"
                        && !e["at"].is_null()
                        && (liked || row["added_by"]["id"] == pass.info["user"])
                    {
                        additions.push(e.clone())
                    }
                }
            }
            if liked && offset == 0 {
                snap = fingerprint(page["total"].as_u64().unwrap_or(end as u64), &entries);
                if share {
                    self.step("feed",json!({"liked":pass.info["liked"],"partial":true,"additions":additions,"snapshot":snap,"playlist":pid,"items":c.seal(&self.api.key)?})).await?;
                }
                if read["staged"] == snap
                    && let Some(n) = read["offset"].as_u64().filter(|n| *n > 0)
                {
                    offset = n as usize;
                    whole = false;
                    continue;
                }
                if read["snapshot"] == snap
                    && read["due"] != true
                    && read["staged"].is_null()
                    && read["retry"].is_null()
                {
                    return Ok(());
                }
            }
            let rv=self.step("page",json!({"playlist":pid,"snapshot":snap,"offset":offset,"done":done,"items":c.seal(&self.api.key)?,"entries":entries})).await?;
            if rv["restart"] == true {
                break;
            }
            if done {
                pass.added += rv["added"].as_u64().unwrap_or_default();
                pass.removed += rv["removed"].as_u64().unwrap_or_default();
                if share && (whole || liked) {
                    self.step("feed",json!({"liked":pass.info["liked"],"feed":pass.info["feed"],"user":pass.info["user"],"public":!liked,"playlist":pid,"snapshot":snap,"additions":additions})).await?;
                    pass.info["snapshots"][pid] = json!(snap);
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
                self.step("refuse", json!({"playlist":pid,"snapshot":snap}))
                    .await?;
                pass.info["read"][pid]["refused"] = json!(true);
                Ok(())
            }
            Err(Error::Unavailable | Error::Denied(401)) => {
                pass.errors += 1;
                self.step("defer", json!({"playlist":pid,"snapshot":snap}))
                    .await?;
                if pid == LIKED {
                    self.incomplete.insert("liked_song".to_owned());
                } else {
                    self.failed.insert(pid.to_owned());
                }
                if pass.errors >= 3 {
                    return Err(Error::Stopped);
                }
                Ok(())
            }
            Err(e) => Err(e),
        }
    }
    async fn feed_only(&mut self, pass: &mut Pass, pid: &str, snap: &str) -> Result<()> {
        let mut c = Catalog::default();
        let mut adds = vec![];
        let mut offset = 0;
        while pass.feed_pages > 0 && offset < 10000 {
            pass.feed_pages -= 1;
            let page = self.page(pid, offset).await?;
            let rows = catalog::items(&page)?;
            for row in rows {
                if row["added_by"]["id"] != pass.info["user"] {
                    continue;
                }
                let e = entry(&mut c, &self.api.key, row)?;
                if e["kind"] == "track" && !e["at"].is_null() {
                    adds.push(e)
                }
            }
            if rows.is_empty() || text(&page["next"]).is_none() {
                self.step("feed",json!({"items":c.seal(&self.api.key)?,"feed":pass.info["feed"],"user":pass.info["user"],"public":true,"playlist":pid,"snapshot":snap,"additions":adds})).await?;
                return Ok(());
            }
            offset += rows.len();
        }
        pass.feed_complete = false;
        Ok(())
    }
    pub(super) async fn playlists(&mut self, mut list: Option<Vec<Value>>) -> Result<()> {
        let mut info = self.step("info", json!({"insights":insights()})).await?;
        let library = self.grant["scopes"]
            .as_array()
            .is_some_and(|items| items.iter().any(|x| x == "user-library-read"));
        if list.is_none() && (info["needed"] == true || !info["feed"].is_null()) {
            let mut c = Catalog::default();
            list = Some(self.playlist_list(&mut c).await?);
            self.step(
                "catalog",
                json!({"items":c.seal(&self.api.key)?,"cursor":self.cursor}),
            )
            .await?;
        }
        let unknown: Vec<String> = info["unknown"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| id(s).map(str::to_owned))
            .collect();
        if info["user"].is_null()
            && (!info["feed"].is_null() || insights() && (list.is_some() || !unknown.is_empty()))
        {
            let me = self.get("me").await?;
            info["user"] = json!(text(&me["id"]).ok_or(Error::Unavailable)?);
        }
        let mut pass = Pass {
            info,
            pages: 60,
            reserve: if library { 5 } else { 0 },
            feed_pages: 100,
            added: 0,
            removed: 0,
            feed_complete: true,
            errors: 0,
        };
        let mut seen = BTreeSet::new();
        let mut owners = vec![];
        let mut watched_ids = vec![];
        let me = text(&pass.info["user"]).unwrap_or_default().to_owned();
        let mut watched_list = vec![];
        if let Some(mut v) = list {
            v.retain(|row| seen.insert(id(&row["id"]).unwrap().to_owned()));
            self.step(
                "listed",
                json!({"ids":seen,"feed":pass.info["feed"],"user":me}),
            )
            .await?;
            v.sort_by_key(|p| {
                priority(
                    &pass.info["read"][id(&p["id"]).unwrap()],
                    text(&p["snapshot_id"]).unwrap_or_default(),
                    self.manual,
                )
            });
            for row in &v {
                let pid = id(&row["id"]).unwrap();
                if insights() {
                    owners.push(owner(&self.api.key, &me, pid, row)?)
                }
                let share = watched(&pass.info, row);
                let snap = text(&row["snapshot_id"]).unwrap_or_default();
                if share {
                    watched_ids.push(pid.to_owned());
                    watched_list.push((pid.to_owned(), snap.to_owned()))
                }
                let read = &pass.info["read"][pid];
                let rank = priority(read, snap, self.manual);
                if rank == 6 && read["refused"] != true {
                    self.wait.insert("playlist".into());
                    self.retry = self.retry.min(read["retry"].as_i64().unwrap_or(i64::MAX))
                }
                if rank < 5 && pass.pages > pass.reserve {
                    self.attempt(&mut pass, pid, snap, share).await?;
                }
            }
        }
        if pass.added + pass.removed > 0 {
            self.changes
                .push(json!({"kind":"playlist_song","added":pass.added,"removed":pass.removed}))
        }
        if library {
            let r = &pass.info["read"][LIKED];
            let share = !pass.info["liked"].is_null();
            if let Some(at) = r["retry"]
                .as_i64()
                .filter(|n| *n > now() && (!self.manual || r["refused"] == true))
            {
                if r["refused"] != true {
                    self.wait.insert("liked_song".into());
                    self.retry = self.retry.min(at)
                }
            } else {
                self.attempt(&mut pass, LIKED, "", share).await?
            }
        }
        for (pid, snap) in watched_list {
            if pass.info["snapshots"][&pid] == snap {
                continue;
            }
            if pass.info["read"][&pid]["refused"] == true || self.failed.contains(&pid) {
                pass.feed_complete = false;
                continue;
            }
            match self.feed_only(&mut pass, &pid, &snap).await {
                Ok(()) => pass.errors = 0,
                Err(Error::Missing | Error::Denied(403)) => pass.feed_complete = false,
                Err(Error::Unavailable) => {
                    pass.feed_complete = false;
                    self.failed.insert(pid);
                    pass.errors += 1;
                    if pass.errors >= 3 {
                        return Err(Error::Stopped);
                    }
                }
                Err(e) => return Err(e),
            }
        }
        if pass.feed_complete && !pass.info["feed"].is_null() {
            self.step(
                "checked",
                json!({"watched":watched_ids,"feed":pass.info["feed"],"at":pass.info["at"]}),
            )
            .await?;
        }
        if insights() {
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
                        self.incomplete.insert("music_insight".into());
                        break;
                    }
                    Err(e) => return Err(e),
                };
                owners.push(owner(&self.api.key, &me, &pid, &row)?);
            }
            if !owners.is_empty() {
                self.step("owners", json!({"owners":owners})).await?;
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_share_private_or_other_peoples_additions() {
        let info = json!({"user":"owner","feed":"then"});
        let mut p = json!({"owner":{"id":"owner"},"public":true,"snapshot_id":"A"});
        assert!(watched(&info, &p));
        assert!(!watched(&json!({"user":"owner"}), &p));
        p["public"] = json!(false);
        assert!(!watched(&info, &p));
        p["public"] = json!(true);
        p["owner"]["id"] = json!("other");
        assert!(!watched(&info, &p));
    }
    #[test]
    fn liked_snapshot_uses_position_identity() {
        assert_eq!(
            fingerprint(
                3,
                &[
                    json!({"kind":"track","id":"a","at":0}),
                    json!({"kind":"unavailable"})
                ]
            ),
            "3:a@0@track,@@unavailable"
        );
    }
}
