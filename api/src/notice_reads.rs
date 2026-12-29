//! Reconcile missing notification subjects locally, retaining the original cursor even
//! when items have gone away. The private reader still delegates such pages.
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, SecondsFormat};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    ApiError, User,
    health_reads::app_origin,
    nutrition::js_trim,
    pagination::{invalid, param},
    watching::query_number,
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/notifications", get(list))
        .route("/api/v1/notifications", get(list))
}

fn web_limit(raw: &str) -> usize {
    let n = query_number(raw);
    if n >= 1.0 && n.fract() == 0.0 {
        n.min(50.0) as usize
    } else {
        20
    }
}

// A notification position is a JS Date and a UUID separated by a newline.
// Defer ambiguous encodings and JS-specific date syntax to the original decoder.
fn position(raw: &str) -> Result<Option<(String, Uuid)>, ()> {
    // Even a one-byte date, newline and UUID need 51 base64 characters.
    if raw.len() < 51 {
        return Ok(None);
    }
    let bytes = match URL_SAFE_NO_PAD.decode(raw.trim_end_matches('=')) {
        Ok(bytes) => bytes,
        Err(_) => return Err(()),
    };
    let decoded = String::from_utf8_lossy(&bytes);
    let Some((stamp, id)) = decoded.split_once('\n') else {
        return Ok(None);
    };
    if id.len() != 36 || stamp.is_empty() {
        return Ok(None);
    }
    let Ok(id) = Uuid::parse_str(id) else {
        return Ok(None);
    };
    let date = DateTime::parse_from_rfc3339(stamp).map_err(|_| ())?;
    let normalized = date.to_utc().to_rfc3339_opts(SecondsFormat::Millis, true);
    if stamp.len() != 24 || stamp.starts_with("0000") || stamp != normalized {
        return Err(());
    }
    Ok(Some((normalized, id)))
}

#[derive(FromRow)]
struct Notice {
    id: Uuid,
    kind: String,
    created_at: String,
    read_at: Option<String>,
    actor_id: Option<String>,
    actor_name: Option<String>,
    actor_username: Option<String>,
    has_picture: bool,
    accepted: bool,
    request_pending: Option<bool>,
    removed_comment: bool,
    activity_id: Option<Uuid>,
    activity_title: Option<String>,
    comment_id: Option<Uuid>,
    comment_body: Option<String>,
    check_status: Option<String>,
    previous_targets: Option<Value>,
    proposed_targets: Option<Value>,
    import_source: Option<String>,
    import_status: Option<String>,
    import_count: Option<Value>,
}

fn single_line(raw: &str) -> String {
    raw.split(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn excerpt(raw: &str) -> String {
    let text = single_line(raw);
    if text.chars().count() <= 140 {
        return text;
    }
    let short = text.chars().take(139).collect::<String>();
    format!("{}…", js_trim(&short))
}

fn check_body(previous: &Value, proposed: &Value) -> Option<String> {
    let kcal = |v: &Value| {
        let n = v["caloriesKcal"].as_f64()?.round();
        if !(0.0..=999999.0).contains(&n) {
            return None;
        }
        let n = n as u32;
        Some(if n < 1000 {
            format!("{n} kcal")
        } else {
            format!("{},{:03} kcal", n / 1000, n % 1000)
        })
    };
    let before = kcal(previous)?;
    let after = kcal(proposed)?;
    if before != after {
        return Some(format!("Suggested {after} a day, now {before}."));
    }
    for key in ["caloriesKcal", "proteinG", "carbsG", "fatG", "fiberG"] {
        if previous[key].as_f64()? != proposed[key].as_f64()? {
            return Some(format!(
                "Calories stay at {after} a day, with small macro changes."
            ));
        }
    }
    Some("Keeping your current targets is suggested.".into())
}

fn short_title(raw: &str) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    let title = single_line(raw);
    match title.grapheme_indices(true).nth(59) {
        Some((i, g)) if i + g.len() < title.len() => format!("{}…", js_trim(&title[..i])),
        _ => title,
    }
}

fn service(slug: &str) -> Option<&'static str> {
    Some(match slug {
        "hevy" => "Hevy",
        "strava" => "Strava",
        "hardcover" => "Hardcover",
        "github" => "GitHub",
        "google-calendar" => "Google Calendar",
        "whoop" => "Whoop",
        "todoist" => "Todoist",
        "spotify" => "Spotify",
        _ => return None,
    })
}

