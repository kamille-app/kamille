//! Share visibility checks and the two independent page boundaries with
//! the website. Project the mobile fields before resolving private images.
use super::*;
use crate::{
    app_zone,
    feed_reactions::update_key,
    js_trim,
    json::{iso_millis, rows},
    pagination::{cursor_issue, invalid, limit, param},
    picture_id,
    public::social::{feed, profiles},
};
use chrono::{Days, NaiveDate};
use kamille_platform::files;

fn nonempty(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}

fn link(item: &Value) -> Value {
    json!({"name":item["name"],"spotifyUrl":item["url"]})
}

fn song(s: &Value) -> Value {
    json!({"title":s["name"],"spotifyUrl":s["url"],"imageUrl":s["image"],
        "album":s["album"].is_object().then(||link(&s["album"])),
        "artists":rows(&s["artists"]).iter().map(link).collect::<Vec<_>>(),
        "addedAt":s["addedAt"],"expiresAt":s["expiresAt"].as_i64().and_then(iso_millis)})
}

fn project(r: &Value, viewer: &str) -> Option<Value> {
    let author = nonempty(&r["authorName"])
        .or_else(|| nonempty(&r["authorUsername"]))
        .unwrap_or("Unknown User");
    let review = nonempty(&r["review"]).filter(|s| !js_trim(s).is_empty());
    let raw = r["id"].as_str()?;
    let (kind, id, stamp, content) = match r["type"].as_str() {
        None if r.get("startTime").is_some() => (
            "workout",
            format!("workout:{raw}"),
            &r["startTime"],
            json!({
                "workoutId":raw,"title":r["title"],"sport":r["sport"],"source":r["providerSlug"].as_str().unwrap_or("manual"),
                "startedAt":r["startTime"],"durationSeconds":r["durationSec"],"distanceMeters":r["distanceM"],"elevationGainMeters":r["elevationGainM"],
                "routePolyline":nonempty(&r["routePolyline"]),"whoop":(r["userId"]==viewer && r["whoop"].is_object()).then(||json!({"recoveryPercent":r["whoop"]["recoveryScore"],"strain":r["whoop"]["strain"]}))
            }),
        ),
        Some("book") => (
            "book",
            raw.to_owned(),
            &r["sortAt"],
            json!({
                "event":r["event"],"title":r["title"],"authors":nonempty(&r["authors"]),"coverUrl":r["coverUrl"],
                "coverId":nonempty(&r["coverUrl"]).map(picture_id),"rating":r["rating"],"review":review,"reviewHasSpoilers":r["reviewHasSpoilers"]
            }),
        ),
        Some("watch") => {
            let episodes = r["event"] == "episodes";
            (
                "watch",
                raw.to_owned(),
                &r["sortAt"],
                json!({
                    "event":if episodes{"episodes"}else{"watched"},"kind":r["kind"],"title":r["title"],"year":r["year"],
                    "posterUrl":r["posterUrl"],"posterId":nonempty(&r["posterUrl"]).map(picture_id),
                    "seasonNumber":r["seasonNumber"],"episodeCount":episodes.then_some(&r["episodeCount"]),"episodeLabel":r["episodeLabel"],
                    "rating":r["rating"],"isFavorite":r["liked"],"isRewatch":r["rewatch"],"review":review
                }),
            )
        }
        Some("playlist") => {
            let p = &r["playlist"];
            (
                "music",
                raw.to_owned(),
                &r["sortAt"],
                json!({
                    "event":if p["id"]=="liked-songs"{"songs_liked"}else{"playlist_songs_added"},
                    "playlist":{"name":p["name"],"spotifyUrl":p["url"],"imageUrl":p["image"]},
                    "songCount":r["songCount"],"songs":rows(&r["songs"]).iter().map(song).collect::<Vec<_>>(),
                    "expiresAt":r["expiresAt"].as_i64().and_then(iso_millis)
                }),
            )
        }
        Some("github") => {
            let monday = r["monday"].as_str()?.parse::<NaiveDate>().ok()?;
            let c = &r["counts"];
            (
                "github_week",
                raw.to_owned(),
                &r["sortAt"],
                json!({
                    "startDate":monday,"endDate":monday.checked_add_days(Days::new(6))?,
                    "totals":{"commits":c["commits"],"pullRequestsOpened":c["prsOpened"],"pullRequestsMerged":c["prsMerged"],
                        "reviews":c["reviews"],"comments":c["comments"],"issuesOpened":c["issuesOpened"]}
                }),
            )
        }
        _ => return None,
    };
    Some(
        json!({"type":kind,"id":id,"isOwn":r["userId"]==viewer,"postedAt":stamp,"day":r["day"],
        "author":{"id":r["userId"],"displayName":author,"username":r["authorUsername"],"avatarUrl":null},
        "likeCount":r["likesCount"],"commentCount":r["commentsCount"],"isLiked":r["didUserLike"],"content":content}),
    )
}

