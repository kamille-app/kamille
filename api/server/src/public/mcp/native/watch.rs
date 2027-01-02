use super::*;
use crate::{
    database::PREPARE,
    public::{account_day, contract, media::screens},
    refreshes, web_watching,
};
use chrono::{Datelike, NaiveDate};
use uuid::Uuid;

type Result<T> = std::result::Result<T, Value>;
pub(super) fn handles(name: &str) -> bool {
    matches!(
        name,
        "list_watch_diary"
            | "list_watch_shelf"
            | "get_watch_entry"
            | "get_watch_stats"
            | "search_watch_titles"
            | "add_to_watchlist"
            | "log_watch"
            | "rate_title"
            | "update_watch_log"
            | "delete_watch_log"
            | "mark_episodes_watched"
            | "remove_from_shelf"
    )
}
fn failed() -> Value {
    refused(FAILED)
}
/// For a read, or for a change that is one statement with nothing read after it.
fn lost(e: impl Into<kamille_platform::database::Error>) -> Value {
    match e.into().state().as_deref() {
        Some(BUSY) => Repeat::Safe.tool(),
        _ => failed(),
    }
}
/// The same for a step that the routes share.
fn unread(e: impl IntoResponse, otherwise: &str) -> Value {
    match contract::busy(&e.into_response()) {
        Some(_) => Repeat::Safe.tool(),
        None => refused(otherwise),
    }
}
const FAILED: &str = "Could not load watching data.";
fn missing() -> Value {
    refused("That title is not on your shelf.")
}
fn id(v: &Value) -> Result<Uuid> {
    v.as_str().and_then(crate::parse_uuid).ok_or_else(missing)
}
fn stars(v: &Value) -> Value {
    match v.as_i64() {
        Some(n) if n % 2 == 0 => json!(n / 2),
        Some(n) => json!(n as f64 / 2.),
        None => Value::Null,
    }
}
fn rating(v: &Value) -> Result<i32> {
    let Some(n) = v
        .as_f64()
        .map(|x| x * 2.)
        .filter(|n| (1.0..=10.).contains(n) && (n - n.round()).abs() < 1e-9)
    else {
        return Err(refused(
            "Ratings must be 0.5 to 5 stars in half-star steps.",
        ));
    };
    Ok(n.round() as i32)
}
fn limit(d: &Value) -> i64 {
    d["limit"].as_i64().unwrap_or(20)
}
fn day(d: &Value) -> Result<Option<NaiveDate>> {
    d.as_str()
        .map(|s| s.parse().map_err(|_| refused("Invalid date.")))
        .transpose()
}

