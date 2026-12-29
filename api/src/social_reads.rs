//! Lists visible to the signed-in participant. The views expose only outgoing
//! blocks and pending requests. Bun resolves avatars for the entire page.
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    ApiError, User,
    nutrition::js_trim,
    pagination::{decode_cursor, encode_cursor, invalid, is_timestamp, param},
};

// Only the direct web transport supplies this marker and resolves a full
// page of visible avatars. The gateway and mobile contracts still defer.
#[derive(Clone, Copy)]
pub(crate) struct Direct;

type Params = Vec<(String, String)>;

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/social/profile/{username}", get(profile))
        .route("/api/profile/address", get(address))
        .route("/api/social/blocks", get(blocks))
        .route("/api/v1/blocked-people", get(blocks))
        .route("/api/social/friend-requests", get(web_requests))
        .route("/api/v1/friend-requests", get(mobile_requests))
}

#[derive(FromRow)]
pub(crate) struct Card {
    pub(crate) user_id: String,
    pub(crate) display_name: String,
    pub(crate) trim_name: bool,
    pub(crate) has_picture: bool,
    pub(crate) friends: i64,
    pub(crate) relationship: String,
    pub(crate) public: bool,
    pub(crate) bio: Option<String>,
    pub(crate) location: Option<String>,
    pub(crate) website: Option<String>,
    pub(crate) has_workouts: bool,
}

pub(crate) async fn card(
    pool: &PgPool,
    viewer: Option<&str>,
    username: &str,
) -> Result<Option<Card>, ApiError> {
    if !(3..=30).contains(&username.len())
        || !username
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
    {
        return Ok(None);
    }
    sqlx::query_as::<_,Card>(
        r#"WITH blocked AS (
            SELECT blocked_id AS id FROM user_blocks WHERE blocker_id=$1
            UNION SELECT blocker_id FROM user_blocks WHERE blocked_id=$1
        )
        SELECT u.user_id,u.display_name,u.trim_name,u.has_picture,
          (SELECT count(*) FROM public.kamille_api_friends f WHERE f.owner_id=u.user_id AND NOT EXISTS (SELECT FROM blocked b WHERE b.id=f.user_id)) AS friends,
          CASE WHEN u.user_id=$1 THEN 'self'
            WHEN EXISTS(SELECT FROM public.kamille_api_friends f WHERE f.owner_id=$1 AND f.user_id=u.user_id) THEN 'friends'
            WHEN EXISTS(SELECT FROM public.kamille_api_requests r WHERE r.viewer_id=$1 AND r.user_id=u.user_id AND r.direction='received') THEN 'incoming'
            WHEN EXISTS(SELECT FROM public.kamille_api_requests r WHERE r.viewer_id=$1 AND r.user_id=u.user_id AND r.direction='sent') THEN 'requested'
            ELSE 'none' END AS relationship,
          coalesce(s.profile_visibility='public',false) AS public,
          CASE WHEN s.profile_visibility='public' OR u.user_id=$1 THEN s.bio END AS bio,
          CASE WHEN s.profile_visibility='public' OR u.user_id=$1 THEN s.location END AS location,
          CASE WHEN s.profile_visibility='public' OR u.user_id=$1 THEN s.website END AS website,
          EXISTS(SELECT FROM activities a WHERE a.user_id=u.user_id AND a.status='active' AND a.deleted_at IS NULL) AS has_workouts
        FROM public.kamille_api_profile_cards u LEFT JOIN user_social_settings s USING (user_id)
        WHERE u.username=$2 AND NOT EXISTS (SELECT FROM blocked b WHERE b.id=u.user_id)"#
    ).bind(viewer).bind(username).persistent(*crate::database::PREPARE)
    .fetch_optional(pool).await.map_err(|e|ApiError::database(e,"Failed to get profile"))
}

