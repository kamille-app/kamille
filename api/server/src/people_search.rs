//! The caller authenticates and charges the shared search limit first, and
//! resolves a page with a picture, for both clients.
use axum::{
    Extension, Json,
    extract::{Query, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};

use crate::{
    ApiError, User, js_trim,
    pagination::{invalid, param},
};

/// What to search for, or nothing if it is too short. A space after the `@` stays until
/// the end and counts. The limit is in UTF-16 units, and a character that would go beyond
/// it is left out whole.
pub(crate) fn normalize(raw: &str) -> Option<String> {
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
    let mut text = text.to_lowercase();
    let mut units = 0;
    let end = text.char_indices().find(|(_, c)| {
        units += c.len_utf16();
        units > 60
    });
    if let Some((end, _)) = end {
        text.truncate(end);
    }
    let query = js_trim(&text);
    (query.encode_utf16().count() >= 2).then(|| query.to_owned())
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
        None => Vec::new(),
        Some(query) => find(&pool, &user.id, &query).await.map_err(|e| {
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
        assert_eq!(normalize(" @@@a "), None);
        assert_eq!(normalize("🌷").as_deref(), Some("🌷"));
        assert_eq!(
            normalize("\u{feff}@@  ZoË\t  Lin ").as_deref(),
            Some("zoë lin")
        );
        assert_eq!(normalize("A\u{85}B").as_deref(), Some("a\u{85}b"));
        let long = "x".repeat(60);
        assert_eq!(normalize(&format!("@  {long}")), Some("x".repeat(59)));
        // A character that the limit would cut in two is left out.
        for (x, end, kept) in [(58, "🌷y", "🌷"), (59, "🌷y", ""), (60, "🌷", "")] {
            let x = "x".repeat(x);
            assert_eq!(normalize(&format!("{x}{end}")), Some(format!("{x}{kept}")));
        }
    }
}
