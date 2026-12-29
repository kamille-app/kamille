//! One snapshot for permission, page, and count. Named lists never reveal
//! the date of someone else's friendship, even through a paging cursor.
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};

use crate::{
    ApiError, User,
    mobile::not_found,
    nutrition::js_trim,
    pagination::{encode_cursor, invalid, is_timestamp, param},
    social_reads::{Person, mobile_page, web_limit},
};

type Params = Vec<(String, String)>;

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/social/friends", get(own))
        .route("/api/v1/friends", get(own))
        .route("/api/social/friends/{username}", get(named))
        .route("/api/v1/profiles/{username}/friends", get(named))
}

pub(crate) async fn own(
    direct: Option<Extension<crate::social_reads::Direct>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    uri: Uri,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    list(
        direct.is_some(),
        &pool,
        &user.id,
        uri.path().starts_with("/api/v1/"),
        None,
        &params,
    )
    .await
}

pub(crate) async fn named(
    direct: Option<Extension<crate::social_reads::Direct>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(name): Path<String>,
    uri: Uri,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    list(
        direct.is_some(),
        &pool,
        &user.id,
        uri.path().starts_with("/api/v1/"),
        Some(&name),
        &params,
    )
    .await
}

fn web_offset(raw: &str) -> i64 {
    // parseInt(value, 10), then Number.isInteger and a one-million cap.
    let raw = js_trim(raw);
    let raw = raw.strip_prefix('+').unwrap_or(raw);
    let digits = raw.bytes().take_while(u8::is_ascii_digit).count();
    raw[..digits]
        .parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
        .map_or(0, |n| (n as i64).min(1_000_000))
}

fn own_cursor(raw: &str) -> Option<(String, String)> {
    let bytes = URL_SAFE_NO_PAD.decode(raw).ok()?;
    let [tag, time, id]: [String; 3] = serde_json::from_slice(&bytes).ok()?;
    (tag == "friends"
        && is_timestamp(&time)
        && !id.contains('\0')
        && encode_cursor(&tag, &time, &id) == raw)
        .then_some((time, id))
}

fn profile_cursor(offset: i64) -> String {
    URL_SAFE_NO_PAD.encode(json!(["profile-friends", offset.to_string()]).to_string())
}

fn profile_position(raw: &str) -> Option<(String, i64)> {
    let bytes = URL_SAFE_NO_PAD.decode(raw).ok()?;
    let [tag, text]: [String; 2] = serde_json::from_slice(&bytes).ok()?;
    let offset = text.parse::<i64>().ok()?;
    (tag == "profile-friends" && (1..=999_999).contains(&offset) && profile_cursor(offset) == raw)
        .then_some((text, offset))
}

fn missing(mobile: bool) -> Response {
    if mobile {
        not_found("Profile not found.")
    } else {
        ApiError::not_found("Not found").into_response()
    }
}

#[derive(FromRow)]
struct Friend {
    #[sqlx(flatten)]
    person: Person,
    total: i64,
    since: Option<String>,
    position: Option<String>,
    relationship: String,
}