fn update_link(subject: &Value) -> Option<String> {
    let key = subject["key"].as_str()?;
    let parsed = crate::feed_reactions::update_key(key)?;
    (parsed == key).then(|| format!("/dashboard/feed?update={}", key.replace(':', "%3A")))
}

impl Notice {
    fn item(&self, origin: Option<&str>, subject: Option<&Value>) -> Option<Value> {
        if self.has_picture || self.actor_id.as_deref() == Some("") {
            return None;
        }
        let name = [self.actor_name.as_deref(), self.actor_username.as_deref()]
            .into_iter()
            .flatten()
            .map(single_line)
            .find(|s| !s.is_empty())
            .unwrap_or_else(|| "Someone".into());
        let actor = self.actor_id.as_ref().map(|id| {
            if origin.is_some() {
                json!({"id":id,"displayName":name,"username":self.actor_username,"avatarUrl":null})
            } else {
                json!({"name":name,"username":self.actor_username,"avatarUrl":null})
            }
        });
        let mut target = Value::Null;
        let mut action = None;
        let mut request = Value::Null;
        let mut body = None;
        let (kind, title, href) = match self.kind.as_str() {
            "follows" => {
                let username = self.actor_username.as_deref().map(js_trim).filter(|u| {
                    (3..=30).contains(&u.len())
                        && u.bytes().all(|c| {
                            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-')
                        })
                });
                if username.is_some() {
                    target = json!({"type":"profile","username":self.actor_username});
                }
                let text = if self.accepted {
                    "accepted your friend request"
                } else {
                    "connected with you"
                };
                (
                    "friend_accepted",
                    format!("{name} {text}"),
                    username.map(|u| format!("/u/{u}")),
                )
            }
            "followRequests" => {
                let pending = self.request_pending?;
                let id = self.actor_id.as_ref()?;
                target = json!({"type":"friend_requests"});
                action = Some(json!({"type":"friendRequest","userId":id,"pending":pending}));
                request = json!({"userId":id,"isPending":pending});
                (
                    "friend_request",
                    format!("{name} sent you a friend request"),
                    Some("/dashboard/settings/social#friend-requests".into()),
                )
            }
            "moderation" if self.removed_comment => {
                body = Some("A Kamille admin removed it.".into());
                ("moderation", "Your comment was removed".into(), None)
            }
            "moderation" => {
                let info = subject?;
                let link = info["activityId"]
                    .as_str()
                    .map(|id| format!("/dashboard/fitness/workouts/{id}"))
                    .or_else(|| update_link(info));
                let title = match info["outcome"].as_str()? {
                    "post_hidden" => {
                        body=Some("A Kamille admin made it private. It stays private until an admin lifts that. You can still see it.".into());
                        "Your post was hidden from other people"
                    }
                    "post_unhidden" => {
                        body=Some("A Kamille admin no longer keeps it private. It is private until you change that.".into());
                        "You can share your post again"
                    }
                    _ => return None,
                };
                ("moderation", title.into(), link)
            }
            "syncFailures" | "reconnectNeeded" => {
                let info = subject?;
                let slug = info["provider"].as_str()?;
                target = json!({"type":"connected_service","service":slug});
                let label = service(slug).unwrap_or(slug);
                if self.kind == "syncFailures" {
                    if service(slug).is_some() {
                        action = Some(json!({"type":"retrySync","provider":slug}));
                    }
                    (
                        "sync_failed",
                        format!("{label} sync failed"),
                        Some("/dashboard/integrations".into()),
                    )
                } else {
                    if info["reconnect"] != true {
                        return None;
                    }
                    let href = format!("/dashboard/integrations#{slug}");
                    action = Some(json!({"type":"reconnect","provider":slug,"href":href}));
                    if slug == "strava"
                        && let Some(day) = info["warnedAt"]
                            .as_str()
                            .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
                            .and_then(|t| t.to_utc().checked_add_days(chrono::Days::new(6)))
                    {
                        let date = day.format("%B %-d");
                        body = Some(format!(
                            "To keep your Strava activities in Kamille, connect Strava again before {date}. After that they are erased from Kamille. They stay on Strava."
                        ));
                    }
                    (
                        "reconnect_needed",
                        format!("{label} needs to be reconnected"),
                        Some(href),
                    )
                }
            }
            "likes" | "comments" => {
                let (what, href) = if let Some(info) = subject {
                    if let Some(link) = update_link(info) {
                        let what = match info["type"].as_str()? {
                            "github" => "GitHub week".into(),
                            "playlist" => "playlist update".into(),
                            "book" | "watch" => {
                                let title = short_title(info["title"].as_str().unwrap_or(""));
                                if title.is_empty() {
                                    "update".into()
                                } else {
                                    format!("update on {title}")
                                }
                            }
                            _ => return None,
                        };
                        (what, link)
                    } else {
                        let id = info["activityId"].as_str()?;
                        (
                            short_title(info["activityTitle"].as_str().unwrap_or("")),
                            format!("/dashboard/fitness/workouts/{id}"),
                        )
                    }
                } else {
                    let id = self.activity_id?;
                    let title = single_line(self.activity_title.as_deref().unwrap_or_default());
                    if title.chars().count() > 60 {
                        return None;
                    }
                    target = json!({"type":"post","postId":format!("workout:{id}"),"commentId":self.comment_id});
                    (title, format!("/dashboard/fitness/workouts/{id}"))
                };
                let what = if what.is_empty() { "workout" } else { &what };
                let (kind, verb) = if self.kind == "comments" {
                    let text = excerpt(match subject {
                        Some(info) => info["comment"].as_str().unwrap_or(""),
                        None => {
                            self.comment_id?;
                            self.comment_body.as_deref()?
                        }
                    });
                    if !text.is_empty() {
                        body = Some(text);
                    }
                    ("comment", "commented on")
                } else {
                    ("like", "liked")
                };
                (kind, format!("{name} {verb} your {what}"), Some(href))
            }
            "checkInReady" => {
                let title = if self.check_status.as_deref()? == "pending" {
                    body = check_body(
                        self.previous_targets.as_ref().unwrap_or(&Value::Null),
                        self.proposed_targets.as_ref().unwrap_or(&Value::Null),
                    );
                    if body.is_none() && subject.is_none() {
                        return None;
                    }
                    "Your weekly check-in is ready"
                } else {
                    "Weekly check-in reviewed"
                };
                target = json!({"type":"nutrition_check_in"});
                (
                    "check_in_ready",
                    title.into(),
                    Some("/dashboard/health?tab=strategy".into()),
                )
            }
            "importFinished" => {
                let (service, page, verb, noun) = match self.import_source.as_deref()? {
                    "goodreads" => ("Goodreads", "books", "Imported", "book"),
                    "storygraph" => ("StoryGraph", "books", "Imported", "book"),
                    "letterboxd" => ("Letterboxd", "movies", "Added", "movie"),
                    _ => return None,
                };
                let outcome = match self.import_status.as_deref()? {
                    "failed" => "failed",
                    "done" => {
                        if let Some(n) = self.import_count.as_ref().and_then(Value::as_f64)
                            && n >= 1.0
                            && n.fract() == 0.0
                        {
                            let plural = if n == 1.0 { "" } else { "s" };
                            body = Some(format!("{verb} {n} {noun}{plural}."));
                        }
                        "finished"
                    }
                    _ => return None,
                };
                target = json!({"type":page});
                (
                    "import_finished",
                    format!("Your {service} import {outcome}"),
                    Some(format!("/dashboard/{page}")),
                )
            }
            _ => return None,
        };
        if let Some(origin) = origin {
            if let Some(info) = subject
                && href.is_some()
                && matches!(kind, "moderation" | "like" | "comment")
            {
                let post = info["key"].as_str().map(str::to_string).or_else(|| {
                    info["activityId"]
                        .as_str()
                        .map(|id| format!("workout:{id}"))
                })?;
                target = json!({"type":"post","postId":post,"commentId":info["commentId"]});
            }
            return Some(
                json!({"id":self.id, "type":kind, "createdAt":self.created_at,
                "isRead":self.read_at.is_some(), "actor":actor,"title":title,"body":body,
                "target":target,"friendRequest":request,"webUrl":href.map(|h| format!("{origin}{h}"))}),
            );
        }
        let mut item = json!({"id":self.id,"kind":self.kind,"createdAt":self.created_at,
            "readAt":self.read_at,"actor":actor,"title":title,"href":href});
        if let Some(text) = body {
            item["body"] = json!(text);
        }
        if let Some(action) = action {
            item["action"] = action;
        }
        Some(item)
    }
}