async fn logs(reader: &PgPool, user: &str, d: &Value, entry: Option<Uuid>) -> Result<Value> {
    let (from, to) = (day(&d["from"])?, day(&d["to"])?);
    if from.zip(to).is_some_and(|(a, b)| a > b) {
        return Err(refused("from must be on or before to."));
    }
    let min = d.get("minStars").map(rating).transpose()?;
    let rows=sqlx::query_as::<_,(Value,i64)>(
        "SELECT jsonb_build_object('id',l.id,'entryId',e.id,'titleId',t.id,'title',t.title,'year',t.year,
            'kind',t.kind,'watchedOn',l.watched_on,'rating',l.rating,'liked',e.liked,'rewatch',l.rewatch,
            'tags',l.tags,'review',CASE WHEN $2::uuid IS NULL THEN left(l.review,500) ELSE l.review END,
            'seasonNumber',l.season_number), count(*) OVER()
        FROM watch_logs l JOIN watch_entries e ON e.id=l.entry_id AND e.user_id=l.user_id
        JOIN screen_titles t ON t.id=e.title_id
        WHERE l.user_id=$1 AND l.deleted_at IS NULL AND e.deleted_at IS NULL
        AND ($2 IS NULL OR e.id=$2) AND ($3::date IS NULL OR l.watched_on>=$3) AND ($4::date IS NULL OR l.watched_on<=$4)
        AND ($5::text IS NULL OR e.kind=$5) AND (NOT $6 OR e.liked) AND (NOT $7 OR l.rewatch)
        AND ($8::int IS NULL OR l.rating>=$8)
        ORDER BY l.watched_on DESC NULLS LAST,l.logged_at DESC,l.id LIMIT $9"
    ).bind(user).bind(entry).bind(from).bind(to).bind(d["kind"].as_str()).bind(d["likedOnly"]==true).bind(d["rewatchOnly"]==true).bind(min)
    .bind(if entry.is_some(){50}else{limit(d)}).persistent(*PREPARE).fetch_all(reader).await.map_err(lost)?;
    let total = rows.first().map_or(0, |(_, n)| *n);
    let logs: Vec<_> = rows
        .into_iter()
        .map(|(mut v, _)| {
            v["rating"] = stars(&v["rating"]);
            v
        })
        .collect();
    Ok(json!({"logs":logs,"total":total}))
}
fn view(e: &Value) -> Value {
    let title = &e["title"];
    let mut v = json!({"id":e["id"],"titleId":title["id"],"title":title["title"],"year":title["year"],"kind":e["kind"],
        "status":e["status"],"rating":stars(&e["rating"]),"liked":e["liked"],"favourite":!e["favouritePosition"].is_null(),
        "favouritePosition":e["favouritePosition"],"visibility":e["visibility"],"watchCount":e["logCount"],"lastWatchedOn":e["lastWatchedOn"]});
    if v["visibility"] == "followers" {
        v["visibility"] = json!("friends")
    }
    if e["kind"] == "tv" {
        v["episodesWatched"] = e["progress"]["watched"].clone();
        v["episodesTotal"] = e["progress"]["aired"].clone();
        let next = &e["nextEpisode"];
        v["nextEpisode"] = if next.is_null() {
            Value::Null
        } else {
            json!({"seasonNumber":next["seasonNumber"],"episodeNumber":next["episodeNumber"]})
        };
    }
    v
}
async fn shelf(reader: &PgPool, db: &PgPool, user: &str, d: &Value, detail: bool) -> Result<Value> {
    let kind = d["kind"].as_str();
    let status = d["status"].as_str();
    let picked = if detail {
        Some(match (d.get("entryId"),d.get("titleId")){
            (Some(v),None)=>id(v)?,
            (None,Some(v))=>sqlx::query_scalar::<_,Uuid>("SELECT id FROM watch_entries WHERE user_id=$1 AND title_id=$2 AND deleted_at IS NULL")
                .bind(user).bind(id(v)?).persistent(*PREPARE).fetch_optional(reader).await.map_err(lost)?.ok_or_else(missing)?,
            _=>return Err(refused("Specify one entryId or titleId.")),
        })
    } else {
        None
    };
    let res = web_watching::shelf_page(
        reader,
        user,
        picked,
        (kind, status),
        false,
        Some(&Extension(refreshes::Direct(db.clone()))),
        Some(limit(d)),
    )
    .await
    .map_err(|e| {
        let e = e.into_response();
        if e.status() == 404 {
            missing()
        } else {
            unread(e, FAILED)
        }
    })?;
    let bytes = to_bytes(res.into_body(), 16 * 1024 * 1024)
        .await
        .map_err(|_| failed())?;
    let body: Value = serde_json::from_slice(&bytes).map_err(|_| failed())?;
    if let Some(entry) = picked {
        let e = &body["entry"];
        let mut row = view(e);
        row["logs"] = logs(reader, user, &json!({}), picked).await?["logs"].take();
        row["seasonRatings"] = Value::Array(
            e["seasonRatings"]
                .as_array()
                .ok_or_else(failed)?
                .iter()
                .map(|s| json!({"seasonNumber":s["seasonNumber"],"rating":stars(&s["rating"])}))
                .collect(),
        );
        if e["kind"] == "tv" {
            row["episodes"]=Value::Array(sqlx::query_scalar::<_,Value>("SELECT jsonb_build_object('seasonNumber',s.season_number,
                'episodeNumber',s.episode_number,'watchedOn',p.watched_on) FROM watch_episode_plays p JOIN screen_episodes s ON s.id=p.episode_id
                WHERE p.user_id=$1 AND p.entry_id=$2 AND p.deleted_at IS NULL ORDER BY s.season_number,s.episode_number")
                .bind(user).bind(entry).persistent(*PREPARE).fetch_all(reader).await.map_err(lost)?);
        }
        return Ok(json!({"entry":row}));
    }
    let entries: Vec<_> = body["entries"]
        .as_array()
        .ok_or_else(failed)?
        .iter()
        .map(view)
        .collect();
    let total=sqlx::query_scalar::<_,i64>("SELECT count(*) FROM watch_entries WHERE user_id=$1 AND deleted_at IS NULL AND ($2::text IS NULL OR kind=$2) AND ($3::text IS NULL OR status=$3)")
       .bind(user).bind(kind).bind(status).persistent(*PREPARE).fetch_one(reader).await.map_err(lost)?;
    Ok(json!({"entries":entries,"total":total}))
}

