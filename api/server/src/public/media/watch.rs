use super::screens;
use crate::{
    ApiError, User,
    database::PREPARE,
    pagination::param,
    parse_uuid,
    public::{Repeat, Writer, account_day, input::Input},
    screen_search, top_picks,
    web_watching::{self, Direct},
};
use axum::{
    Extension, Json, Router,
    body::to_bytes,
    extract::{FromRequest, Query, Request, State},
    http::{Method, StatusCode, Uri},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, patch, post, put},
};
use kamille_api::jobs::screen_catalogue;
use kamille_platform::{
    catalogue::{self, Catalogue},
    media_changes::{
        bad, database, date, deletion, fields, hidden, invalid, message, missing, positive, search,
        trimmed, unavailable, unread, version_conflict, visibility,
    },
    media_jobs, settings,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .merge(crate::watching::routes())
        .merge(web_watching::routes())
        .merge(crate::film_credits::routes())
        .route("/api/watching/titles/{id}", get(top_picks::title))
        .route("/api/watching/search", get(screen_search::screens))
        .route_layer(middleware::from_fn(handoff))
        .route("/api/watching/entries", post(write))
        .route("/api/watching/entries/{id}", patch(write).delete(write))
        .route("/api/watching/entries/{id}/episodes", post(write))
        .route(
            "/api/watching/entries/{id}/seasons/{seasonNumber}/rating",
            put(write),
        )
        .route("/api/watching/entries/{id}/logs", post(write))
        .route("/api/watching/logs", post(write))
        .route("/api/watching/logs/{id}", patch(write).delete(write))
        .route("/api/watching/sharing", put(write))
        .route("/api/watching/favourites", put(write))
}

/// What a read needs from TMDB that the stored catalogue does not have.
fn query(uri: &Uri) -> Result<(&'static str, Value), Response> {
    let Query(params) = Query::<Vec<(String, String)>>::try_from_uri(uri).map_err(|_| invalid())?;
    let parts = uri
        .path()
        .trim_start_matches("/api/watching/")
        .split('/')
        .collect::<Vec<_>>();
    let id = |s: &str| parse_uuid(s).ok_or_else(invalid);
    match parts.as_slice() {
        ["search"] => {
            let mut body = search(&params)?;
            if let Some(kind) = param(&params, "kind").filter(|s| !s.is_empty()) {
                if !matches!(kind, "tv" | "movie") {
                    return Err(invalid());
                }
                body["kind"] = json!(kind)
            }
            Ok(("search-screens", body))
        }
        ["titles", raw] => Ok(("catalog-title", json!({"id":id(raw)?}))),
        ["movies", raw, "credits"] => Ok(("movie-credits", json!({"id":id(raw)?}))),
        ["movies", raw, "credits", person] => Ok((
            "movie-person",
            json!({"id":id(raw)?,"person":person.parse::<i32>().ok().filter(|i|*i>0).ok_or_else(invalid)?}),
        )),
        _ => Err(unavailable()),
    }
}

/// Asks TMDB where the stored catalogue is not enough.
async fn handoff(
    Extension(reader): Extension<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    mut req: Request,
    next: Next,
) -> Result<Response, Response> {
    let catalogue = req.extensions().get::<Catalogue>().cloned();
    let uri = req.uri().clone();
    req.headers_mut().remove("x-kamille-tmdb");
    if settings::tmdb().is_some() {
        req.headers_mut()
            .insert("x-kamille-tmdb", "1".parse().unwrap());
    }
    if let Some(pool) = writer.0.as_ref() {
        req.extensions_mut().insert(Direct(pool.clone()));
    }
    let response = next.run(req).await;
    if response.status() != StatusCode::NO_CONTENT {
        return Ok(response);
    }
    let (action, payload) = query(&uri)?;
    let writer = writer.0.as_ref().ok_or_else(unavailable)?;
    if catalogue::enabled(false)
        && let Some(native) = catalogue
    {
        return screens::read(&reader, writer, &native, &user.id, action, &payload).await;
    }
    let reply = media_jobs::run(writer, &user.id, action, payload).await?;
    Ok(Json(reply).into_response())
}