async fn list(
    direct: bool,
    pool: &PgPool,
    viewer: &str,
    mobile: bool,
    name: Option<&str>,
    params: &Params,
) -> Result<Response, ApiError> {
    let named = name.is_some();
    let (limit, offset, after) = if !mobile {
        (
            web_limit(params),
            web_offset(param(params, "offset").unwrap_or("")),
            None,
        )
    } else if named {
        match mobile_page(params, profile_position, Vec::new()) {
            Ok((n, at)) => (n, at.map_or(0, |(_, offset)| offset), None),
            Err(issues) => return Ok(invalid(issues)),
        }
    } else {
        match mobile_page(params, own_cursor, Vec::new()) {
            Ok((n, at)) => (n, 0, at),
            Err(issues) => return Ok(invalid(issues)),
        }
    };
    let lookup = name.filter(|n| !mobile || *n != "me");
    let lower = lookup.map(|n| {
        if mobile {
            n.to_lowercase()
        } else {
            n.to_owned()
        }
    });
    if let Some(n) = &lower
        && (!(3..=30).contains(&n.len())
            || !n
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-')))
    {
        return Ok(missing(mobile));
    }

    let (time, id) = after.unzip();
    // Resolve an exact match first, *then* check blocks. Searching for a
    // different spelling after a block could reveal the hidden profile.
    // An allowed but empty page has a single row with a null position.
    let mut rows = sqlx::query_as::<_, Friend>(
        r#"WITH target AS (
             SELECT CASE WHEN $2::text IS NULL THEN $1::text ELSE (
               SELECT user_id FROM public.kamille_api_friend_names
                WHERE username = $2 OR ($3::boolean AND lower(username) = $4)
                ORDER BY (username = $2) DESC, username LIMIT 1
             ) END AS owner_id
           ), blocked AS (
             SELECT user_id FROM public.kamille_api_blocks WHERE viewer_id = $1
             UNION ALL
             SELECT viewer_id FROM public.kamille_api_blocks WHERE user_id = $1
           ), allowed AS (
             SELECT owner_id FROM target t
              WHERE t.owner_id = $1 OR (t.owner_id NOT IN (SELECT user_id FROM blocked)
                AND EXISTS (SELECT FROM public.kamille_api_friends f
                             WHERE f.owner_id = $1 AND f.user_id = t.owner_id))
           ), visible AS NOT MATERIALIZED (
             SELECT f.* FROM public.kamille_api_friends f JOIN allowed USING (owner_id)
              WHERE f.user_id NOT IN (SELECT user_id FROM blocked)
           ), page AS (
             SELECT * FROM visible
              WHERE ($5::text IS NULL OR since < $5::text::timestamp
                OR (since = $5::text::timestamp AND user_id > $6))
              ORDER BY since DESC, user_id LIMIT $7 OFFSET $8
           )
           SELECT (SELECT count(*) FROM visible) AS total, coalesce(p.user_id,'') AS user_id,
                  p.username, coalesce(p.name,'') AS name, p.first_name, p.last_name,
                  coalesce(p.has_picture,false) AS has_picture,
                  to_char(p.since,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS since,
                  to_char(p.since,'YYYY-MM-DD HH24:MI:SS.US') AS position,
                  CASE WHEN NOT $9::boolean THEN 'friends'
                       WHEN p.user_id = $1 THEN 'self'
                       WHEN EXISTS (SELECT FROM public.kamille_api_friends f
                              WHERE f.owner_id = $1 AND f.user_id = p.user_id) THEN 'friends'
                       WHEN EXISTS (SELECT FROM public.kamille_api_requests r
                              WHERE r.viewer_id = $1 AND r.user_id = p.user_id AND r.direction = 'received')
                            THEN CASE WHEN $3 THEN 'request_received' ELSE 'incoming' END
                       WHEN EXISTS (SELECT FROM public.kamille_api_requests r
                              WHERE r.viewer_id = $1 AND r.user_id = p.user_id AND r.direction = 'sent')
                            THEN CASE WHEN $3 THEN 'request_sent' ELSE 'requested' END
                       ELSE 'none' END AS relationship
             FROM allowed LEFT JOIN page p ON true ORDER BY p.since DESC, p.user_id"#,
    )
    .bind(viewer)
    .bind(lookup)
    .bind(mobile)
    .bind(lower)
    .bind(time)
    .bind(id)
    .bind(limit as i64 + i64::from(mobile))
    .bind(offset)
    .bind(named)
    .persistent(*crate::database::PREPARE)
    .fetch_all(pool)
    .await
    .map_err(|e| {
        if mobile {
            ApiError::mobile(e)
        } else {
            ApiError::database(e, "Failed to list friends")
        }
    })?;

    let Some(first) = rows.first() else {
        return Ok(missing(mobile));
    };
    let total = first.total;
    if first.position.is_none() {
        rows.clear();
    }
    let next = if rows.len() <= limit {
        None
    } else if named {
        Some(profile_cursor(offset + limit as i64))
    } else {
        let last = &rows[limit - 1];
        last.position
            .as_ref()
            .map(|at| encode_cursor("friends", at, &last.person.user_id))
    };
    // loadFriendsOf resolves avatars before the mobile profile handler
    // removes its lookahead row. The owner's own list slices first.
    let avatar_count = if named { rows.len() } else { limit };
    if !direct
        && rows
            .iter()
            .take(avatar_count)
            .any(|row| row.person.has_picture)
    {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    rows.truncate(limit);
    let items: Vec<Value> = rows.into_iter().map(|row| {
        let p = row.person;
        match (mobile, named) {
            (true, true) => json!({"user":p.mobile(), "relationship":row.relationship}),
            (true, false) => json!({"user":p.mobile(), "friendsSince":row.since}),
            (false, true) => json!({"id":p.user_id, "username":p.username, "displayName":p.display_name(false),
                                    "avatarUrl":null, "relationship":row.relationship}),
            (false, false) => json!({"userId":p.user_id, "username":p.username, "displayName":p.display_name(false),
                                     "avatarUrl":null, "since":row.since}),
        }
    }).collect();
    Ok(Json(if mobile {
        json!({"items":items, "totalCount":total, "nextCursor":next})
    } else {
        json!({"friends":items, "total":total})
    })
    .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mobile_cursors_cannot_be_reused_across_lists() {
        let own = encode_cursor("friends", "2026-01-02 00:00:00.123456", "text-id");
        assert!(own_cursor(&own).is_some());
        assert!(profile_position(&own).is_none());
        assert!(own_cursor(&profile_cursor(1)).is_none());
        assert_eq!(
            profile_position(&profile_cursor(999_999)).unwrap().1,
            999_999
        );
        assert!(profile_position(&profile_cursor(1_000_000)).is_none());
        assert!(profile_position(&profile_cursor(0)).is_none());
    }

    #[test]
    fn web_offset_uses_the_leading_decimal_integer() {
        assert_eq!(web_offset(" +15.4suffix"), 15);
        assert_eq!(web_offset("-2"), 0);
        assert_eq!(web_offset("1000001"), 1_000_000);
        assert_eq!(web_offset(&"9".repeat(400)), 0);
    }
}