fn issue() -> Response {
    invalid(vec![cursor_issue()])
}

pub(super) async fn read(
    reader: &PgPool,
    writer: &PgPool,
    viewer: &str,
    action: &str,
    params: &Params,
    query: &str,
) -> Result<Response, Response> {
    let single = action == "social.post";
    let q: Vec<_> = url::form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect();
    let mut issues = vec![];
    let n = if single { 1 } else { limit(&q, &mut issues) };
    if !issues.is_empty() {
        return Err(invalid(issues));
    }
    let cursor = param(&q, "cursor");
    let zone = app_zone(reader, viewer, &q).await?;
    let missing = || not_found("Post not found.");
    let (mut workouts, mut updates, next) = match action {
        "social.feed" => {
            if cursor == Some("") {
                return Err(issue());
            }
            let (c, p) = feed::Cursor::decode(cursor).map_err(|_| issue())?;
            feed::select(reader, writer, viewer, n, c, p)
                .await
                .map_err(unread)?
        }
        "social.profilePosts" => {
            let after = cursor
                .map(|v| profiles::Cursor::decode(v).ok_or_else(issue))
                .transpose()?;
            let owner = mobile_social::post_owner(
                reader,
                viewer,
                params.get("username").ok_or_else(missing)?,
            )
            .await?;
            let mut page = profiles::activities(
                writer,
                Some(viewer),
                Some(owner["id"].as_str().ok_or_else(unavailable)?),
                after.as_ref(),
                n,
            )
            .await
            .map_err(unread)?;
            let next = if page.len() > n {
                Some(
                    profiles::Cursor::from_row(&page[n - 1])
                        .map_err(unread)?
                        .encode(),
                )
            } else {
                None
            };
            let items = page
                .iter_mut()
                .take(n)
                .map(|r| {
                    let mut item = r["item"].take();
                    item["authorName"] = owner["displayName"].clone();
                    item["authorUsername"] = owner["username"].clone();
                    item
                })
                .collect();
            (items, vec![], next)
        }
        _ => {
            let key = params
                .get("postId")
                .ok_or_else(missing)?
                .to_ascii_lowercase();
            if let Some(id) = workout(&key) {
                let item = sqlx::query_scalar::<_, Option<Value>>(
                    "SELECT public.kamille_api_app_post($1,$2)",
                )
                .bind(viewer)
                .bind(id)
                .persistent(*PREPARE)
                .fetch_one(writer)
                .await
                .map_err(|e| unread(ApiError::mobile(e)))?
                .ok_or_else(missing)?;
                (vec![item], vec![], None)
            } else {
                let key = update_key(&key).ok_or_else(missing)?;
                let media = feed::updates(reader, writer, viewer, None, None, Some(&key))
                    .await
                    .map_err(unread)?;
                (vec![], media, None)
            }
        }
    };
    feed::enrich(reader, viewer, &zone, &mut workouts, &mut updates)
        .await
        .map_err(unread)?;
    if !workouts.is_empty() {
        let stamps: Vec<_> = workouts.iter().map(|w| w["startTime"].as_str()).collect();
        let days=sqlx::query_scalar::<_,Option<NaiveDate>>("SELECT (s::timestamptz AT TIME ZONE $2)::date FROM unnest($1::text[]) WITH ORDINALITY t(s,i) ORDER BY i")
        .bind(stamps).bind(&zone).persistent(*PREPARE).fetch_all(reader).await.map_err(|e|unread(ApiError::mobile(e)))?;
        for (item, day) in workouts.iter_mut().zip(days) {
            item["day"] = json!(day)
        }
    }
    let signer = Writer(Some(writer.clone()));
    let mut items = vec![];
    for row in workouts.iter().chain(&updates) {
        let mut post = project(row, viewer).ok_or_else(unavailable)?;
        if post["type"] == "book" {
            files::book_cover(signer.0.as_ref(), viewer, &mut post["content"]).await
        }
        items.push(post)
    }
    if action == "social.feed" {
        items.sort_by(|a, b| {
            ["day", "postedAt", "id"]
                .into_iter()
                .map(|k| b[k].as_str().cmp(&a[k].as_str()))
                .find(|c| !c.is_eq())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }
    let out = if single {
        items.pop().ok_or_else(missing)?
    } else {
        json!({"items":items,"nextCursor":next})
    };
    pictures::resolve(&signer, viewer, Json(out).into_response())
        .await
        .map_err(unread)
}
