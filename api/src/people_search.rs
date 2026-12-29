//! Bun authenticates and charges the shared search limit before delegation.
//! A page with a picture is resolved entirely by Bun, on both clients.
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};

use crate::{
    ApiError, User,
    nutrition::js_trim,
    pagination::{invalid, param},
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/social/search", get(search))
        .route("/api/v1/people", get(search))
}

// Match normalizePeopleQuery, including the single space that can remain
// after @ removal until the final trim. JS slices UTF-16 before that trim.
pub(crate) fn normalize(raw: &str) -> Result<Option<String>, std::string::FromUtf16Error> {
    let mut text = String::new();
    for c in js_trim(raw).trim_start_matches('@').chars() {
        if (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}' {
            if !text.ends_with(' ') {
                text.push(' ');
            }
        } else {
            text.push(c);
        }
    }
    let units = text
        .to_lowercase()
        .encode_utf16()
        .take(60)
        .collect::<Vec<_>>();
    let truncated = String::from_utf16(&units)?;
    let query = js_trim(&truncated);
    Ok((query.encode_utf16().count() >= 2).then(|| query.to_owned()))
}

#[derive(FromRow)]
struct Hit {
    user_id: String,
    username: String,
    display_name: String,
    has_picture: bool,
    tied: bool,
    visibility: String,
    relationship: String,
}

impl Hit {
    fn item(self, mobile: bool) -> Value {
        let user = json!({
            "id": self.user_id, "username": self.username,
            "displayName": self.display_name, "avatarUrl": null
        });
        if mobile {
            let relationship = match self.relationship.as_str() {
                "requested" => "request_sent",
                "incoming" => "request_received",
                other => other,
            };
            json!({"user": user, "relationship": relationship})
        } else {
            json!({
                "user": user, "settings": {"visibility": self.visibility},
                "viewerState": {"isOwner": false, "relationship": self.relationship}
            })
        }
    }
}

pub(crate) async fn search(
    direct: Option<Extension<crate::social_reads::Direct>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    uri: Uri,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let mobile = uri.path().starts_with("/api/v1/");
    let raw = param(&params, "q").unwrap_or_default();
    if mobile && raw.contains('\0') {
        return Ok(invalid(vec![
            json!({"path": "q", "message": "q must be ordinary text"}),
        ]));
    }
    let rows = match normalize(&raw.replace('\0', "")) {
        // A split surrogate has no UTF-8 representation. Leave encoding to Bun.
        Err(_) => return Ok(StatusCode::NO_CONTENT.into_response()),
        Ok(None) => Vec::new(),
        Ok(Some(query)) => find(&pool, &user.id, &query).await.map_err(|e| {
            if mobile {
                ApiError::mobile(e)
            } else {
                ApiError::database(e, "Failed to search people")
            }
        })?,
    };
    if direct.is_none() && rows.iter().any(|row| row.has_picture || row.tied) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let items: Vec<_> = rows.into_iter().map(|row| row.item(mobile)).collect();
    Ok(Json(if mobile {
        json!({"items": items, "nextCursor": null})
    } else {
        json!({"people": items})
    })
    .into_response())
}

async fn find(pool: &PgPool, viewer: &str, query: &str) -> Result<Vec<Hit>, sqlx::Error> {
    // Filter both directions before ranking. A ninth row detects a legacy
    // case collision at the cutoff, where Bun has no deterministic tie-break.
    sqlx::query_as::<_, Hit>(
        r#"WITH candidates AS (
             SELECT user_id, username, display_name, has_picture,
                    lower(username) AS un, lower(display_name) AS fn
               FROM public.kamille_api_people_search
              WHERE user_id <> $1
                AND user_id NOT IN (SELECT blocked_id FROM public.user_blocks WHERE blocker_id = $1)
                AND user_id NOT IN (SELECT blocker_id FROM public.user_blocks WHERE blocked_id = $1)
           ), scored AS (
             SELECT *, greatest(
               CASE WHEN un = $2 THEN 1.0::real
                    WHEN strpos(un, $2) = 1 OR fn = $2 THEN 0.9::real
                    WHEN strpos(' ' || fn, ' ' || $2) > 0 THEN 0.85::real
                    WHEN strpos(un, $2) > 0 OR strpos(fn, $2) > 0 THEN 0.7::real
                    ELSE 0::real END,
               similarity(un, $2), word_similarity($2, un),
               similarity(fn, $2), word_similarity($2, fn)
             ) AS score FROM candidates
           ), ranked AS (
             SELECT * FROM scored WHERE score >= 0.3
              ORDER BY score DESC, length(un), un LIMIT 9
           ), page AS (
             SELECT *, count(*) OVER (PARTITION BY score, un) > 1 AS tied
               FROM ranked ORDER BY score DESC, length(un), un LIMIT 8
           )
           SELECT p.user_id, p.username, coalesce(nullif(p.display_name, ''), p.username) AS display_name,
                  p.has_picture, p.tied,
                  CASE WHEN s.profile_visibility = 'public' THEN 'public' ELSE 'private' END AS visibility,
                  CASE WHEN EXISTS (SELECT FROM public.kamille_api_friends f
                                     WHERE f.owner_id = $1 AND f.user_id = p.user_id) THEN 'friends'
                       WHEN EXISTS (SELECT FROM public.kamille_api_requests r
                                     WHERE r.viewer_id = $1 AND r.user_id = p.user_id
                                       AND r.direction = 'received') THEN 'incoming'
                       WHEN EXISTS (SELECT FROM public.kamille_api_requests r
                                     WHERE r.viewer_id = $1 AND r.user_id = p.user_id
                                       AND r.direction = 'sent') THEN 'requested'
                       ELSE 'none' END AS relationship
             FROM page p LEFT JOIN public.user_social_settings s ON s.user_id = p.user_id
            ORDER BY p.score DESC, length(p.un), p.un"#,
    )
    .bind(viewer)
    .bind(query)
    .persistent(*crate::database::PREPARE)
    .fetch_all(pool)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalization_uses_javascript_whitespace_and_utf16() {
        assert_eq!(normalize(" @@@a ").unwrap(), None);
        assert_eq!(normalize("🌷").unwrap().as_deref(), Some("🌷"));
        assert_eq!(
            normalize("\u{feff}@@  ZoË\t  Lin ").unwrap().as_deref(),
            Some("zoë lin")
        );
        assert_eq!(normalize("A\u{85}B").unwrap().as_deref(), Some("a\u{85}b"));
        let long = "x".repeat(60);
        assert_eq!(
            normalize(&format!("@  {long}")).unwrap(),
            Some("x".repeat(59))
        );
        assert!(normalize(&format!("{}🌷", "x".repeat(59))).is_err());
    }
}