// The private profile card visible before a request is accepted contains
// neither personal settings nor activities. Friends and owners may require
// additional GitHub data. Keep them on the gateway for now.
async fn profile(
    State(pool): State<PgPool>,
    Extension(viewer): Extension<User>,
    axum::extract::Path(username): axum::extract::Path<String>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let missing = || {
        (
            StatusCode::NOT_FOUND,
            Json(json!({"error":"User not found"})),
        )
            .into_response()
    };
    let row = card(&pool, Some(&viewer.id), &username).await?;
    let Some(r) = row else {
        return Ok(missing());
    };
    if r.has_picture
        || matches!(r.relationship.as_str(), "self" | "friends")
        || (r.public
            && (r.has_workouts
                || param(&params, "limit").is_some()
                || param(&params, "cursor").is_some()))
    {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let name = if r.trim_name {
        js_trim(&r.display_name)
    } else {
        &r.display_name
    };
    let mut card = json!({
        "user":{"id":r.user_id,"username":username,"displayName":name,"avatarUrl":null},
        "settings":{"visibility":"private"},
        "counts":{"friends":r.friends},
        "viewerState":{"isOwner":false,"relationship":r.relationship,"canViewActivities":r.public}
    });
    if r.public {
        card["settings"] =
            json!({"visibility":"public","bio":r.bio,"location":r.location,"website":r.website});
        card["activities"] = json!([]);
        card["hasMore"] = json!(false);
    }
    Ok(Json(card).into_response())
}

pub(crate) async fn address_name(
    pool: &PgPool,
    viewer: Option<&str>,
    id: &str,
) -> Result<Option<String>, ApiError> {
    sqlx::query_scalar::<_, String>(
        "SELECT n.username FROM public.kamille_api_friend_names n
          WHERE n.user_id = $2
            AND NOT EXISTS (SELECT 1 FROM user_blocks
                 WHERE (blocker_id=$1 AND blocked_id=$2) OR (blocker_id=$2 AND blocked_id=$1))
            AND ($1=$2 OR (n.username <> '' AND (
              EXISTS (SELECT 1 FROM user_social_settings WHERE user_id=$2 AND profile_visibility='public')
              OR EXISTS (SELECT 1 FROM public.kamille_api_friends WHERE owner_id=$1 AND user_id=$2)
            )))"
    ).bind(viewer).bind(id).persistent(*crate::database::PREPARE)
     .fetch_optional(pool).await.map_err(|e|ApiError::database(e,"Failed to find profile"))
}

// Never reveal the username of a blocked or inaccessible account. The
// gateway still resolves public requests without a session.
async fn address(
    State(pool): State<PgPool>,
    Extension(viewer): Extension<User>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let missing = || {
        (
            StatusCode::NOT_FOUND,
            Json(json!({"error":"User not found"})),
        )
            .into_response()
    };
    let Some(id) = param(&params, "id")
        .filter(|s| !s.contains('\0') && (1..=128).contains(&s.encode_utf16().count()))
    else {
        return Ok(missing());
    };
    let name = address_name(&pool, Some(&viewer.id), id).await?;
    Ok(match name {
        Some(username) => Json(json!({"username":username})).into_response(),
        // The name projection omits users who haven't selected a username.
        // Only the owner can distinguish one from a missing account.
        None if id == viewer.id => StatusCode::NO_CONTENT.into_response(),
        None => missing(),
    })
}

#[derive(FromRow)]
pub(crate) struct Person {
    pub(crate) user_id: String,
    pub(crate) username: Option<String>,
    name: String,
    first_name: Option<String>,
    last_name: Option<String>,
    pub(crate) has_picture: bool,
}

impl Person {
    // The website's request list uses muse/format.displayName. The other
    // three lists use friends.friendDisplayName, with two more fallbacks.
    pub(crate) fn display_name(&self, web_request: bool) -> String {
        if let (Some(first), Some(last)) = (&self.first_name, &self.last_name)
            && !first.is_empty()
            && !last.is_empty()
        {
            let both = format!("{first} {last}");
            let name = js_trim(&both);
            if web_request || !name.is_empty() {
                return name.to_owned();
            }
        }
        if web_request || !self.name.is_empty() {
            return self.name.clone();
        }
        self.username
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("Unknown User")
            .to_owned()
    }

    pub(crate) fn mobile(&self) -> Value {
        json!({"id": self.user_id, "username": self.username,
               "displayName": self.display_name(false), "avatarUrl": null})
    }
}

// parseLimit uses parseInt(value, 10), accepts a leading + and ignores any
// trailing text. Saturate as we parse to handle an arbitrarily long prefix.
pub(crate) fn web_limit(params: &Params) -> usize {
    let raw = js_trim(param(params, "limit").unwrap_or_default());
    let limit = raw
        .strip_prefix('+')
        .unwrap_or(raw)
        .bytes()
        .take_while(u8::is_ascii_digit)
        .fold(0usize, |n, b| (10 * n + usize::from(b - b'0')).min(100));
    if limit == 0 { 20 } else { limit }
}

type Page<T> = (usize, Option<(String, T)>);

pub(crate) fn mobile_page<T>(
    params: &Params,
    decode: impl FnOnce(&str) -> Option<(String, T)>,
    mut issues: Vec<Value>,
) -> Result<Page<T>, Vec<Value>> {
    let raw = param(params, "limit").unwrap_or("20");
    let limit = raw.parse::<usize>().ok().filter(|n| {
        raw.len() <= 3 && raw.bytes().all(|b| b.is_ascii_digit()) && (1..=100).contains(n)
    });
    if limit.is_none() {
        issues.push(json!({"path":"limit","message":"limit must be from 1 to 100"}));
    }
    let cursor = param(params, "cursor");
    let after = cursor.and_then(decode);
    if cursor.is_some() && after.is_none() {
        issues
            .push(json!({"path":"cursor","message":"cursor must be a nextCursor from this list"}));
    }
    match limit {
        Some(n) if issues.is_empty() => Ok((n, after)),
        _ => Err(issues),
    }
}

fn web_position(raw: &str) -> Option<(String, String)> {
    let mut parts = raw.split('_');
    let (time, id) = (parts.next()?, parts.next()?);
    (is_timestamp(time) && !id.is_empty() && !id.contains('\0')).then(|| (time.into(), id.into()))
}

// Unlike a request ID, a blocked user's ID can be arbitrary text.
fn block_position(raw: &str) -> Option<(String, String)> {
    let bytes = URL_SAFE_NO_PAD.decode(raw).ok()?;
    let [list, time, id]: [String; 3] = serde_json::from_slice(&bytes).ok()?;
    (list == "blocked-people"
        && is_timestamp(&time)
        && !id.contains('\0')
        && encode_cursor(&list, &time, &id) == raw)
        .then_some((time, id))
}

#[derive(FromRow)]
struct Block {
    #[sqlx(flatten)]
    person: Person,
    blocked_at: String,
    position: String,
}

pub(crate) async fn blocks(
    direct: Option<Extension<crate::social_reads::Direct>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    uri: Uri,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let mobile = uri.path().starts_with("/api/v1/");
    let (limit, after) = if mobile {
        match mobile_page(&params, block_position, Vec::new()) {
            Ok(page) => page,
            Err(issues) => return Ok(invalid(issues)),
        }
    } else {
        (
            web_limit(&params),
            param(&params, "cursor").and_then(web_position),
        )
    };
    let (time, id) = after.unzip();
    let mut rows = sqlx::query_as::<_, Block>(
        r#"SELECT user_id, username, name, first_name, last_name, has_picture,
                  to_char(created_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS blocked_at,
                  to_char(created_at, 'YYYY-MM-DD HH24:MI:SS.US') AS position
             FROM public.kamille_api_blocks
            WHERE viewer_id = $1
              AND ($2::text IS NULL OR created_at < $2::text::timestamp
                   OR (created_at = $2::text::timestamp AND user_id > $3))
            ORDER BY created_at DESC, user_id
            LIMIT $4"#,
    )
    .bind(&user.id)
    .bind(time)
    .bind(id)
    .bind(limit as i64 + 1)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(|e| {
        if mobile {
            ApiError::mobile(e)
        } else {
            ApiError::database(e, "Failed to list blocked people")
        }
    })?;
    let next = (rows.len() > limit).then(|| {
        let row = &rows[limit - 1];
        if mobile {
            encode_cursor("blocked-people", &row.position, &row.person.user_id)
        } else {
            format!("{}_{}", row.position, row.person.user_id)
        }
    });
    rows.truncate(limit);
    if direct.is_none() && rows.iter().any(|row| row.person.has_picture) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let items: Vec<_> = rows.iter().map(|row| {
        let p = &row.person;
        if mobile {
            json!({"user":p.mobile(), "blockedAt":row.blocked_at})
        } else {
            json!({"userId":p.user_id, "username":p.username, "displayName":p.display_name(false),
                   "avatarUrl":null, "blockedAt":row.blocked_at})
        }
    }).collect();
    let key = if mobile { "items" } else { "people" };
    Ok(Json(json!({(key): items, "nextCursor": next})).into_response())
}

#[derive(FromRow)]
struct Request {
    #[sqlx(flatten)]
    person: Person,
    id: Uuid,
    direction: String,
    created_at: String,
    position: String,
}

pub(crate) async fn web_requests(
    direct: Option<Extension<crate::social_reads::Direct>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    // Like listPendingRequests without newestFirst, apply the website limit
    // independently to each direction, with no ordering or cursor.
    let rows = sqlx::query_as::<_, Request>(
        r#"SELECT r.id, r.direction, r.user_id, r.username, r.name, r.first_name, r.last_name, r.has_picture,
                  to_char(r.created_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS created_at,
                  to_char(r.created_at, 'YYYY-MM-DD HH24:MI:SS.US') AS position
             FROM (VALUES ('received'), ('sent')) AS d(direction)
             CROSS JOIN LATERAL (
               SELECT q.id, q.direction, q.user_id, q.username, q.name, q.first_name,
                      q.last_name, q.has_picture, q.created_at
                 FROM public.kamille_api_requests q
                WHERE q.viewer_id = $1 AND q.direction = d.direction LIMIT $2
             ) r"#,
    )
    .bind(&user.id)
    .bind(web_limit(&params) as i64)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to list friend requests"))?;
    let mut incoming = Vec::new();
    let mut outgoing = Vec::new();
    for row in rows {
        let p = row.person;
        if direct.is_none() && p.has_picture {
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        let list = if row.direction == "received" {
            &mut incoming
        } else {
            &mut outgoing
        };
        list.push(
            json!({"id":row.id, "userId":p.user_id, "username":p.username,
                 "displayName":p.display_name(true), "avatarUrl":null,
                 "status":"pending", "createdAt":row.created_at}),
        );
    }
    Ok(Json(json!({"incoming":incoming,"outgoing":outgoing})).into_response())
}

pub(crate) async fn mobile_requests(
    direct: Option<Extension<Direct>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let direction = param(&params, "direction");
    let mut issues = Vec::new();
    if !matches!(direction, None | Some("received" | "sent")) {
        issues
            .push(json!({"path":"direction","message":"direction must be one of received, sent"}));
    }
    let (limit, after) =
        match mobile_page(&params, |raw| decode_cursor("friend-requests", raw), issues) {
            Ok(page) => page,
            Err(issues) => return Ok(invalid(issues)),
        };
    let (time, id) = after.unzip();
    let mut rows = sqlx::query_as::<_, Request>(
        r#"SELECT id, direction, user_id, username, name, first_name, last_name, has_picture,
                  to_char(created_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS created_at,
                  to_char(created_at, 'YYYY-MM-DD HH24:MI:SS.US') AS position
             FROM public.kamille_api_requests
            WHERE viewer_id = $1 AND ($2::text IS NULL OR direction = $2)
              AND ($3::text IS NULL OR (created_at, id) < ($3::text::timestamp, $4::uuid))
            ORDER BY created_at DESC, id DESC
            LIMIT $5"#,
    )
    .bind(&user.id)
    .bind(direction)
    .bind(time)
    .bind(id)
    .bind(limit as i64 + 1)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(ApiError::mobile)?;
    let next = (rows.len() > limit).then(|| {
        let row = &rows[limit - 1];
        encode_cursor("friend-requests", &row.position, &row.id.to_string())
    });
    rows.truncate(limit);
    if direct.is_none() && rows.iter().any(|row| row.person.has_picture) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let items: Vec<_> = rows.iter().map(|row| {
        json!({"direction":row.direction,"user":row.person.mobile(),"createdAt":row.created_at})
    }).collect();
    Ok(Json(json!({"items":items,"nextCursor":next})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_cursors_preserve_text_and_are_list_specific() {
        let stamp = "2026-12-05 06:07:08.123456";
        let id = "a_user";
        let cursor = encode_cursor("blocked-people", stamp, id);
        assert_eq!(block_position(&cursor), Some((stamp.into(), id.into())));
        assert!(block_position(&encode_cursor("friend-requests", stamp, id)).is_none());
        assert!(block_position(&encode_cursor("blocked-people", stamp, "a\0b")).is_none());
        assert_eq!(
            web_position(&format!("{stamp}_{id}")),
            Some((stamp.into(), "a".into()))
        );
    }

    #[test]
    fn website_parses_a_decimal_prefix_and_clamps_it() {
        let limit = |s: &str| web_limit(&vec![("limit".into(), s.into())]);
        assert_eq!(limit("\u{feff}+05x"), 5);
        assert_eq!(limit("-2"), 20);
        assert_eq!(limit("0.5"), 20);
        assert_eq!(limit(&"9".repeat(400)), 100);
    }

    #[test]
    fn only_web_requests_can_display_an_empty_name() {
        let person = Person {
            user_id: "a".into(),
            username: Some("abc".into()),
            name: String::new(),
            first_name: Some(" ".into()),
            last_name: Some(" ".into()),
            has_picture: false,
        };
        assert_eq!(person.display_name(true), "");
        assert_eq!(person.display_name(false), "abc");
    }
}
