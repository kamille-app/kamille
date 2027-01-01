use super::{account::Session, facts, number, text};
use crate::jobs::book_cache;
use kamille_platform::catalogue::Error;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::{HashMap, HashSet},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

const SEARCH: &str = r#"query KamilleSearch($query: String!, $perPage: Int!) {
 search(query: $query, query_type: "book", per_page: $perPage, page: 1) { ids results error }
}"#;

#[derive(Default)]
struct Memory {
    pages: HashMap<String, (Instant, Vec<Value>)>,
    limits: HashMap<String, (Instant, u8)>,
}
static CACHE: LazyLock<Mutex<Memory>> = LazyLock::new(Default::default);

impl Memory {
    fn get(&mut self, user: &str, key: &str, now: Instant) -> Result<Option<Vec<Value>>, Error> {
        if let Some((time, hits)) = self.pages.get(key)
            && now.duration_since(*time) < Duration::from_secs(600)
        {
            return Ok(Some(hits.clone()));
        }
        self.limits
            .retain(|_, (at, _)| now.duration_since(*at) < Duration::from_secs(60));
        let (_, requests) = self.limits.entry(user.into()).or_insert((now, 0));
        if *requests >= 20 {
            return Err(Error::Busy);
        }
        *requests += 1;
        Ok(None)
    }
    fn save(&mut self, key: &str, hits: &[Value]) {
        if self.pages.len() >= 500
            && let Some(old) = self
                .pages
                .iter()
                .min_by_key(|(_, v)| v.0)
                .map(|(k, _)| k.clone())
        {
            self.pages.remove(&old);
        }
        if hits.iter().map(|h| h.to_string().len()).sum::<usize>() <= 65536 {
            self.pages
                .insert(key.into(), (Instant::now(), hits.to_vec()));
        }
    }
}