pub(crate) async fn list(
    #[cfg(feature = "native-auth")] direct: Option<Extension<crate::public::Writer>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    uri: Uri,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let mobile = uri.path().starts_with("/api/v1/");
    let raw = param(&params, "limit").unwrap_or("20");
    let cursor = param(&params, "cursor");
    let after = match position(cursor.unwrap_or_default()) {
        Ok(after) => after,
        #[cfg(feature = "native-auth")]
        Err(()) if direct.is_some() => None,
        Err(()) => return Ok(StatusCode::NO_CONTENT.into_response()),
    };
    let limit = if mobile {
        let mut issues = Vec::new();
        let limit = raw.parse::<usize>().unwrap_or_default();
        if raw.len() > 3 || !raw.bytes().all(|b| b.is_ascii_digit()) || !(1..=100).contains(&limit)
        {
            issues.push(json!({"path":"limit","message":"limit must be from 1 to 100"}));
        }
        if cursor.is_some() && after.is_none() {
            issues.push(
                json!({"path":"cursor","message":"cursor must be a nextCursor from this list"}),
            );
        }
        if !issues.is_empty() {
            return Ok(invalid(issues));
        }
        limit
    } else {
        web_limit(raw)
    };
    let (time, id) = after.unzip();
    let error = |e| {
        if mobile {
            ApiError::mobile(e)
        } else {
            ApiError::database(e, "Failed to list notifications")
        }
    };
    let mut rows = sqlx::query_as::<_, Notice>(
        r#"WITH page AS (
             SELECT id, kind, created_at, read_at, actor_id, actor_name, actor_username,
                    has_picture, accepted, request_pending, removed_comment, activity_id,
                    comment_id, comment_body, check_in_id, import_source, import_status, import_count
               FROM public.kamille_api_notices
              WHERE user_id = $1 AND (NOT $2 OR in_app)
                AND ($3::text IS NULL OR (created_at, id) < ($3::text::timestamp, $4::uuid))
              ORDER BY created_at DESC, id DESC LIMIT $5
           )
           SELECT n.id, n.kind, n.actor_id, n.actor_name, n.actor_username, n.has_picture,
                  n.accepted, n.request_pending, n.removed_comment, n.activity_id,
                  a.title AS activity_title, n.comment_id, n.comment_body,
                  k.status AS check_status, k.previous_targets, k.proposed_targets,
                  n.import_source, n.import_status, n.import_count,
                  to_char(n.created_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS created_at,
                  to_char(n.read_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS read_at
             FROM page n
             LEFT JOIN public.activities a ON a.user_id = $1 AND a.id = n.activity_id
             LEFT JOIN public.nutrition_check_ins k ON k.user_id = $1 AND k.id = n.check_in_id
            ORDER BY n.created_at DESC, n.id DESC"#,
    )
    .bind(&user.id)
    .bind(mobile)
    .bind(time)
    .bind(id)
    .bind(limit as i64 + 1)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(error)?;
    let next = (rows.len() > limit).then(|| {
        let tail = &rows[limit - 1];
        URL_SAFE_NO_PAD.encode(format!("{}\n{}", tail.created_at, tail.id))
    });
    rows.truncate(limit);
    let origin = mobile.then(app_origin);
    #[cfg(not(feature = "native-auth"))]
    let avatars = std::collections::HashMap::<String, String>::new();
    #[cfg(feature = "native-auth")]
    let mut avatars = std::collections::HashMap::<String, String>::new();
    #[cfg(feature = "native-auth")]
    if let Some(Extension(writer)) = &direct {
        let ids = rows
            .iter()
            .filter(|n| n.has_picture)
            .filter_map(|n| n.actor_id.clone())
            .collect::<Vec<_>>();
        if !ids.is_empty() {
            avatars = crate::public::notifications::avatars(writer, &user.id, &ids, mobile).await?;
            for n in &mut rows {
                n.has_picture = false;
            }
        }
    }
    let rendered = rows
        .iter()
        .map(|n| n.item(origin.as_deref(), None))
        .collect::<Vec<_>>();
    #[cfg(feature = "native-auth")]
    let subjects: Value = if let Some(Extension(writer)) = &direct
        && rendered.iter().any(Option::is_none)
    {
        let ids = rows
            .iter()
            .zip(&rendered)
            .filter_map(|(n, item)| item.is_none().then_some(n.id))
            .collect::<Vec<_>>();
        let pool = writer.0.as_ref().ok_or(ApiError::Web(
            StatusCode::SERVICE_UNAVAILABLE,
            "Notifications unavailable",
        ))?;
        sqlx::query_scalar("SELECT public.kamille_api_notice_subjects($1,$2)")
            .bind(&user.id)
            .bind(ids)
            .persistent(*crate::database::PREPARE)
            .fetch_one(pool)
            .await
            .map_err(error)?
    } else {
        Value::Null
    };
    #[cfg(not(feature = "native-auth"))]
    let subjects = Value::Null;
    let mut items = Vec::with_capacity(rows.len());
    let mut omitted = Vec::new();
    for (n, item) in rows.iter().zip(rendered) {
        let Some(mut item) =
            item.or_else(|| n.item(origin.as_deref(), subjects.get(n.id.to_string())))
        else {
            if subjects.is_null() {
                return Ok(StatusCode::NO_CONTENT.into_response());
            }
            if n.read_at.is_none() {
                omitted.push(n.id);
            }
            continue;
        };
        if let Some(url) = n.actor_id.as_ref().and_then(|id| avatars.get(id)) {
            item["actor"]["avatarUrl"] = json!(url);
        }
        items.push(item);
    }
    #[cfg(feature = "native-auth")]
    if let Some(Extension(writer)) = &direct
        && !omitted.is_empty()
    {
        let unread =
            crate::public::notifications::mark(writer, &user, mobile, false, omitted).await?;
        return Ok(
            Json(json!({"items":items,"nextCursor":next,"unreadCount":unread})).into_response(),
        );
    }
    let unread: i32 = sqlx::query_scalar(
        "SELECT count(*)::int FROM public.kamille_api_notices
          WHERE user_id = $1 AND (NOT $2 OR in_app) AND read_at IS NULL",
    )
    .bind(&user.id)
    .bind(mobile)
    .persistent(*crate::database::PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(error)?;
    Ok(Json(json!({"items": items, "nextCursor": next, "unreadCount": unread})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_cap_keeps_graphemes_whole() {
        let compound = "👩‍💻";
        assert_eq!(short_title(&compound.repeat(60)), compound.repeat(60));
        assert_eq!(
            short_title(&compound.repeat(61)),
            format!("{}…", compound.repeat(59))
        );
    }

    #[test]
    fn cursor_preserves_milliseconds_and_accepts_non_rfc_uuid_versions() {
        let stamp = "2026-12-01T23:45:12.001Z";
        let id = "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa";
        let cursor = URL_SAFE_NO_PAD.encode(format!("{stamp}\n{id}"));
        assert_eq!(
            position(&cursor),
            Ok(Some((stamp.into(), Uuid::parse_str(id).unwrap())))
        );
        assert_eq!(position(&format!("{cursor}==")), position(&cursor));
        assert_eq!(position("bad"), Ok(None));
        assert_eq!(
            position(&URL_SAFE_NO_PAD.encode(format!("2026-12-01\n{id}"))),
            Err(())
        );
    }

    #[test]
    fn website_limits_follow_number_and_clamp_at_fifty() {
        assert_eq!(web_limit("0x10"), 16);
        assert_eq!(web_limit("1e2"), 50);
        assert_eq!(web_limit("2.5"), 20);
        assert_eq!(web_limit("2tail"), 20);
    }

    #[test]
    fn comments_use_code_points_and_js_whitespace() {
        assert_eq!(excerpt(" \u{feff} Hey\tthere\n"), "Hey there");
        assert_eq!(excerpt(&"🚲".repeat(141)), format!("{}…", "🚲".repeat(139)));
    }

    #[test]
    fn check_in_compares_unrounded_targets() {
        let before =
            json!({"caloriesKcal":2100, "proteinG":120,"carbsG":205,"fatG":60,"fiberG":22});
        let mut after = before.clone();
        assert_eq!(
            check_body(&before, &after).unwrap(),
            "Keeping your current targets is suggested."
        );
        after["proteinG"] = json!(120.1);
        assert_eq!(
            check_body(&before, &after).unwrap(),
            "Calories stay at 2,100 kcal a day, with small macro changes."
        );
        after["caloriesKcal"] = json!(2110.5);
        assert_eq!(
            check_body(&before, &after).unwrap(),
            "Suggested 2,111 kcal a day, now 2,100 kcal."
        );
    }
}
