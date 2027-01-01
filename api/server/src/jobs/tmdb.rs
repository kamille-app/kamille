//! Bounded one-request catalogue turns. Discovery excludes entries without
//! positive confirmation that they are eligible. Renewals keep diary identity.
pub(super) mod daily;
pub mod interactive;

// imports
pub(super) mod letterboxd;

use chrono::{Datelike, NaiveDate};
use kamille_platform::{catalogue, outside, settings::Tmdb};
use reqwest::{Client, RequestBuilder};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::{BTreeMap, HashSet},
    time::Duration,
};

fn cut(s: &str, limit: usize) -> String {
    let mut len = 0;
    s.chars()
        .take_while(|c| {
            len += c.len_utf16();
            len <= limit
        })
        .collect()
}
fn text(v: &Value, limit: usize) -> Option<String> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| cut(s, limit))
}
fn num(v: &Value) -> Option<i32> {
    i32::try_from(kamille_shared::json::integer(v)?)
        .ok()
        .filter(|n| *n >= 0)
}
fn id(v: &Value) -> Option<i32> {
    num(v).filter(|n| *n > 0)
}
fn path(v: &Value) -> Option<String> {
    text(v, 300).filter(|s| s.starts_with('/'))
}
fn rows(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn date(v: &Value) -> Option<NaiveDate> {
    let raw = v.as_str()?;
    let d = NaiveDate::parse_from_str(raw, "%Y-%m-%d").ok()?;
    (raw.len() == 10 && d.year() >= 100 && d.to_string() == raw).then_some(d)
}
/// The films and shows on a page of a search.
fn hits(body: &Value, kind: Option<&str>) -> Result<Vec<Value>, ()> {
    let mut seen = HashSet::new();
    Ok(body["results"].as_array().ok_or(())?.iter().take(40).filter_map(|r|{
        let ty=kind.or(r["media_type"].as_str())?;
        if !matches!(ty,"movie"|"tv")||r["adult"]==true||(!r["media_type"].is_null()&&r["media_type"]!=ty){return None}
        let tmdb=id(&r["id"])?;
        let (name,original,released)=if ty=="tv"{("name","original_name","first_air_date")}else{("title","original_title","release_date")};
        let title=text(&r[name],500)?;
        let day=date(&r[released]).filter(|d|d.year()<=3000);
        if !seen.insert((ty,tmdb)){return None}
        Some(json!({"kind":ty,"title":title,"original":text(&r[original],500),"year":day.map(|d|d.year()),"date":day,
                "tmdb":tmdb,"overview":text(&r["overview"],4000),"language":text(&r["original_language"],20),
                "poster":path(&r["poster_path"]),"backdrop":path(&r["backdrop_path"])}))
    }).collect())
}
fn imdb(v: &Value) -> Option<String> {
    text(v, 20).filter(|s| {
        s.strip_prefix("tt")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}
fn parts(credits: &Value) -> Option<Vec<Value>> {
    let mut people = BTreeMap::<_, Value>::new();
    for (field, role) in [("crew", "director"), ("cast", "actor")] {
        for (index, p) in credits[field].as_array()?.iter().enumerate() {
            let actor = role == "actor";
            if p["adult"] == true || (!actor && p["job"] != "Director") {
                continue;
            }
            let (Some(person), Some(name)) = (id(&p["id"]), text(&p["name"], 200)) else {
                continue;
            };
            let position = if actor {
                num(&p["order"]).unwrap_or(index as i32)
            } else {
                index as i32
            };
            let row = people.entry((person, role)).or_insert_with(
                || json!({"id":person,"name":name,"role":role,"idx":position,"part":null}),
            );
            row["idx"] = json!(position.min(num(&row["idx"]).unwrap_or(position)));
            if actor && let Some(label) = text(&p["character"], 200) {
                let prior = row["part"].as_str().unwrap_or_default();
                if !prior.split(" / ").any(|s| s == label) {
                    row["part"] = json!(if prior.is_empty() {
                        label
                    } else {
                        cut(&format!("{prior} / {label}"), 500)
                    });
                }
            }
        }
    }
    Some(people.into_values().collect())
}

fn detail(ticket: &Value, b: &Value) -> Option<Value> {
    if b["id"] != ticket["tmdb"]
        || (ticket["id"].is_null() && (b["adult"] != false || b["video"] == true))
    {
        return None;
    }
    let tv = ticket["kind"] == "tv";
    let title = text(&b[if tv { "name" } else { "title" }], 500)?;
    let release = date(&b[if tv { "first_air_date" } else { "release_date" }]);
    let directors = if tv {
        &b["created_by"]
    } else {
        &b["credits"]["crew"]
    };
    let credits = rows(directors)
        .iter()
        .filter(|p| tv || p["job"] == "Director")
        .filter_map(|p| Some(json!({"id":id(&p["id"]),"name":text(&p["name"],200)?})))
        .take(20)
        .collect::<Vec<_>>();
    let mut cast=rows(&b["credits"]["cast"]).iter().filter_map(|p|{
        Some((kamille_shared::json::integer(&p["order"]).unwrap_or(i64::MAX),
            json!({"name":text(&p["name"],200)?,"character":text(&p["character"],200).unwrap_or_default()})))
    }).collect::<Vec<_>>();
    cast.sort_by_key(|(order, _)| *order);
    let mut seasons = BTreeMap::new();
    if tv {
        for s in rows(&b["seasons"]) {
            if let Some(n) = num(&s["season_number"]) {
                seasons.insert(n,json!({"season_number":n,"name":text(&s["name"],200),"air_date":date(&s["air_date"]),
                    "episode_count":num(&s["episode_count"]),"tmdb_id":id(&s["id"]),"poster_path":path(&s["poster_path"])}));
            }
        }
    }
    let genres = rows(&b["genres"])
        .iter()
        .filter_map(|g| Some(json!({"id":id(&g["id"])?,"name":text(&g["name"],80)?})))
        .collect::<Vec<_>>();
    let countries = rows(&b["production_countries"])
        .iter()
        .filter_map(|c| Some(json!({"code":text(&c["iso_3166_1"],8)?,"name":text(&c["name"],80)?})))
        .collect::<Vec<_>>();
    Some(json!({
        "title":title,"original_title":text(&b[if tv{"original_name"}else{"original_title"}],500),
        "release_date":release,"year":release.map(|d|d.year()).filter(|y|*y<=3000),
        "imdb_id":imdb(&b["external_ids"]["imdb_id"]).or_else(||imdb(&b["imdb_id"])),
        "overview":text(&b["overview"],10000),"original_language":text(&b["original_language"],16),
        "poster_path":path(&b["poster_path"]),"backdrop_path":path(&b["backdrop_path"]),
        "runtime_minutes":num(if tv{&b["episode_run_time"][0]}else{&b["runtime"]}),
        "top_cast":cast.into_iter().map(|(_,p)|p).take(10).collect::<Vec<_>>(),
        "credits":credits,"genres":genres,"production_countries":countries,
        "tv_status":if tv{text(&b["status"],40)}else{None},
        "season_count":if tv{num(&b["number_of_seasons"])}else{None},
        "episode_count":if tv{num(&b["number_of_episodes"])}else{None},
        "seasons":seasons.into_values().collect::<Vec<_>>(),
        "parts":if tv{None}else{parts(&b["credits"])}
    }))
}

async fn fetch(ticket: &Value, access: &Tmdb) -> Result<(Option<Value>, &'static str, i32), ()> {
    let kind = ticket["kind"]
        .as_str()
        .filter(|k| matches!(*k, "movie" | "tv"))
        .ok_or(())?;
    let key = id(&ticket["tmdb"]).ok_or(())?;
    let (body, status, delay) = get(
        &format!("{kind}/{key}?append_to_response=credits%2Cexternal_ids&language=en-US"),
        access,
    )
    .await?;
    let Some(raw) = body else {
        return Ok((None, status, delay));
    };
    match detail(ticket, &raw) {
        Some(data) => Ok((Some(data), "ok", 0)),
        None if ticket["id"].is_null() => Ok((None, "excluded", 0)),
        None => Err(()),
    }
}

pub(super) async fn run(db: &PgPool, daily: i32, access: &Tmdb) -> Result<Value, ()> {
    let ticket =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_worker_catalog_claim('tmdb',$1)")
            .bind(daily)
            .fetch_one(db)
            .await
            .map_err(|_| ())?;
    if ticket.is_string() {
        return Ok(ticket);
    }
    let turn = id(&ticket["turn"]).ok_or(())?;
    let (data, outcome, delay) = fetch(&ticket, access)
        .await
        .unwrap_or((None, "failed", 300));
    let mut tx = db.begin().await.map_err(|_| ())?;
    let changed =
        sqlx::query_scalar::<_, i32>("SELECT public.kamille_worker_catalog_screen($1,$2,$3)")
            .bind(ticket)
            .bind(data)
            .bind(outcome)
            .fetch_one(&mut *tx)
            .await
            .map_err(|_| ())?;
    sqlx::query_scalar::<_, bool>("SELECT public.kamille_worker_catalog_finish('tmdb',$1,$2,NULL)")
        .bind(turn)
        .bind(delay)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| ())?;
    tx.commit().await.map_err(|_| ())?;
    Ok(if delay > 0 {
        json!("paused")
    } else {
        json!(changed)
    })
}

fn request(client: &Client, endpoint: &str, access: &Tmdb) -> RequestBuilder {
    let request = client.get(format!(
        "{}/{endpoint}",
        outside::service("https://api.themoviedb.org/3")
    ));
    match access {
        Tmdb::Token(token) => request.bearer_auth(token),
        Tmdb::Key(key) => request.query(&[("api_key", key)]),
    }
}

async fn get(endpoint: &str, access: &Tmdb) -> Result<(Option<Value>, &'static str, i32), ()> {
    let client = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|_| ())?;
    let mut reply = request(&client, endpoint, access)
        .header("accept", "application/json")
        .send()
        .await
        .map_err(|_| ())?;
    let status = reply.status().as_u16();
    if status == 404 {
        return Ok((None, "gone", 0));
    }
    if !reply.status().is_success() {
        let refusal = matches!(status, 401 | 403 | 429);
        return Ok((
            None,
            if refusal { "refusal" } else { "failed" },
            catalogue::cooldown(
                status,
                reply
                    .headers()
                    .get("retry-after")
                    .and_then(|h| h.to_str().ok()),
            ),
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = reply.chunk().await.map_err(|_| ())? {
        if bytes.len() + chunk.len() > 8 * 1024 * 1024 {
            return Err(());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok((
        Some(serde_json::from_slice(&bytes).map_err(|_| ())?),
        "ok",
        0,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discovery_and_renewal() {
        let mut ticket = json!({"tmdb":1,"kind":"movie"});
        let mut raw = json!({"id":1,"title":"Title","credits":{"crew":[{"job":"Director","id":1,"name":"Jane"}],"cast":[
        {"id":1,"name":"Jane","order":5,"character":"A"},{"id":1,"name":"Jane","order":2,"character":"B"}]}});
        assert!(detail(&ticket, &raw).is_none());
        ticket["id"] = json!("existing");
        let parsed = detail(&ticket, &raw).unwrap();
        assert_eq!(parsed["parts"].as_array().unwrap().len(), 2);
        assert_eq!(parsed["parts"][0]["part"], "A / B");
        assert_eq!(parsed["parts"][0]["idx"], 2);
        raw["id"] = json!(2);
        assert!(detail(&ticket, &raw).is_none());
    }
    #[test]
    fn a_token_and_a_key_both_reach_tmdb() {
        let send = |access| {
            request(&Client::new(), "search/movie?query=a", &access)
                .build()
                .unwrap()
        };
        let token = send(Tmdb::Token("secret".into()));
        assert_eq!(token.headers()["authorization"], "Bearer secret");
        assert_eq!(token.url().query(), Some("query=a"));
        let key = send(Tmdb::Key("secret".into()));
        assert!(key.headers().get("authorization").is_none());
        assert_eq!(key.url().query(), Some("query=a&api_key=secret"));
    }
    #[test]
    fn season_zero_is_valid() {
        let b = json!({"adult":false,"id":2,"name":"Test","first_air_date":"2023-02-29","seasons":[{"season_number":0},{"season_number":-1}]});
        let parsed = detail(&json!({"tmdb":2,"kind":"tv"}), &b).unwrap();
        assert!(parsed["release_date"].is_null());
        assert_eq!(parsed["seasons"].as_array().unwrap().len(), 1);
    }
}
