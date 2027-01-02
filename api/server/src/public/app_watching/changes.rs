//! Mobile watching commands. Validate the public schema before constructing
//! stored commands. Network preparation always happens outside write locks.
use super::catalogue::{api_error, unavailable};
use super::*;
use crate::{
    ApiError,
    database::PREPARE,
    not_found, parse_uuid,
    public::{input, media::screens},
    screen_titles::View,
    web_watching::Direct,
};
use axum::{Json, body::to_bytes, http::HeaderValue};
use kamille_api::jobs::screen_catalogue;
use serde_json::{Map, Value};
use uuid::Uuid;

fn invalid(field: &str) -> Response {
    input::invalid(true, field, "Invalid value")
}
fn failed(e: sqlx::Error) -> Response {
    crate::ApiError::mobile(e).into_response()
}
fn conflict(code: &str, message: &str) -> Response {
    (
        StatusCode::CONFLICT,
        Json(json!({"error":{"code":code,"message":message}})),
    )
        .into_response()
}
fn refusal(code: &str, log: bool) -> Response {
    match code {
        "not_found" => not_found(if log {
            "Diary entry not found."
        } else {
            "Title not found."
        }),
        "not_added" => conflict(code, "This title is not in your Movies & TV. Add it first."),
        "episode_missing" => not_found("Episode not found."),
        "id_taken" => conflict(code, "That id is already in use."),
        "idempotency_key_reused" => {
            conflict(code, "This Idempotency-Key belongs to another request.")
        }
        "hidden_by_admin" => conflict(code, "This item was hidden by an administrator."),
        "movie_season" => input::invalid(true, "seasonNumber", "A film has no seasons"),
        _ => unavailable(),
    }
}
fn number(v: &Value, lo: i32, hi: i32, key: &str) -> Result<i32, Response> {
    v.as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .filter(|n| (lo..=hi).contains(n))
        .ok_or_else(|| invalid(key))
}
fn rating(v: &Value) -> Result<Value, Response> {
    if v.is_null() {
        return Ok(Value::Null);
    }
    let n = v.as_f64().ok_or_else(|| invalid("rating"))? * 2.;
    if n.fract() != 0. || !(1.0..=10.0).contains(&n) {
        return Err(invalid("rating"));
    }
    Ok(json!(n as i32))
}
fn check_status(kind: &str, status: &Value) -> Result<(), Response> {
    let allowed: &[&str] = if kind == "movie" {
        &["watchlist", "watched"]
    } else {
        &["watchlist", "watching", "finished", "paused", "dropped"]
    };
    if !allowed.contains(&status.as_str().unwrap_or("")) {
        return Err(input::invalid(
            true,
            "status",
            &format!("must be one of {} for this title", allowed.join(", ")),
        ));
    }
    Ok(())
}
fn episodes(f: &Map<String, Value>) -> Result<Value, Response> {
    let scope = f
        .get("scope")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("scope"))?;
    let watched = f
        .get("isWatched")
        .and_then(Value::as_bool)
        .ok_or_else(|| invalid("isWatched"))?;
    let date = f.get("watchedOn");
    if (watched && date.is_none())
        || date.is_some_and(|v| (!watched && !v.is_null()) || !diary::valid_field("watchedOn", v))
    {
        return Err(invalid("watchedOn"));
    }
    let n = number(
        f.get("seasonNumber")
            .ok_or_else(|| invalid("seasonNumber"))?,
        0,
        1000,
        "seasonNumber",
    )?;
    let mut d =
        json!({"seasonNumber":n,"through":scope=="up_to","watched":watched,"watchedOn":date});
    let ep = f.get("episodeNumber").filter(|v| !v.is_null());
    match (scope, ep) {
        ("season", None) => {}
        ("episode" | "up_to", Some(i)) => {
            d["episodeNumber"] = json!(number(i, 1, 10000, "episodeNumber")?)
        }
        ("season" | "episode" | "up_to", _) => return Err(invalid("episodeNumber")),
        _ => return Err(invalid("scope")),
    }
    Ok(d)
}
fn prepare(action: &str, f: &Map<String, Value>, query: &str) -> Result<Value, Response> {
    let get = |k: &str| f.get(k).ok_or_else(|| invalid(k));
    let mut d = json!({});
    let mut version = "version";
    match action {
        "watching.addTitle" | "watching.status" => {
            d["status"] = get("status")?.clone();
            if action == "watching.addTitle" {
                let kind = get("kind")?
                    .as_str()
                    .filter(|k| matches!(*k, "movie" | "tv"))
                    .ok_or_else(|| invalid("kind"))?;
                check_status(kind, &d["status"])?;
                number(get("tmdbId")?, 1, i32::MAX, "tmdbId")?;
                return Ok(d);
            }
        }
        "watching.editTitle" => {
            if let Some(r) = f.get("rating") {
                d["rating"] = rating(r)?;
            }
            if let Some(b) = f.get("isFavorite") {
                d["liked"] = json!(b.as_bool().ok_or_else(|| invalid("isFavorite"))?);
            }
            if let Some(v) = f.get("visibility") {
                d["visibility"] = json!(match v.as_str() {
                    Some("friends") => "followers",
                    Some("private") => "private",
                    Some("public") => "public",
                    _ => return Err(invalid("visibility")),
                });
            }
            if d == json!({}) {
                return Err(invalid("body"));
            }
        }
        "watching.markEpisodes" => d = episodes(f)?,
        "watching.rateSeason" => {
            d["rating"] = rating(get("rating")?)?;
            version = "ratingVersion";
        }
        "watching.deleteTitle" | "watching.deleteLog" => {
            return diary::delete_version(query).ok_or_else(|| invalid("version"));
        }
        "watching.log" => {
            d = diary::new_log(f).ok_or_else(|| invalid("body"))?;
            version = "titleVersion";
        }
        "watching.editLog" => {
            let season = f.get("seasonNumber");
            d = match diary::log_fields(f, false) {
                Some(v) => v,
                None if season.is_some()
                    && !["watchedOn", "rating", "isRewatch", "review", "tags"]
                        .iter()
                        .any(|k| f.contains_key(*k)) =>
                {
                    json!({})
                }
                _ => return Err(invalid("body")),
            };
            if let Some(n) = season {
                if !n.is_null() {
                    number(n, 0, 1000, "seasonNumber")?;
                }
                d["seasonNumber"] = n.clone();
            }
        }
        "watching.setPicks" => {
            let ids = get("titleIds")?
                .as_array()
                .filter(|a| a.len() <= 4)
                .ok_or_else(|| invalid("titleIds"))?;
            let mut picks = Vec::new();
            for v in ids {
                let id = v
                    .as_str()
                    .and_then(parse_uuid)
                    .filter(|id| !picks.contains(id))
                    .ok_or_else(|| invalid("titleIds"))?;
                picks.push(id);
            }
            return Ok(json!({"titleIds":picks}));
        }
        _ => return Err(unavailable()),
    }
    if let Some(n) = f.get(version).filter(|n| !n.is_null()) {
        d["expectedVersion"] = json!(number(n, 1, i32::MAX, version)?);
    }
    Ok(d)
}
struct Command<'a> {
    actor: &'a str,
    action: &'a str,
    id: Uuid,
    d: Value,
    season: i32,
    kind: &'a str,
    receipt: (Uuid, String),
}
impl Command<'_> {
    async fn save(&self, writer: &PgPool, probe: bool) -> Result<Value, Response> {
        let q = |s| {
            sqlx::query_scalar::<_, Value>(s)
                .persistent(*PREPARE)
                .bind(self.actor)
                .bind(Uuid::new_v4())
        };
        let mobile = |action: &'static str| {
            q("SELECT public.kamille_api_mobile_watching($1,$2,$3,$4,$5,$6,$7)")
                .bind(action)
                .bind(self.id)
                .bind(&self.d)
        };
        let extra = |action: &'static str| {
            q("SELECT public.kamille_api_app_watching($1,$2,$3,$4,$5,$6,$7)")
                .bind(action)
                .bind(self.id)
                .bind(&self.d)
        };
        let expected = self.d["expectedVersion"].as_i64().map(|n| n as i32);
        let log = matches!(self.action, "watching.editLog" | "watching.deleteLog");
        let query = if probe {
            extra("probe")
        } else {
            match self.action {
                "watching.addTitle" => mobile("add"),
                "watching.status" => mobile("status"),
                "watching.log" => mobile("log"),
                "watching.markEpisodes" => mobile("episodes"),
                "watching.editTitle" => {
                    q("SELECT public.kamille_api_patch_watch_entry($1,$2,$3,$4,$5,$6)")
                        .bind(self.id)
                        .bind(&self.d)
                }
                "watching.deleteTitle" => {
                    q("SELECT public.kamille_api_delete_watch_entry($1,$2,$3,$4,$5,$6)")
                        .bind(self.id)
                        .bind(expected)
                }
                "watching.rateSeason" => {
                    q("SELECT public.kamille_api_write_season_rating($1,$2,$3,$4,$5,$6,$7,$8)")
                        .bind(self.id)
                        .bind(self.season)
                        .bind(self.d["rating"].as_i64().map(|n| n as i32))
                        .bind(expected)
                }
                "watching.setPicks" => {
                    q("SELECT public.kamille_api_write_top_picks($1,$2,$3,$4,$5,$6)")
                        .bind(self.kind)
                        .bind(
                            serde_json::from_value::<Vec<Uuid>>(self.d["titleIds"].clone())
                                .map_err(|_| invalid("titleIds"))?,
                        )
                }
                "watching.editLog" if self.d.get("seasonNumber").is_some() => extra("subject"),
                "watching.editLog" | "watching.deleteLog" => {
                    let mut patch = self.d.clone();
                    patch.as_object_mut().unwrap().remove("expectedVersion");
                    q("SELECT public.kamille_api_write_watch_log($1,$2,$3,$4,$5,$6,$7,$8)")
                        .bind(if self.action == "watching.editLog" {
                            "update"
                        } else {
                            "delete"
                        })
                        .bind(self.id)
                        .bind(patch)
                        .bind(expected)
                }
                _ => return Err(unavailable()),
            }
        };
        query
            .bind(self.receipt.0)
            .bind(&self.receipt.1)
            .fetch_one(writer)
            .await
            .map_err(
                |e| match e.as_database_error().and_then(|e| e.code()).as_deref() {
                    Some("K0002") => refusal("idempotency_key_reused", log),
                    Some("K0004") => refusal("not_found", log),
                    Some("K0007") => invalid("titleIds"),
                    Some("22023") => invalid("body"),
                    _ => failed(e),
                },
            )
    }
    async fn check_title(&self, reader: &PgPool, native: &Catalogue) -> Result<(), Response> {
        let (kind,added)=sqlx::query_as::<_,(String,bool)>("SELECT t.kind, EXISTS(SELECT FROM public.watch_entries e WHERE e.title_id=t.id AND e.user_id=$2 AND e.deleted_at IS NULL) FROM public.screen_titles t WHERE t.id=$1").bind(self.id).bind(self.actor).persistent(*PREPARE).fetch_optional(reader).await.map_err(failed)?.ok_or_else(||refusal("not_found",false))?;
        match self.action {
            "watching.status" => return check_status(&kind, &self.d["status"]),
            "watching.log" if kind == "movie" && self.d.get("seasonNumber").is_some() => {
                return Err(refusal("movie_season", false));
            }
            "watching.markEpisodes" if kind == "movie" => {
                return Err(input::invalid(true, "scope", "A film has no episodes"));
            }
            "watching.rateSeason" if kind == "movie" => return Err(not_found("Season not found.")),
            "watching.markEpisodes" | "watching.rateSeason" => {}
            _ => return Ok(()),
        }
        if !added {
            return Err(refusal("not_added", false));
        }
        catalogue::ensure(reader, self.actor, native, self.id).await?;
        let exists=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM public.screen_seasons WHERE title_id=$1 AND season_number=$2)").bind(self.id).bind(self.season).persistent(*PREPARE).fetch_one(reader).await.map_err(failed)?;
        if !exists {
            return Err(not_found("Season not found."));
        }
        let end = self.season as u64;
        let start = if self.d["through"] == true && end > 0 {
            1
        } else {
            end
        };
        screens::episodes(
            reader,
            native,
            self.actor,
            self.id,
            &(start..=end).collect::<Vec<_>>(),
        )
        .await
        .map_err(api_error)
    }
}
async fn current(reader: &PgPool, user: &User, id: Uuid, log: bool) -> Result<Response, Response> {
    let res = if log {
        match kamille_watching::diary_entry(reader, &user.id, id).await {
            Ok(Some(entry)) => Ok(Json(entry).into_response()),
            Ok(None) => Ok(not_found("Diary entry not found.")),
            Err(error) => Err(ApiError::mobile(error)),
        }
    } else {
        screen_titles::single(reader, &user.id, &id.to_string(), View::Detail, true).await
    }
    .map_err(IntoResponse::into_response)?;
    if res.status() == StatusCode::NO_CONTENT {
        return Err(unavailable());
    }
    if !res.status().is_success() {
        return Err(res);
    }
    Ok(res)
}
pub(super) async fn run<const KEY: bool, const BODY: bool>(
    reader: &PgPool,
    writer: &PgPool,
    user: &User,
    native: &Catalogue,
    action: &str,
    params: &Params,
    input: AppInput<KEY, BODY>,
) -> Result<Response, Response> {
    let f = &input.fields;
    let mut d = prepare(action, f, &input.query)?;
    let log = matches!(action, "watching.editLog" | "watching.deleteLog");
    let id = match action {
        "watching.log" => d
            .as_object_mut()
            .unwrap()
            .remove("titleId")
            .and_then(|x| x.as_str().and_then(parse_uuid))
            .ok_or_else(|| invalid("titleId"))?,
        "watching.addTitle" | "watching.setPicks" => Uuid::nil(),
        _ => params
            .get("id")
            .and_then(|s| parse_uuid(s))
            .ok_or_else(|| refusal("not_found", log))?,
    };
    let kind = params.get("kind").map(String::as_str).unwrap_or("");
    if action == "watching.setPicks" && !matches!(kind, "movie" | "tv") {
        return Err(not_found("There is nothing at this address."));
    }
    let season = if action == "watching.rateSeason" {
        params
            .get("seasonNumber")
            .and_then(|raw| {
                raw.parse::<i32>()
                    .ok()
                    .filter(|i| (0..=1000).contains(i) && i.to_string() == *raw)
            })
            .ok_or_else(|| not_found("Season not found."))?
    } else {
        d["seasonNumber"].as_i64().unwrap_or(0) as i32
    };
    let mut cmd = Command {
        actor: &user.id,
        action,
        id,
        d,
        season,
        kind,
        receipt: input.receipt.ok_or_else(unavailable)?,
    };
    let preflight = matches!(
        action,
        "watching.addTitle"
            | "watching.rateSeason"
            | "watching.markEpisodes"
            | "watching.status"
            | "watching.log"
    );
    let mut result = if preflight {
        cmd.save(writer, true).await?
    } else {
        json!({})
    };
    if result == json!({}) {
        if action == "watching.addTitle" {
            let kind = f["kind"].as_str().ok_or_else(|| invalid("kind"))?;
            let tmdb = f["tmdbId"].as_i64().ok_or_else(|| invalid("tmdbId"))? as i32;
            cmd.id = match sqlx::query_scalar::<_, Uuid>(
                "SELECT id FROM public.screen_titles WHERE kind=$1 AND tmdb_id=$2",
            )
            .bind(kind)
            .bind(tmdb)
            .persistent(*PREPARE)
            .fetch_optional(reader)
            .await
            .map_err(failed)?
            {
                Some(id) => id,
                None => {
                    screens::check(reader, &user.id).await.map_err(api_error)?;
                    screen_catalogue::title(native, kind, tmdb, None)
                        .await
                        .map_err(|e| match e {
                            kamille_platform::catalogue::Error::Missing => {
                                refusal("not_found", false)
                            }
                            kamille_platform::catalogue::Error::Waited => {
                                Contract::App.busy(Repeat::Safe)
                            }
                            _ => unavailable(),
                        })?
                }
            };
        } else if preflight {
            cmd.check_title(reader, native).await?;
        }
        result = cmd.save(writer, false).await?;
    }
    if let Some(code) = result["code"].as_str() {
        if code == "not_aired" {
            return Err(conflict(
                code,
                if f.get("scope") == Some(&json!("episode")) {
                    "That episode has not aired yet."
                } else {
                    "No aired episodes to mark."
                },
            ));
        }
        if code == "version_conflict"
            || (code == "unexecuted"
                && (log || action == "watching.rateSeason")
                && cmd.d.get("expectedVersion").is_some())
        {
            let res = current(reader, user, cmd.id, log).await?;
            let bytes = to_bytes(res.into_body(), 8 * 1024 * 1024)
                .await
                .map_err(|_| unavailable())?;
            let current: Value = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
            return Err((StatusCode::CONFLICT,Json(json!({"error":{"code":"version_conflict","message":"This changed since you loaded it. Refresh and try again.","current":current}}))).into_response());
        }
        return Err(refusal(code, log));
    }
    let replay = result["replayed"].as_bool().ok_or_else(unavailable)?;
    let status = match (action, result["status"].as_u64()) {
        ("watching.deleteTitle" | "watching.deleteLog", Some(204)) => StatusCode::NO_CONTENT,
        ("watching.deleteTitle" | "watching.deleteLog", _) => return Err(unavailable()),
        ("watching.log" | "watching.addTitle" | "watching.status", Some(201)) => {
            StatusCode::CREATED
        }
        ("watching.log", _) => return Err(unavailable()),
        (_, Some(200)) => StatusCode::OK,
        _ => return Err(unavailable()),
    };
    if action == "watching.addTitle" {
        cmd.id = result["result"]["id"]
            .as_str()
            .and_then(parse_uuid)
            .ok_or_else(unavailable)?;
    } else if !result["result"].is_null() {
        return Err(unavailable());
    }
    let mut res = if status == StatusCode::NO_CONTENT {
        status.into_response()
    } else if action == "watching.setPicks" {
        crate::top_picks::picks(
            Some(Extension(Direct(writer.clone()))),
            State(reader.clone()),
            Extension(user.clone()),
        )
        .await
        .map_err(IntoResponse::into_response)?
    } else if action == "watching.log" {
        current(
            reader,
            user,
            cmd.d["id"]
                .as_str()
                .and_then(parse_uuid)
                .ok_or_else(unavailable)?,
            true,
        )
        .await?
    } else {
        if !log {
            catalogue::ensure(reader, &user.id, native, cmd.id).await?;
        }
        current(reader, user, cmd.id, log).await?
    };
    if res.status().is_success() {
        *res.status_mut() = status;
        if replay {
            res.headers_mut()
                .insert("idempotency-replayed", HeaderValue::from_static("true"));
        }
    }
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn app_fields_cannot_override_stored_commands() {
        let patch = json!({"rating":4.5,"visibility":"friends","isFavorite":false,"liked":true,"status":"watched","version":3,"expectedVersion":7});
        assert_eq!(
            prepare("watching.editTitle", patch.as_object().unwrap(), "").unwrap(),
            json!({"rating":9,"visibility":"followers","liked":false,"expectedVersion":3})
        );
        let mark = json!({"scope":"up_to","seasonNumber":2,"episodeNumber":4,"isWatched":true,"watchedOn":null,"through":false});
        assert_eq!(
            episodes(mark.as_object().unwrap()).unwrap(),
            json!({"seasonNumber":2,"episodeNumber":4,"watched":true,"watchedOn":null,"through":true})
        );
    }
    #[test]
    fn a_diary_change_names_the_version_it_expects() {
        let id = Uuid::new_v4();
        let entry = json!({"id":id,"titleId":id,"watchedOn":null,"titleVersion":4,"version":9});
        for (action, fields, expected) in [
            ("watching.log", entry, 4),
            (
                "watching.editLog",
                json!({"rating":1,"version":5,"titleVersion":9}),
                5,
            ),
        ] {
            let saved = prepare(action, fields.as_object().unwrap(), "").unwrap();
            assert_eq!(saved["expectedVersion"], expected);
        }
    }
    #[test]
    fn rejects_lost_dates_and_invalid_edits() {
        for invalid in [
            json!({"isWatched":true}),
            json!({"isWatched":false,"watchedOn":"2026-01-01"}),
            json!({"isWatched":true,"watchedOn":"2026-02-29"}),
            json!({"isWatched":false,"episodeNumber":2}),
        ] {
            let mut f = invalid.as_object().unwrap().clone();
            f.insert("scope".into(), json!("season"));
            f.insert("seasonNumber".into(), json!(1));
            assert!(episodes(&f).is_err());
        }
        assert!(
            prepare(
                "watching.editLog",
                json!({"seasonNumber":null,"rating":3.6})
                    .as_object()
                    .unwrap(),
                ""
            )
            .is_err()
        );
        assert!(
            prepare(
                "watching.editLog",
                json!({"seasonNumber":null}).as_object().unwrap(),
                ""
            )
            .is_ok()
        );
    }
}