fn db(e: sqlx::Error) -> Response {
    let Some(error) = e.as_database_error() else {
        return database(e);
    };
    match error.code().as_deref() {
        Some("K0004") => missing("Entry not found"),
        Some("23505") if error.constraint() == Some("watch_logs_external_unique") => {
            conflict("That diary id is already logged")
        }
        Some("23505") if error.constraint() == Some("watch_entries_favourite_unique") => {
            conflict("That favourite position is taken")
        }
        Some("23505") => version_conflict(),
        _ => database(e),
    }
}
fn conflict(s: &'static str) -> Response {
    message(StatusCode::CONFLICT, s)
}
fn movie_status() -> Response {
    bad("Films can be on the watchlist or watched")
}
fn tv_status() -> Response {
    bad("Shows use watchlist, watching, finished, paused, or dropped")
}
fn checked(reply: Value) -> Result<Value, Response> {
    let Some(code) = reply["code"].as_str() else {
        return Ok(reply);
    };
    Err(match code {
        "not_found" => missing("Entry not found"),
        "log_not_found" => missing("Log not found"),
        "title_gone" => conflict("That title was just refreshed; search for it again"),
        "hidden_by_admin" => hidden(),
        "version_conflict" => version_conflict(),
        "external_conflict" => conflict("That diary id is already logged"),
        "movie_target" => bad("Film logs do not point at a season"),
        "bad_season" => bad("A season log needs a season number"),
        "bad_status" => invalid(),
        _ => unavailable(),
    })
}
fn uuid(v: &Value) -> Option<Uuid> {
    parse_uuid(v.as_str()?)
}
fn rating(v: &Value) -> bool {
    v.is_null() || matches!(v.as_u64(), Some(1..=10))
}
fn kind(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| matches!(*s, "movie" | "tv"))
}
fn season(v: &Value) -> Option<u64> {
    v.as_u64().filter(|n| *n <= 1000)
}
fn status(v: &Value) -> bool {
    matches!(
        v.as_str(),
        Some("watched" | "watchlist" | "watching" | "finished" | "paused" | "dropped")
    )
}

fn prepare_entry(d: &Value) -> Option<Value> {
    let edit = fields(
        d,
        "status liked rating visibility favouritePosition expectedVersion",
    );
    if edit.get("status").is_some_and(|s| !status(s))
        || edit.get("liked").is_some_and(|v| !v.is_boolean())
        || edit.get("rating").is_some_and(|v| !rating(v))
        || edit.get("visibility").is_some_and(|v| !visibility(v))
        || edit
            .get("favouritePosition")
            .is_some_and(|v| !v.is_null() && !matches!(v.as_u64(), Some(1..=4)))
    {
        return None;
    }
    Some(edit)
}

fn prepare_log(d: &Value, create: bool) -> Option<Value> {
    let mut data = fields(
        d,
        if create {
            "watchedOn rating rewatch review tags liked target seasonNumber importSource externalId expectedVersion"
        } else {
            "watchedOn rating rewatch review tags target seasonNumber expectedVersion"
        },
    );
    if (data["target"] == "season") == data["seasonNumber"].is_null() {
        return None;
    }
    for (k, v) in data.as_object_mut()? {
        let ok = match k.as_str() {
            "watchedOn" => v.is_null() || date(v).is_some(),
            "rating" => rating(v),
            "rewatch" | "liked" => v.is_boolean(),
            "target" => v.is_null() || matches!(v.as_str(), Some("show" | "season")),
            "seasonNumber" => v.is_null() || season(v).is_some(),
            "review" if !v.is_null() => {
                *v = trimmed(v, 0, 20_000)?;
                if v == "" {
                    *v = Value::Null
                };
                true
            }
            "tags" => {
                let tags = v.as_array()?;
                tags.len() <= 20
                    && tags.iter().all(|x| {
                        x.as_str().is_some_and(|s| s.len() <= 2048) && trimmed(x, 1, 40).is_some()
                    })
            }
            "externalId" if !v.is_null() => {
                *v = trimmed(v, 1, 500)?;
                true
            }
            "importSource" => v.is_null() || v == "letterboxd",
            "expectedVersion" => positive(v).is_some(),
            _ => v.is_null(),
        };
        if !ok {
            return None;
        }
    }
    Some(data)
}

