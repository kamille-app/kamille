use super::{cut, daily, fetch, get, id, letterboxd, num, text};
use crate::jobs::catalogue::{Catalogue, Error};
use chrono::NaiveDateTime;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

fn token() -> String {
    std::env::var("TMDB_API_READ_ACCESS_TOKEN")
        .unwrap_or_default()
        .trim()
        .to_owned()
}

fn movies(body: &Value, person: i32) -> Option<Value> {
    if id(&body["id"]) != Some(person) {
        return None;
    }
    let mut parts = BTreeMap::new();
    for (key, role) in [("crew", "director"), ("cast", "actor")] {
        for (index, item) in body[key].as_array()?.iter().enumerate() {
            if item["adult"] != false
                || item["video"] == true
                || (role == "director" && item["job"] != "Director")
            {
                continue;
            }
            let Some(tmdb) = id(&item["id"]) else {
                continue;
            };
            let actor = role == "actor";
            let position = if actor {
                num(&item["order"]).unwrap_or(index as i32)
            } else {
                index as i32
            };
            let entry = match parts.entry((tmdb, role)) {
                std::collections::btree_map::Entry::Occupied(slot) => slot.into_mut(),
                std::collections::btree_map::Entry::Vacant(slot) => {
                    if !item["media_type"].is_null() && item["media_type"] != "movie" {
                        continue;
                    }
                    let mut hits =
                        letterboxd::hits(&json!({"results":[item]}), Some("movie")).ok()?;
                    let Some(mut hit) = hits.pop() else { continue };
                    hit["idx"] = json!(position);
                    hit["role"] = json!(role);
                    hit["part"] = Value::Null;
                    slot.insert(hit)
                }
            };
            entry["idx"] = json!(position.min(num(&entry["idx"])?));
            if actor && let Some(label) = text(&item["character"], 200) {
                let prior = entry["part"].as_str().unwrap_or_default();
                if !prior.split(" / ").any(|v| v == label) {
                    entry["part"] = json!(if prior.is_empty() {
                        label
                    } else {
                        cut(&format!("{prior} / {label}"), 500)
                    });
                }
            }
        }
    }
    Some(Value::Array(parts.into_values().collect()))
}

impl Catalogue {
    async fn stamp(&self) -> Result<NaiveDateTime, Error> {
        Ok(
            sqlx::query_scalar("SELECT timezone('utc',clock_timestamp())")
                .fetch_one(&self.0)
                .await?,
        )
    }
    pub async fn screens(
        &self,
        query: &str,
        kind: Option<&str>,
        year: Option<i32>,
    ) -> Result<Vec<Value>, Error> {
        let stream = match kind {
            Some("movie") => "movie",
            Some("tv") => "tv",
            None => "multi",
            _ => return Err(Error::Missing),
        };
        let mut query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("query", query)
            .finish();
        if let Some(year) = year {
            match stream {
                "movie" => query.push_str(&format!("&year={year}")),
                "tv" => query.push_str(&format!("&first_air_date_year={year}")),
                _ => {}
            }
        }
        let stamp = self.stamp().await?;
        let (body, _, _) = get(
            &format!("search/{stream}?{query}&include_adult=false&language=en-US&page=1"),
            &token(),
        )
        .await?;
        let mut hits = letterboxd::hits(&body.ok_or(())?, kind)?;
        hits.truncate(20);
        sqlx::query("SELECT public.kamille_worker_screen_hits($1,$2)")
            .bind(json!(hits))
            .bind(stamp)
            .execute(&self.0)
            .await?;
        Ok(hits)
    }

    pub async fn title(
        &self,
        kind: &str,
        tmdb: i32,
        existing: Option<Uuid>,
    ) -> Result<Uuid, Error> {
        let stamp = self.stamp().await?;
        let ticket = json!({"kind":kind,"tmdb":tmdb,"id":existing});
        let (detail, status, _) = fetch(&ticket, &token()).await?;
        if matches!(status, "gone" | "excluded") {
            return Err(Error::Missing);
        }
        let data = detail.ok_or(())?;
        let id = sqlx::query_scalar::<_, Option<Uuid>>(
            "SELECT public.kamille_worker_screen_detail($1,$2,$3,$4)",
        )
        .bind(kind)
        .bind(tmdb)
        .bind(data)
        .bind(stamp)
        .fetch_one(&self.0)
        .await?
        .ok_or(())?;
        if existing.is_some_and(|prior| prior != id) {
            return Err(Error::Unavailable);
        }
        Ok(id)
    }

    pub async fn episodes(&self, title: Uuid, tmdb: i32, n: i32) -> Result<(), Error> {
        let stamp = self.stamp().await?;
        let (body, status, _) =
            get(&format!("tv/{tmdb}/season/{n}?language=en-US"), &token()).await?;
        if status == "gone" {
            return Err(Error::Missing);
        }
        let details = daily::parse_season(&body.ok_or(())?, n).ok_or(())?;
        let updated =
            sqlx::query_scalar::<_, bool>("SELECT public.kamille_worker_season($1,$2,$3,$4)")
                .bind(title)
                .bind(n)
                .bind(stamp)
                .bind(details)
                .fetch_one(&self.0)
                .await?;
        updated.then_some(()).ok_or(Error::Unavailable)
    }

    pub async fn person(&self, movie: Uuid, person: i32) -> Result<(), Error> {
        let claim = sqlx::query_scalar::<_, Option<NaiveDateTime>>(
            "SELECT public.kamille_worker_person($1,$2,NULL,NULL)",
        )
        .bind(movie)
        .bind(person)
        .fetch_one(&self.0)
        .await?;
        let Some(lease) = claim else { return Ok(()) };
        let (body, _, _) = get(
            &format!("person/{person}/movie_credits?language=en-US"),
            &token(),
        )
        .await?;
        let roles = movies(&body.ok_or(())?, person).ok_or(())?;
        sqlx::query("SELECT public.kamille_worker_person($1,$2,$3,$4)")
            .bind(movie)
            .bind(person)
            .bind(lease)
            .bind(roles)
            .execute(&self.0)
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roles_are_unique_and_exclude_video_and_unconfirmed_titles() {
        let body = json!({"id":1,"crew":[{"id":11,"title":"Film","adult":false,"job":"Director"}],
            "cast":[{"id":11,"title":"Film","adult":false,"character":"A"},
                {"id":11,"title":"Film","adult":false,"character":"B"},
                {"id":12,"title":"Clip","adult":false,"video":true},{"id":13,"title":"Unknown"}]});
        let roles = movies(&body, 1).unwrap();
        assert_eq!(roles.as_array().unwrap().len(), 2);
        assert_eq!(roles[0]["part"], "A / B");
        assert!(movies(&body, 2).is_none());
    }
}
