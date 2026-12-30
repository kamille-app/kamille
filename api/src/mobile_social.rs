//! One post, a profile and the posts on it, for the app. Rust decides what
//! the viewer may see. Bun resolves pictures, GitHub totals and Whoop, and
//! reads the counts of a post, so none of those are readable here.
use crate::{
    ApiError, User, database::PREPARE, health_reads::app_origin, mobile::not_found,
    nutrition::js_trim,
};
use axum::{
    Extension, Json,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

/// The rules of `getActivityAccess`.
pub(crate) async fn workout_visible(
    pool: &PgPool,
    viewer: &str,
    id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (
           SELECT FROM public.activities a
             LEFT JOIN public.user_social_settings s ON s.user_id = a.user_id
            WHERE a.id = $2 AND a.status = 'active' AND a.deleted_at IS NULL
              AND (a.user_id = $1 OR (
                (a.provider_slug IS NULL OR a.provider_slug NOT IN ('strava', 'whoop'))
                AND NOT EXISTS (SELECT FROM public.user_blocks b
                  WHERE (b.blocker_id = $1 AND b.blocked_id = a.user_id)
                     OR (b.blocked_id = $1 AND b.blocker_id = a.user_id))
                AND a.visibility IN ('public', 'followers')
                AND ((a.visibility = 'public' AND s.profile_visibility = 'public')
                     OR EXISTS (SELECT FROM public.kamille_api_friends f
                                 WHERE f.owner_id = $1 AND f.user_id = a.user_id))
              )))",
    )
    .bind(viewer)
    .bind(id)
    .persistent(*PREPARE)
    .fetch_one(pool)
    .await
}

#[derive(FromRow)]
struct Person {
    user_id: String,
    username: Option<String>,
    display_name: Option<String>,
    trim_name: Option<bool>,
    has_picture: Option<bool>,
    relationship: String,
    public: bool,
    bio: Option<String>,
    location: Option<String>,
    website: Option<String>,
    friends: i64,
}

impl Person {
    fn is_close(&self) -> bool {
        matches!(self.relationship.as_str(), "self" | "friends")
    }
}

/// `me` is the account itself, also without a username. None for an address
/// that names nobody, and when a block is between the two.
async fn person(pool: &PgPool, viewer: &str, name: &str) -> Result<Option<Person>, ApiError> {
    let name = (name != "me").then_some(name);
    let lower = name.map(str::to_lowercase);
    if let Some(n) = &lower
        && !((3..=30).contains(&n.len())
            && n.bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-')))
    {
        return Ok(None);
    }
    // As findProfileUserAnyCase: settle which name is meant, and only then
    // check blocks. Another spelling must not take the place of someone hidden.
    sqlx::query_as::<_, Person>(
        "WITH target AS (
           SELECT CASE WHEN $2::text IS NULL THEN $1::text ELSE (
             SELECT c.user_id FROM public.kamille_api_profile_cards c
              WHERE lower(c.username) = $3 ORDER BY (c.username = $2) DESC, c.username LIMIT 1
           ) END AS id
         ), blocked AS (
           SELECT blocked_id AS id FROM public.user_blocks WHERE blocker_id = $1
           UNION ALL
           SELECT blocker_id FROM public.user_blocks WHERE blocked_id = $1
         )
         SELECT t.id AS user_id, u.username,
                coalesce(u.display_name,CASE WHEN me.first_name<>'' AND me.last_name<>''
                      THEN me.first_name||' '||me.last_name ELSE me.name END) AS display_name,
                coalesce(u.trim_name,me.first_name<>'' AND me.last_name<>'',false) AS trim_name,
                coalesce(u.has_picture,me.has_picture) AS has_picture,
                CASE WHEN t.id = $1 THEN 'self'
                     WHEN EXISTS (SELECT FROM public.kamille_api_friends f
                            WHERE f.owner_id = $1 AND f.user_id = t.id) THEN 'friends'
                     WHEN EXISTS (SELECT FROM public.kamille_api_requests r
                            WHERE r.viewer_id = $1 AND r.user_id = t.id AND r.direction = 'received')
                          THEN 'request_received'
                     WHEN EXISTS (SELECT FROM public.kamille_api_requests r
                            WHERE r.viewer_id = $1 AND r.user_id = t.id AND r.direction = 'sent')
                          THEN 'request_sent'
                     ELSE 'none' END AS relationship,
                coalesce(s.profile_visibility = 'public', false) AS public,
                CASE WHEN s.profile_visibility = 'public' OR t.id=$1 THEN nullif(s.bio, '') END AS bio,
                CASE WHEN s.profile_visibility = 'public' OR t.id=$1 THEN nullif(s.location, '') END AS location,
                CASE WHEN s.profile_visibility = 'public' OR t.id=$1 THEN nullif(s.website, '') END AS website,
                (SELECT count(*) FROM public.kamille_api_friends f
                  WHERE f.owner_id = t.id AND f.user_id NOT IN (SELECT id FROM blocked)) AS friends
           FROM target t
           LEFT JOIN public.kamille_api_profile_cards u ON u.user_id = t.id
           LEFT JOIN public.kamille_api_account_profile me ON me.user_id=$1 AND t.id=$1 AND u.user_id IS NULL
           LEFT JOIN public.user_social_settings s ON s.user_id = t.id
          WHERE t.id IS NOT NULL AND t.id NOT IN (SELECT id FROM blocked)",
    )
    .bind(viewer)
    .bind(name)
    .bind(lower)
    .persistent(*PREPARE)
    .fetch_optional(pool)
    .await
    .map_err(ApiError::mobile)
}

