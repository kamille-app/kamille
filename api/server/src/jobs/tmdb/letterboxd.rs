//! Match external diary identity first. A search is only a suggestion unless
//! it yields a single movie with the requested title and year.
use super::{cut, date, get, id, path, rows, text};
use bullmq::{
    Job, Queue,
    types::{BackoffStrategy, RemoveOnFinish},
};
use chrono::{Datelike, NaiveDateTime};
use kamille_platform::settings::{self, Tmdb};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{collections::HashSet, time::Duration};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
use uuid::Uuid;

pub(in crate::jobs) fn enabled() -> bool {
    std::env::var("KAMILLE_RUST_LETTERBOXD").as_deref() == Ok("1")
}
fn normalize(v: &Value) -> String {
    v.as_str()
        .unwrap_or("")
        .nfkd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .replace('&', " and ")
        .to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
/// Nobody watched a film that `kamille demo-seed` invented, so never match or
/// suggest one. `exact` has only an ID. The same film is among the cached ones,
/// which also have its number. A real film with the same name then stands alone.
fn without_demo(mut f: Value) -> Value {
    let (demo, real): (Vec<_>, Vec<_>) = rows(&f["cached"])
        .iter()
        .cloned()
        .partition(|t| t["tmdb"].as_i64().is_some_and(crate::demo::is_demo_title));
    if demo.iter().any(|t| t["id"] == f["exact"]) {
        f["exact"] = Value::Null;
    }
    f["cached"] = json!(real);
    f
}
fn known(f: &Value) -> Option<Value> {
    if f["owned"].is_string() {
        return Some(f["owned"].clone());
    }
    let key = normalize(&f["title"]);
    if key.is_empty() {
        return None;
    }
    let mut matched = rows(&f["shelf"])
        .iter()
        .filter(|t| normalize(&t["title"]) == key);
    if let Some(first) = matched.next()
        && matched.next().is_none()
    {
        return Some(first["id"].clone());
    }
    f["exact"].as_str().map(|s| json!(s))
}
pub(super) fn hits(body: &Value, kind: Option<&str>) -> Result<Vec<Value>, ()> {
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
async fn search(f: &Value, access: &Tmdb) -> Result<Vec<Value>, ()> {
    let name = cut(f["title"].as_str().unwrap_or("").trim(), 200);
    if name.is_empty() {
        return Ok(Vec::new());
    }
    let q = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("query", &name)
        .finish();
    let request = |kind: &'static str, year: String| {
        let endpoint = format!("search/{kind}?{q}&include_adult=false&language=en-US&page=1{year}");
        async move {
            let v = get(&endpoint, access).await?.0.ok_or(())?;
            hits(&v, (kind != "multi").then_some(kind))
        }
    };
    if let Some(year) = f["year"].as_i64() {
        let (mut movies, shows) = tokio::try_join!(
            request("movie", format!("&year={year}")),
            request("tv", format!("&first_air_date_year={year}"))
        )?;
        movies.extend(shows);
        Ok(movies)
    } else {
        request("multi", String::new()).await
    }
}
fn classify(f: &Value, remote: Vec<Value>) -> Value {
    let wanted = normalize(&f["title"]);
    let mut seen = HashSet::new();
    let all = remote
        .iter()
        .chain(rows(&f["cached"]))
        .filter(|r| {
            (f["year"].is_null() || r["year"] == f["year"])
                && seen.insert((r["kind"].as_str(), r["tmdb"].as_i64()))
        })
        .collect::<Vec<_>>();
    let movies = all
        .iter()
        .copied()
        .filter(|r| r["kind"] == "movie")
        .collect::<Vec<_>>();
    let exact = movies
        .iter()
        .copied()
        .filter(|r| !f["year"].is_null() && normalize(&r["title"]) == wanted)
        .collect::<Vec<_>>();
    let (decision, picks) = if exact.len() == 1 {
        ("matched", exact)
    } else if !movies.is_empty() {
        ("review", movies)
    } else {
        ("review", all)
    };
    json!({"decision":decision,"picks":picks.iter().take(5).collect::<Vec<_>>(),"hits":remote,"searched":true})
}
struct Import<'a> {
    db: &'a PgPool,
    actor: &'a str,
    import: Uuid,
    generation: Option<i32>,
    push: &'a Queue,
    send: bool,
}
impl Import<'_> {
    async fn match_batch(&self) -> Result<Option<&'static str>, ()> {
        let access = settings::tmdb();
        let start = tokio::time::Instant::now();
        let mut calls = 0;
        let mut failures = 0;
        for _ in 0..25 {
            if start.elapsed() >= Duration::from_secs(40) {
                break;
            }
            let f: Option<Value> =
                sqlx::query_scalar("SELECT public.kamille_worker_film_next($1,$2)")
                    .bind(self.actor)
                    .bind(self.import)
                    .fetch_one(self.db)
                    .await
                    .map_err(|_| ())?;
            let Some(f) = f.map(without_demo) else {
                break;
            };
            let result = if let Some(key) = known(&f) {
                json!({"decision":"matched","picks":[{"id":key}]})
            } else {
                let Some(access) = &access else {
                    return Ok(Some("TMDB is not configured."));
                };
                calls += 1;
                let mut answer = search(&f, access).await;
                let outage = answer.is_err();
                if outage {
                    failures += 1;
                    if failures * 2 <= calls && rows(&f["cached"]).is_empty() {
                        tokio::time::sleep(Duration::from_secs(5)).await;
                        answer = search(&f, access).await;
                    }
                }
                let failed = answer.is_err() && rows(&f["cached"]).is_empty();
                let mut value = classify(&f, answer.unwrap_or_default());
                value["outage"] = json!(outage);
                value["failed"] = json!(failed);
                value
            };
            let film: Uuid = serde_json::from_value(f["film"].clone()).map_err(|_| ())?;
            let stamp: NaiveDateTime =
                serde_json::from_value(f["stamp"].clone()).map_err(|_| ())?;
            let saved: bool =
                sqlx::query_scalar("SELECT public.kamille_worker_film_match($1,$2,$3,$4,$5)")
                    .bind(self.actor)
                    .bind(self.import)
                    .bind(film)
                    .bind(stamp)
                    .bind(result)
                    .fetch_one(self.db)
                    .await
                    .map_err(|_| ())?;
            if !saved {
                break;
            }
        }
        Ok(None)
    }
    async fn finish(&self, failure: Option<&str>) -> Result<Value, ()> {
        let outcome: Option<Value> =
            sqlx::query_scalar("SELECT public.kamille_worker_film_finish($1,$2,$3,$4,$5)")
                .bind(self.actor)
                .bind(self.import)
                .bind(self.generation)
                .bind(failure)
                .bind(self.send)
                .fetch_one(self.db)
                .await
                .map_err(|_| ())?;
        let Some(v) = outcome else {
            return Ok(json!({"skipped":true}));
        };
        if v["alert"].is_object()
            && super::super::social::alert(self.push, &v["alert"])
                .await
                .is_err()
        {
            tracing::warn!("Letterboxd completion push unavailable");
        }
        Ok(v)
    }
    async fn batch(&self, q: &Queue) -> Result<Value, ()> {
        let failure = if let Some(generation) = self.generation {
            sqlx::query_scalar::<_, i32>("SELECT public.kamille_worker_film_apply($1,$2,$3)")
                .bind(self.actor)
                .bind(self.import)
                .bind(generation)
                .fetch_one(self.db)
                .await
                .map_err(|_| ())?;
            None
        } else {
            self.match_batch().await?
        };
        let state = self.finish(failure).await?;
        if let Some(wait) = state["wait"].as_u64() {
            let mut data = json!({"userId":self.actor,"importId":self.import});
            let name = if let Some(n) = self.generation {
                data["generation"] = json!(n);
                "letterboxd-import"
            } else {
                "letterboxd-match"
            };
            q.add(name, data)
                .attempts(3)
                .backoff(BackoffStrategy::Exponential(30000))
                .delay(Duration::from_millis(wait))
                .remove_on_complete(RemoveOnFinish::Count(48))
                .remove_on_fail(RemoveOnFinish::Count(200))
                .await
                .map_err(|_| ())?;
            return Ok(json!({"continued":true}));
        }
        Ok(json!({"finished":true}))
    }
}
pub(in crate::jobs) async fn run(
    db: &PgPool,
    q: &Queue,
    push: &Queue,
    send: bool,
    job: &Job,
) -> bullmq::Result<Value> {
    let invalid = || bullmq::Error::Unrecoverable("invalid Letterboxd job".into());
    let data = job.data();
    let actor = data["userId"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(invalid)?;
    let import = data["importId"]
        .as_str()
        .and_then(|v| v.parse().ok())
        .ok_or_else(invalid)?;
    let generation = if job.name() == "letterboxd-import" {
        Some(id(&data["generation"]).ok_or_else(invalid)?)
    } else {
        None
    };
    let task = Import {
        db,
        actor,
        import,
        generation,
        push,
        send,
    };
    if let Ok(result) = task.batch(q).await {
        return Ok(result);
    }
    if job.attempts_made().saturating_add(1) >= job.opts().attempts.unwrap_or(1) {
        let reason = if generation.is_some() {
            "Could not import this export."
        } else {
            "Could not match this export."
        };
        let _ = task.finish(Some(reason)).await;
    }
    Err(bullmq::Error::ProcessingError(
        "Letterboxd batch failed".into(),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_diary_before_title_before_local_movie() {
        let mut f = json!({"title":"Café & Me","owned":"diary","shelf":[{"id":"shelf","title":"Cafe and Me"}],"exact":"movie"});
        assert_eq!(known(&f).unwrap(), "diary");
        f["owned"] = Value::Null;
        assert_eq!(known(&f).unwrap(), "shelf");
        f["shelf"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"another","title":"Cafe and Me"}));
        assert_eq!(known(&f).unwrap(), "movie");
    }
    #[test]
    fn an_invented_film_is_never_matched_or_suggested() {
        let demo =
            json!({"id":"demo","kind":"movie","tmdb":2_000_000_001,"year":1922,"title":"Title"});
        let real = json!({"id":"real","kind":"movie","tmdb":5,"year":1922,"title":"Title"});
        let film = |cached: Value, exact: Value| {
            without_demo(
                json!({"title":"Title","year":1922,"owned":null,"shelf":null,"exact":exact,"cached":cached}),
            )
        };
        // Alone in the catalogue, before and after TMDB has answered.
        let f = film(json!([demo]), json!("demo"));
        assert_eq!(known(&f), None);
        let nothing = classify(&f, Vec::new());
        assert_eq!(nothing["decision"], "review");
        assert_eq!(nothing["picks"], json!([]));
        // Next to a real one, for which the database finds no single title.
        let f = film(json!([demo, real]), Value::Null);
        assert_eq!(known(&f), None);
        let found = classify(&f, Vec::new());
        assert_eq!(found["decision"], "matched");
        assert_eq!(found["picks"], json!([real]));
        // A real one alone stays an immediate match.
        let f = film(json!([real]), json!("real"));
        assert_eq!(known(&f).unwrap(), "real");
        let f = film(Value::Null, Value::Null);
        assert_eq!(known(&f), None);
    }
    #[test]
    fn unambiguous_year_and_movie_required() {
        let raw = json!({"results":[{"id":5,"title":"Title","release_date":"2010-01-01","media_type":"movie"},
          {"id":6,"name":"Title","media_type":"tv","first_air_date":"2010-02-02"},
          {"id":7,"title":"Title","media_type":"movie","adult":true},{"id":8,"media_type":"person"}]});
        let found = hits(&raw, None).unwrap();
        assert_eq!(found.len(), 2);
        let mut f = json!({"title":"TITLE","year":2010,"cached":[{"id":"stored","kind":"movie","tmdb":5,"year":2010,"title":"Title"}]});
        assert_eq!(classify(&f, found.clone())["decision"], "matched");
        f["year"] = Value::Null;
        let review = classify(&f, found);
        assert_eq!(review["decision"], "review");
        assert_eq!(review["picks"].as_array().unwrap().len(), 1);
        let shows = hits(&raw, Some("tv")).unwrap();
        f["cached"] = Value::Null;
        let review = classify(&f, shows);
        assert_eq!(review["decision"], "review");
        assert_eq!(review["picks"][0]["kind"], "tv");
    }
}