// Only one episode selector is accepted. Provider season numbers are
// reconstructed from it, never from caller-supplied queue parameters.
fn episode_fields(d: &Value) -> Option<(Value, Vec<u64>)> {
    let mut data = fields(d, "watched watchedOn expectedVersion");
    if !data["watched"].is_boolean()
        || data
            .get("watchedOn")
            .is_some_and(|v| !v.is_null() && date(v).is_none())
    {
        return None;
    }
    data["explicitDate"] = json!(d.get("watchedOn").is_some());
    data["through"] = json!(d.get("upTo").is_some());
    let number = |v: &Value| v.as_u64().filter(|n| (1..=10_000).contains(n));
    let seasons = match (
        d.get("episodeId"),
        d.get("seasonNumber"),
        d.get("episodeNumber"),
        d.get("upTo"),
    ) {
        (Some(raw), None, None, None) => {
            data["episodeId"] = json!(uuid(raw)?);
            vec![]
        }
        (None, Some(s), n, None) => {
            let i = season(s)?;
            data["seasonNumber"] = json!(i);
            if let Some(n) = n {
                data["episodeNumber"] = json!(number(n)?);
            }
            vec![i]
        }
        (None, None, None, Some(v)) => {
            let i = season(&v["seasonNumber"])?;
            data["seasonNumber"] = json!(i);
            data["episodeNumber"] = json!(number(&v["episodeNumber"])?);
            if i == 0 { vec![0] } else { (1..=i).collect() }
        }
        _ => return None,
    };
    Some((data, seasons))
}

struct UserShelf {
    native: Option<Catalogue>,
    reader: PgPool,
    writer: Extension<Direct>,
    user: String,
}
impl UserShelf {
    fn pool(&self) -> &PgPool {
        &self.writer.0.0
    }