async fn stats(reader: &PgPool, user: &str, d: &Value) -> Result<Value> {
    let year = match d["year"].as_i64() {
        Some(n) => n as i32,
        None => account_day(reader, user)
            .await
            .map_err(|e| unread(e, FAILED))?
            .year(),
    };
    let totals = kamille_watching::year_totals(reader, user, year)
        .await
        .map_err(lost)?
        .response(year);
    let mut counts = json!({});
    for i in 1..=10 {
        counts[(i as f64 / 2.).to_string()] = totals["distribution"][i.to_string()].clone()
    }
    Ok(
        json!({"stats":{"year":year,"filmsWatched":totals["filmsWatched"],"ratingCount":totals["ratingCount"],
        "averageRating":totals["averageRating"].as_f64().map(|x|(x*50.).round()/100.),"distribution":counts,"statusCounts":totals["statusCounts"]}}),
    )
}
async fn search(
    reader: &PgPool,
    native: Option<&Catalogue>,
    user: &str,
    d: &Value,
) -> Result<Value> {
    let q = d["query"].as_str().unwrap_or_default().trim();
    if q.is_empty() {
        return Err(refused("Provide a title to search for."));
    }
    let (_, rows) = screens::results(
        reader,
        native.ok_or_else(failed)?,
        user,
        q,
        d["kind"].as_str(),
        d["year"].as_i64().map(|n| n as i32),
    )
    .await
    .map_err(|e| unread(e, FAILED))?;
    let keys = rows
        .iter()
        .map(|v| id(&v["id"]))
        .collect::<Result<Vec<_>>>()?;
    let owned=sqlx::query_as::<_,(Uuid,String,Option<i32>)>("SELECT title_id,status,rating::int FROM watch_entries WHERE user_id=$1 AND title_id=ANY($2) AND deleted_at IS NULL")
        .bind(user).bind(keys).persistent(*PREPARE).fetch_all(reader).await.map_err(lost)?;
    let mut results = vec![];
    for row in rows {
        let key = id(&row["id"])?;
        let mut v = json!({"id":key,"kind":row["kind"],"title":row["title"],"year":row["year"]});
        if let Some((_, status, rating)) = owned.iter().find(|(t, _, _)| *t == key) {
            v["status"] = json!(status);
            v["rating"] = stars(&json!(rating));
        }
        results.push(v);
    }
    Ok(json!({"results":results}))
}
pub(super) async fn run(
    reader: &PgPool,
    db: &PgPool,
    native: Option<&Catalogue>,
    user: &str,
    hash: &str,
    name: &str,
    args: Value,
) -> Result<Value> {
    let (message, data) = match name {
        "list_watch_diary" => (
            "Diary, newest first.",
            logs(reader, user, &args, None).await?,
        ),
        "list_watch_shelf" => (
            "Shelf, newest update first.",
            shelf(reader, db, user, &args, false).await?,
        ),
        "get_watch_entry" => (
            "Shelf entry and diary.",
            shelf(reader, db, user, &args, true).await?,
        ),
        "get_watch_stats" => ("Watching statistics.", stats(reader, user, &args).await?),
        "search_watch_titles" => (
            "Catalogue matches.",
            search(reader, native, user, &args).await?,
        ),
        _ => {
            let data = change(reader, db, native, user, hash, name, args).await?;
            (
                if data["replayed"] == true {
                    "Returning the original result."
                } else {
                    "Watching change saved."
                },
                data,
            )
        }
    };
    Ok(tool(message.into(), &data))
}
fn validated(name: &str, d: &mut Value) -> Result<()> {
    for key in ["review", "clientRequestId"] {
        if let Some(v) = d[key].as_str() {
            let trimmed = v.trim();
            if key == "clientRequestId" && trimmed.is_empty() {
                return Err(refused("Include a request ID."));
            }
            d[key] = json!(trimmed);
        }
    }
    if let Some(tags) = d.get_mut("tags").and_then(Value::as_array_mut) {
        for t in tags {
            let tag = t.as_str().unwrap_or_default().trim();
            if tag.is_empty() {
                return Err(refused("Tags cannot be blank."));
            }
            *t = json!(tag);
        }
    }
    if name == "rate_title" && d.get("stars").is_none() && d.get("liked").is_none() {
        return Err(refused("Send stars or liked."));
    }
    if name == "update_watch_log"
        && ["stars", "watchedOn", "tags", "rewatch", "review"]
            .iter()
            .all(|k| d.get(*k).is_none())
    {
        return Err(refused("Choose a field to update."));
    }
    if name == "mark_episodes_watched"
        && ["upTo", "seasonNumber", "episode"]
            .iter()
            .filter(|k| d.get(**k).is_some())
            .count()
            != 1
    {
        return Err(refused(
            "Choose one episode, a season, or episodes up to a point.",
        ));
    }
    day(&d["watchedOn"])?;
    let mut applied = None;
    if d.get("stars").is_some() {
        if d["stars"].is_null() {
            applied = Some(Value::Null)
        } else {
            let n = rating(&d["stars"])?;
            d["stars"] = stars(&json!(n));
            applied = Some(json!(n));
        }
    }
    // stableJson recursively sorts keys, including the tool/body envelope.
    let mut body = json!({"tool":name,"body":d});
    body.sort_all_objects();
    d["hash"] = json!(hex::encode(Sha256::digest(body.to_string())));
    if let Some(n) = applied {
        d["rating"] = n
    }
    d["explicitDate"] = json!(d.get("watchedOn").is_some());
    Ok(())
}
async fn request(db: &PgPool, hash: &str, name: &str, d: &Value) -> Result<Value> {
    let data =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_connector_watch($1,$2,$3)")
            .bind(hash)
            .bind(name)
            .bind(d)
            .persistent(*PREPARE)
            .fetch_one(db)
            .await
            .map_err(|e| match state(&e).as_deref() {
                Some(BUSY) => Repeat::Safe.tool(),
                _ => refused("Could not apply that watch change. Check the title and fields."),
            })?;
    if let Some(msg) = data["error"].as_str() {
        return Err(reported(msg));
    }
    Ok(data)
}
async fn change(
    reader: &PgPool,
    db: &PgPool,
    native: Option<&Catalogue>,
    user: &str,
    hash: &str,
    name: &str,
    mut d: Value,
) -> Result<Value> {
    validated(name, &mut d)?;
    if d.get("titleId").is_some() {
        let title = id(&d["titleId"])?;
        d["probe"] = json!(true);
        let previous = request(db, hash, name, &d).await?;
        if previous["pending"] != true {
            return Ok(previous);
        }
        d.as_object_mut().unwrap().remove("probe");
        let native = native.ok_or_else(failed)?;
        crate::public::app_watching::catalogue::ensure(reader, user, native, title)
            .await
            .map_err(|r| unread(r, "Could not load this title."))?;
        if name == "mark_episodes_watched" {
            let seasons = match d["upTo"]["seasonNumber"].as_u64() {
                Some(n) if n > 0 => (1..=n).collect(),
                Some(_) => vec![0],
                None => vec![
                    d["seasonNumber"]
                        .as_u64()
                        .or_else(|| d["episode"]["seasonNumber"].as_u64())
                        .ok_or_else(failed)?,
                ],
            };
            screens::episodes(reader, native, user, title, &seasons)
                .await
                .map_err(|r| unread(r, "Could not load the show episodes."))?;
        }
    }
    request(db, hash, name, &d).await
}