fn card(p: &Person, origin: &str) -> Option<Value> {
    // The owner and friends also get GitHub totals, which only Bun reads.
    if p.is_close() || p.has_picture != Some(false) {
        return None;
    }
    p.username.as_deref().filter(|n| !n.is_empty())?;
    present(p, origin)
}
fn present(p: &Person, origin: &str) -> Option<Value> {
    let username = p.username.as_deref().filter(|n| !n.is_empty());
    let stored = p.display_name.as_deref()?;
    let name = if p.trim_name? {
        js_trim(stored)
    } else {
        stored
    };
    Some(json!({
        "user": {
            "id": p.user_id, "username": username,
            "displayName": if name.is_empty() { username.unwrap_or("Unknown User") } else { name },
            "avatarUrl": null, "largeAvatarUrl": null,
        },
        "relationship": p.relationship,
        "visibility": if p.public { "public" } else { "friends" },
        "canViewPosts": p.public || p.is_close(),
        "bio": p.bio, "location": p.location, "website": p.website,
        "friendCount": p.friends,
        "github": null,
        "shareUrl": username.map(|username|format!("{origin}/u/{username}")),
    }))
}

pub(crate) async fn post_owner(pool: &PgPool, viewer: &str, name: &str) -> Result<Value, Response> {
    let Some(p) = person(pool, viewer, name)
        .await
        .map_err(|e| e.into_response())?
    else {
        return Err(not_found("Profile not found."));
    };
    if !p.is_close() && !p.public {
        return Err((StatusCode::FORBIDDEN,Json(json!({"error":{"code":"forbidden","message":"Only friends can see this profile's posts."}}))).into_response());
    }
    present(&p, &app_origin())
        .map(|mut v| v["user"].take())
        .ok_or_else(|| not_found("Profile not found."))
}

pub(crate) async fn profile(
    direct: Option<Extension<crate::social_reads::Direct>>,
    State(pool): State<PgPool>,
    Extension(viewer): Extension<User>,
    Path(name): Path<String>,
) -> Result<Response, ApiError> {
    let Some(p) = person(&pool, &viewer.id, &name).await? else {
        return Ok(not_found("Profile not found."));
    };
    if direct.is_some() {
        let Some(mut body) = present(&p, &app_origin()) else {
            return Ok(not_found("Profile not found."));
        };
        if p.is_close()
            && let Some(totals) = crate::public::social::github(&pool, &p.user_id).await?
        {
            let w = &totals["week"];
            let sum = [
                "commits",
                "prsOpened",
                "prsMerged",
                "prsClosed",
                "comments",
                "reviews",
                "issuesOpened",
            ]
            .iter()
            .filter_map(|k| totals["last30Days"][*k].as_i64())
            .sum::<i64>();
            body["github"] = json!({"thisWeek":{"commits":w["commits"],"pullRequestsOpened":w["prsOpened"],"pullRequestsMerged":w["prsMerged"],"reviews":w["reviews"],"comments":w["comments"],"issuesOpened":w["issuesOpened"]},"contributionsLast30Days":sum});
        }
        return Ok(Json(body).into_response());
    }
    Ok(match card(&p, &app_origin()) {
        Some(body) => Json(body).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stranger() -> Person {
        Person {
            user_id: "a".into(),
            username: Some("Sam_1".into()),
            display_name: Some(" Sam Lee ".into()),
            trim_name: Some(true),
            has_picture: Some(false),
            relationship: "none".into(),
            public: false,
            bio: None,
            location: None,
            website: None,
            friends: 2,
        }
    }

    #[test]
    fn only_a_stranger_without_a_picture_is_shown_from_here() {
        let origin = "https://site.example.test";
        let body = card(&stranger(), origin).unwrap();
        assert_eq!(body["user"]["displayName"], "Sam Lee");
        assert_eq!(body["shareUrl"], "https://site.example.test/u/Sam_1");
        assert_eq!(body["visibility"], "friends");
        assert_eq!(body["canViewPosts"], false);
        for relationship in ["self", "friends"] {
            let p = Person {
                relationship: relationship.into(),
                ..stranger()
            };
            assert!(card(&p, origin).is_none());
        }
        for has_picture in [None, Some(true)] {
            let p = Person {
                has_picture,
                ..stranger()
            };
            assert!(card(&p, origin).is_none());
        }
    }

    #[test]
    fn an_empty_name_is_replaced_by_the_username() {
        for (name, trim, shown) in [
            ("", false, "Sam_1"),
            ("  ", true, "Sam_1"),
            (" ", false, " "),
        ] {
            let p = Person {
                display_name: Some(name.into()),
                trim_name: Some(trim),
                ..stranger()
            };
            assert_eq!(card(&p, "").unwrap()["user"]["displayName"], shown);
        }
    }
}