    /// The shelf after a change.
    async fn present(&self, id: Option<Uuid>, kind: Option<&str>) -> Result<Response, Response> {
        web_watching::shelf(
            &self.reader,
            &self.user,
            id,
            kind,
            None,
            false,
            Some(&self.writer),
        )
        .await
        .map_err(unread)
    }
    async fn mutate(&self, action: &str, id: Uuid, data: Value) -> Result<Value, Response> {
        checked(
            sqlx::query_scalar("SELECT public.kamille_api_media_watch($1,$2,$3,$4,$5)")
                .bind(&self.user)
                .bind(Uuid::new_v4())
                .bind(id)
                .bind(action)
                .bind(data)
                .persistent(*PREPARE)
                .fetch_one(self.pool())
                .await
                .map_err(db)?,
        )
    }
    async fn add(&self, d: &Value) -> Result<Response, Response> {
        if d.get("status").is_some_and(|s| !status(s)) {
            return Err(invalid());
        }
        let status = d["status"].as_str().unwrap_or("watchlist");
        let title = match (d.get("titleId"), d.get("kind"), d.get("tmdbId")) {
            (Some(id), None, None) => uuid(id).ok_or_else(invalid)?,
            (None, Some(k), Some(t)) => {
                let kind = kind(k).ok_or_else(invalid)?;
                let tmdb = positive(t).ok_or_else(invalid)?;
                let current = sqlx::query_scalar::<_, Uuid>(
                    "SELECT id FROM screen_titles WHERE kind=$1 AND tmdb_id=$2",
                )
                .bind(kind)
                .bind(tmdb)
                .persistent(*PREPARE)
                .fetch_optional(&self.reader)
                .await
                .map_err(db)?;
                if let Some(id) = current {
                    id
                } else if let Some(native) = &self.native {
                    screens::check(&self.reader, &self.user).await?;
                    screen_catalogue::title(native, kind, tmdb, None)
                        .await
                        .map_err(screens::error)?
                } else {
                    let row = media_jobs::fetch(
                        self.pool(),
                        &self.user,
                        "ensure-title",
                        json!({"kind":kind,"tmdbId":tmdb}),
                    )
                    .await?;
                    uuid(&row["id"]).ok_or_else(unavailable)?
                }
            }
            _ => return Err(invalid()),
        };
        let movie =
            sqlx::query_scalar::<_, bool>("SELECT kind='movie' FROM screen_titles WHERE id=$1")
                .bind(title)
                .persistent(*PREPARE)
                .fetch_optional(&self.reader)
                .await
                .map_err(db)?
                .ok_or_else(|| missing("Title not found"))?;
        if movie && !matches!(status, "watchlist" | "watched") {
            return Err(movie_status());
        }
        if !movie && status == "watched" {
            return Err(tv_status());
        }
        let saved = checked(
            sqlx::query_scalar("SELECT public.kamille_api_add_watch_entry($1,$2,$3,$4)")
                .bind(&self.user)
                .bind(Uuid::new_v4())
                .bind(title)
                .bind(status)
                .persistent(*PREPARE)
                .fetch_one(self.pool())
                .await
                .map_err(db)?,
        )?;
        let id = uuid(&saved["id"]).ok_or_else(unavailable)?;
        Ok((StatusCode::CREATED, self.present(Some(id), None).await?).into_response())
    }
    async fn log(&self, id: Uuid, action: &str, d: &Value) -> Result<Response, Response> {
        let create = matches!(action, "log-title" | "log-entry");
        let mut data = prepare_log(d, create).ok_or_else(invalid)?;
        if create && data.get("watchedOn").is_none() {
            data["watchedOn"] = json!(
                account_day(&self.reader, &self.user)
                    .await
                    .map_err(|e| e.repeat(Repeat::Safe).into_response())?
            )
        }
        let saved = self.mutate(action, id, data).await?;
        let lid = uuid(&saved["id"]).ok_or_else(unavailable)?;
        let log = web_watching::one_log(&self.reader, &self.user, &self.writer, lid)
            .await
            .map_err(unread)?;
        if !create {
            return Ok(Json(json!({"log":log})).into_response());
        }
        let entry_id = uuid(&saved["entryId"]).ok_or_else(unavailable)?;
        let res = self.present(Some(entry_id), None).await?;
        let bytes = to_bytes(res.into_body(), 16 * 1024 * 1024)
            .await
            .map_err(|_| unavailable())?;
        let mut body = serde_json::from_slice::<Value>(&bytes).map_err(|_| unavailable())?;
        body["log"] = log;
        Ok((StatusCode::CREATED, Json(body)).into_response())
    }

    async fn show(&self, id: Uuid, err: &'static str) -> Result<(Uuid, bool, bool), Response> {
        let (title,tv,ended,details)=sqlx::query_as::<_,(Uuid,bool,bool,bool)>("SELECT t.id,e.kind='tv',coalesce(t.tv_status IN ('Ended','Canceled'),false),t.detail_fetched_at IS NOT NULL FROM watch_entries e JOIN screen_titles t ON t.id=e.title_id WHERE e.user_id=$1 AND e.id=$2 AND e.deleted_at IS NULL")
           .bind(&self.user).bind(id).persistent(*PREPARE).fetch_optional(&self.reader).await.map_err(db)?.ok_or_else(||missing("Entry not found"))?;
        if !tv {
            return Err(bad(err));
        }
        Ok((title, ended, details))
    }