fn hit(doc: &Value) -> Option<(Value, Value)> {
    let integer = |v: &Value| i32::try_from(number(v)?).ok();
    let id = integer(&doc["id"]).filter(|n| *n > 0)?;
    let mut seen = HashSet::new();
    let authors = doc["author_names"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(text)
        .filter(|n| seen.insert(*n))
        .collect::<Vec<_>>();
    let cover = text(&doc["image"]["url"])
        .filter(|s| url::Url::parse(s).is_ok_and(|u| u.scheme() == "https"));
    let series = &doc["featured_series"];
    let series_name = text(&series["series"]["name"]).or_else(|| text(&series["name"]));
    let pos = if doc["featured_series_position"].is_null() {
        &series["position"]
    } else {
        &doc["featured_series_position"]
    };
    let position = series_name.and_then(|_| {
        pos.as_f64()
            .map(|p| p.to_string())
            .or_else(|| text(&series["details"]).map(String::from))
    });
    let facts = book_cache::facts(
        &json!({"id":id,"title":text(&doc["title"])?,"authors":authors,
       "releaseYear":integer(&doc["release_year"]),"pageCount":integer(&doc["pages"]),"coverUrl":cover,
       "audioSeconds":integer(&doc["audio_seconds"]),"seriesName":series_name,"seriesPosition":position,
       "slug":doc["slug"],"subtitle":doc["subtitle"]}),
    )?;
    let public = json!({"hardcoverId":id,"title":facts["title"],"authors":authors,"year":facts["releaseYear"],"pages":facts["pageCount"],"coverUrl":cover});
    Some((public, facts))
}

pub(in crate::jobs) async fn search(
    db: &PgPool,
    user: &str,
    query: &str,
    key: &str,
    shared: bool,
) -> Result<Vec<Value>, Error> {
    search_with(db, Session::new(db, user)?, user, query, key, shared).await
}

async fn search_with(
    db: &PgPool,
    mut session: Session<'_>,
    user: &str,
    query: &str,
    key: &str,
    shared: bool,
) -> Result<Vec<Value>, Error> {
    session.search_as(shared);
    if shared
        && let Some(page) = CACHE
            .lock()
            .map_err(|_| ())?
            .get(user, key, Instant::now())?
    {
        return Ok(page);
    }
    let fetched = chrono::Utc::now().naive_utc();
    let data = session
        .query(SEARCH, json!({"query":query,"perPage":10}))
        .await?;
    let search = &data["search"];
    if text(&search["error"]).is_some() {
        return Err(Error::Unavailable);
    }
    let (hits, records): (Vec<_>, Vec<_>) = search["results"]["hits"]
        .as_array()
        .ok_or(())?
        .iter()
        .filter_map(|row| hit(&row["document"]))
        .take(10)
        .unzip();
    if shared {
        CACHE.lock().map_err(|_| ())?.save(key, &hits);
    }
    // A failed cache fill must not discard a valid provider page.
    if !records.is_empty() {
        let _=sqlx::query("SELECT public.kamille_worker_book_cache(item,false,$2) FROM jsonb_array_elements($1) AS page(item)")
         .bind(Value::Array(records)).bind(fetched).execute(db).await;
    }
    Ok(hits)
}

async fn cached(db: &PgPool, id: i32) -> Result<Option<Value>, Error> {
    let rows = sqlx::query_scalar::<_, Value>("SELECT public.kamille_worker_book_lookup($1,NULL)")
        .bind(id)
        .fetch_one(db)
        .await?;
    Ok(rows.as_array().ok_or(())?.first().cloned())
}

pub(in crate::jobs) async fn ensure(
    db: &PgPool,
    user: &str,
    id: i32,
) -> Result<(Uuid, Option<String>), Error> {
    ensure_with(db, Session::new(db, user)?, id).await
}
async fn ensure_with(
    db: &PgPool,
    mut session: Session<'_>,
    id: i32,
) -> Result<(Uuid, Option<String>), Error> {
    let mut saved = cached(db, id).await?;
    if saved.as_ref().is_none_or(|v| v["complete"] != true) {
        let fetched = chrono::Utc::now().naive_utc();
        let result = session
            .query(include_str!("books.graphql"), json!({"ids":[id],"limit":1}))
            .await;
        match result {
            Ok(d) => {
                let row = d["books"]
                    .as_array()
                    .ok_or(())?
                    .iter()
                    .find(|v| number(&v["id"]) == Some(id.into()))
                    .ok_or(Error::Missing)?;
                let data = facts(row).ok_or(())?;
                sqlx::query_scalar::<_, bool>(
                    "SELECT public.kamille_worker_book_cache($1,true,$2)",
                )
                .bind(data)
                .bind(fetched)
                .fetch_one(db)
                .await?;
                saved = cached(db, id).await?;
            }
            Err(_) if saved.is_some() => {}
            Err(e) => return Err(e),
        }
    }
    let row = saved.ok_or(())?;
    Ok((
        text(&row["id"]).and_then(|s| s.parse().ok()).ok_or(())?,
        text(&row["cover"]).map(String::from),
    ))
}

#[cfg(all(test, feature = "queue-rehearsal"))]
pub(super) async fn rehearse(db: &PgPool, url: &str) {
    let client = || {
        let mut session = Session::new(db, "shelf").unwrap();
        session.fixture(url.to_owned());
        session
    };
    let page = search_with(db, client(), "shelf", "Fixture", "fixture", false)
        .await
        .unwrap();
    assert_eq!(page[0]["title"], "Fixture search");
    let partial = cached(db, 987).await.unwrap().unwrap();
    assert_eq!(partial["complete"], false);
    let (book, _) = ensure_with(db, client(), 987).await.unwrap();
    assert_eq!(partial["id"], book.to_string());
    let complete = cached(db, 987).await.unwrap().unwrap();
    assert_eq!(complete["complete"], true);
    let mut offline = client();
    offline.fixture("http://127.0.0.1:0/".into());
    assert_eq!(ensure_with(db, offline, 987).await.unwrap().0, book);
    let ids = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_worker_book_lookup(NULL,'9780000000987')",
    )
    .fetch_one(db)
    .await
    .unwrap();
    assert_eq!(ids[0]["id"], partial["id"]);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn a_busy_database_is_told_apart() {
        // Nothing listens there, so the wait for a connection ends without one.
        let db = sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(Duration::from_millis(50))
            .connect_lazy("postgres://127.0.0.1:1/busy")
            .unwrap();
        let found = search(&db, "me", "A title", "a title", false).await;
        assert!(matches!(found, Err(Error::Waited)));
        assert!(matches!(ensure(&db, "me", 1).await, Err(Error::Waited)));
    }
    #[test]
    fn public_hits_exclude_provider_fields() {
        let (public,cache)=hit(&json!({"id":"17","title":" Test ","author_names":[" A ","A","B"],"pages":"123","image":{"url":"http://example.org/x"},"slug":"test","private":"x"})).unwrap();
        assert_eq!(
            public,
            json!({"hardcoverId":17,"title":"Test","authors":["A","B"],"pages":123,"coverUrl":null,"year":null})
        );
        assert_eq!(cache["slug"], "test");
        assert!(cache.get("private").is_none());
    }
    #[test]
    fn shared_search_budget_charges_only_misses() {
        let now = Instant::now();
        let mut cache = Memory::default();
        for _ in 0..20 {
            assert!(cache.get("a", "x", now).unwrap().is_none());
        }
        assert!(matches!(cache.get("a", "x", now), Err(Error::Busy)));
        assert!(cache.get("b", "x", now).unwrap().is_none());
        cache.save("x", &[]);
        assert!(cache.get("a", "x", Instant::now()).unwrap().is_some());
        assert!(
            cache
                .get("a", "x", now + Duration::from_secs(601))
                .unwrap()
                .is_none()
        );
    }
}