    async fn episodes(&self, id: Uuid, d: &Value) -> Result<Response, Response> {
        let (mut data, seasons) = episode_fields(d).ok_or_else(invalid)?;
        let (title, ended, details) = self.show(id, "Episode progress is only for shows").await?;
        if !seasons.is_empty() {
            let available=sqlx::query_scalar::<_,i64>("SELECT count(*) FROM screen_seasons WHERE title_id=$1 AND season_number=ANY($2) AND episodes_fetched_at IS NOT NULL")
               .bind(title).bind(seasons.iter().map(|n| *n as i32).collect::<Vec<_>>()).persistent(*PREPARE).fetch_one(&self.reader).await.map_err(db)?;
            if !details || available != seasons.len() as i64 {
                if let Some(native) = &self.native {
                    screens::episodes(&self.reader, native, &self.user, title, &seasons).await?;
                } else {
                    media_jobs::fetch(
                        self.pool(),
                        &self.user,
                        "ensure-episodes",
                        json!({"id":title,"seasons":seasons}),
                    )
                    .await?;
                }
            }
        }
        if data.get("watchedOn").is_none() {
            data["watchedOn"] = json!(
                account_day(&self.reader, &self.user)
                    .await
                    .map_err(|e| e.repeat(Repeat::Safe).into_response())?
            )
        }
        data["ended"] = json!(ended);
        data["titleId"] = json!(title);
        data["now"] =
            json!(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
        let result: Value =
            sqlx::query_scalar("SELECT public.kamille_api_mark_episodes($1,$2,$3,$4)")
                .bind(&self.user)
                .bind(Uuid::new_v4())
                .bind(id)
                .bind(data)
                .persistent(*PREPARE)
                .fetch_one(self.pool())
                .await
                .map_err(db)?;
        match result["code"].as_str() {
            Some("episode_missing") => return Err(missing("Episode not found")),
            Some("not_aired") => {
                return Err(bad(
                    if d.get("episodeId").is_some() || d.get("episodeNumber").is_some() {
                        "That episode has not aired yet"
                    } else {
                        "No aired episodes to mark"
                    },
                ));
            }
            _ => {
                checked(result)?;
            }
        }
        self.present(Some(id), None).await
    }

    async fn season_rating(&self, id: Uuid, raw: &str, d: &Value) -> Result<Response, Response> {
        let n = crate::query_number(raw);
        if n.fract() != 0. || !(0.0..=1000.).contains(&n) {
            return Err(missing("Season not found"));
        }
        if !d.get("rating").is_some_and(rating) {
            return Err(invalid());
        }
        self.show(id, "Season ratings are only for shows").await?;
        let reply: Value = sqlx::query_scalar(
            "SELECT public.kamille_api_write_season_rating($1,$2,$3,$4,$5,$6,NULL,NULL)",
        )
        .bind(&self.user)
        .bind(Uuid::new_v4())
        .bind(id)
        .bind(n as i32)
        .bind(positive(&d["rating"]))
        .bind(positive(&d["expectedVersion"]))
        .persistent(*PREPARE)
        .fetch_one(self.pool())
        .await
        .map_err(db)?;
        if reply["code"] == "unexecuted" && d.get("expectedVersion").is_some() {
            return Err(version_conflict());
        }
        Ok(Json(checked(reply)?).into_response())
    }
    async fn favourites(&self, d: &Value) -> Result<Response, Response> {
        let kind = kind(&d["kind"]).ok_or_else(invalid)?;
        let mut ids = vec![];
        for raw in d["entryIds"]
            .as_array()
            .filter(|a| a.len() <= 4)
            .ok_or_else(invalid)?
        {
            let id = uuid(raw).ok_or_else(invalid)?;
            if ids.contains(&id) {
                return Err(bad("Favourite entries must be unique"));
            }
            ids.push(id);
        }
        checked(
            sqlx::query_scalar("SELECT public.kamille_api_write_top_picks($1,$2,$3,$4,NULL,NULL)")
                .bind(&self.user)
                .bind(Uuid::new_v4())
                .bind(kind)
                .bind(ids)
                .persistent(*PREPARE)
                .fetch_one(self.pool())
                .await
                .map_err(db)?,
        )?;
        self.present(None, Some(kind)).await
    }
    async fn sharing(&self, d: &Value) -> Result<Response, Response> {
        if !visibility(&d["defaultVisibility"])
            || d.get("applyToShelf").is_some_and(|v| !v.is_boolean())
        {
            return Err(invalid());
        }
        checked(
            sqlx::query_scalar(
                "SELECT public.kamille_api_write_sharing($1,$2,'watching',$3,$4,NULL,NULL)",
            )
            .bind(&self.user)
            .bind(Uuid::new_v4())
            .bind(d["defaultVisibility"].as_str())
            .bind(d["applyToShelf"] == true)
            .persistent(*PREPARE)
            .fetch_one(self.pool())
            .await
            .map_err(db)?,
        )?;
        let sharing = crate::watching::sharing_of(&self.reader, &self.user)
            .await
            .map_err(|e| unread(ApiError::database(e, "Failed to load sharing")))?;
        Ok(Json(json!({"sharing":sharing})).into_response())
    }
}

async fn write(
    State(reader): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    req: Request,
) -> Result<Response, Response> {
    let uri = req.uri().clone();
    let parts = uri
        .path()
        .trim_start_matches("/api/watching/")
        .split('/')
        .collect::<Vec<_>>();
    let owner = UserShelf {
        native: req
            .extensions()
            .get::<Catalogue>()
            .cloned()
            .filter(|_| catalogue::enabled(false)),
        reader,
        writer: Extension(Direct(writer.0.ok_or_else(unavailable)?)),
        user: user.id,
    };
    let entry = |id: &str| parse_uuid(id).ok_or_else(|| missing("Entry not found"));
    let is_delete = req.method() == Method::DELETE;
    let data = if is_delete {
        deletion(&uri)?
    } else {
        Value::Object(Input::<false>::from_request(req, &()).await?.fields)
    };
    if data
        .get("expectedVersion")
        .is_some_and(|v| positive(v).is_none())
        && !matches!(parts.as_slice(), ["sharing"] | ["favourites"] | ["entries"])
    {
        return Err(invalid());
    }
    let deleted = || Ok(Json(json!({"deleted":true})).into_response());
    match parts.as_slice() {
        ["entries"] => owner.add(&data).await,
        ["entries", id] if is_delete => {
            checked(
                sqlx::query_scalar(
                    "SELECT public.kamille_api_delete_watch_entry($1,$2,$3,$4,NULL,NULL)",
                )
                .bind(&owner.user)
                .bind(Uuid::new_v4())
                .bind(entry(id)?)
                .bind(positive(&data["expectedVersion"]))
                .persistent(*PREPARE)
                .fetch_one(owner.pool())
                .await
                .map_err(db)?,
            )?;
            deleted()
        }
        ["entries", id] => {
            let id = entry(id)?;
            owner
                .mutate("entry", id, prepare_entry(&data).ok_or_else(invalid)?)
                .await?;
            owner.present(Some(id), None).await
        }
        ["entries", id, "episodes"] => owner.episodes(entry(id)?, &data).await,
        ["entries", id, "seasons", n, "rating"] => owner.season_rating(entry(id)?, n, &data).await,
        ["entries", id, "logs"] => owner.log(entry(id)?, "log-entry", &data).await,
        ["logs"] => {
            owner
                .log(
                    uuid(&data["titleId"]).ok_or_else(invalid)?,
                    "log-title",
                    &data,
                )
                .await
        }
        ["logs", raw] => {
            let id = parse_uuid(raw).ok_or_else(|| missing("Log not found"))?;
            if is_delete {
                owner.mutate("delete", id, data).await?;
                deleted()
            } else {
                owner.log(id, "edit", &data).await
            }
        }
        ["sharing"] => owner.sharing(&data).await,
        ["favourites"] => owner.favourites(&data).await,
        _ => Err(invalid()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_catalogue_job() {
        assert!(query(&"/api/watching/search?q=test&kind=bad".parse().unwrap()).is_err());
        assert!(query(&"/api/watching/search?q=%00".parse().unwrap()).is_err());
        let (action, d) = query(
            &"/api/watching/search?q=%00test&kind=tv&source=provider&token=something"
                .parse()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(action, "search-screens");
        assert_eq!(d, json!({"kind":"tv","localFirst":false,"query":"test"}));
    }
    #[test]
    fn bounded_selectors_and_logs() {
        assert!(episode_fields(&json!({"watched":true,"episodeNumber":5})).is_none());
        let (data, seasons) = episode_fields(
            &json!({"watched":true,"upTo":{"seasonNumber":3,"episodeNumber":2},"ended":true}),
        )
        .unwrap();
        assert_eq!(seasons, [1, 2, 3]);
        assert!(data.get("ended").is_none());
        assert!(prepare_log(&json!({"target":"season"}), true).is_none());
        assert!(prepare_log(&json!({"rating":10.5}), true).is_none());
        assert_eq!(
            prepare_log(
                &json!({"review":" hi ","id":1,"titleId":"uuid","externalId":"test"}),
                false
            ),
            Some(json!({"review":"hi"}))
        );
    }
}
