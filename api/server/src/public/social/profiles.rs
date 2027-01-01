use super::*;
use crate::{
    feed_page::Position,
    js_trim,
    pagination::param,
    public::{Access, Bucket},
};
use axum::{
    extract::{Path, Query},
    http::{HeaderMap, header},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use std::net::IpAddr;

// Public profile requests can be signed out. Apply the same read quota to
// authenticated visitors as the protected web router does.
struct Visitor {
    viewer: Option<String>,
    cookies: HeaderMap,
}
impl Visitor {
    async fn load(
        access: Access,
        ip: IpAddr,
        headers: &HeaderMap,
    ) -> Result<Result<Self, Response>, ApiError> {
        let session = access
            .identity
            .session_for_request(headers, false, false)
            .await
            .map_err(|_| unavailable())?;
        let (viewer, cookies) = session
            .map(|(s, h, _)| (Some(s.user_id), h))
            .unwrap_or_default();
        let bucket = viewer
            .as_ref()
            .map(|id| Bucket::Read(id.clone()))
            .unwrap_or(Bucket::SignedOut(ip));
        if let Some(wait) = access.limits.hit(bucket) {
            return Ok(Err(Contract::Web.limited(wait)));
        }
        Ok(Ok(Self { viewer, cookies }))
    }
    fn response(self, value: Value) -> Response {
        let mut response = Json(value).into_response();
        response.headers_mut().extend(self.cookies);
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("private, no-store"),
        );
        response.headers_mut().insert(
            "cross-origin-resource-policy",
            header::HeaderValue::from_static("same-origin"),
        );
        response
    }
}

fn missing() -> ApiError {
    ApiError::Web(StatusCode::NOT_FOUND, "User not found")
}
pub(in crate::public) async fn address(
    State(access): State<Access>,
    Extension(reader): Extension<PgPool>,
    Extension(ip): Extension<IpAddr>,
    Query(params): Query<Vec<(String, String)>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let visit = match Visitor::load(access, ip, &headers).await? {
        Ok(v) => v,
        Err(r) => return Ok(r),
    };
    let id = param(&params, "id")
        .filter(|s| !s.contains('\0') && (1..=128).contains(&s.encode_utf16().count()))
        .ok_or_else(missing)?;
    let name = social_reads::address_name(&reader, visit.viewer.as_deref(), id).await?;
    if name.is_none() && visit.viewer.as_deref() != Some(id) {
        return Err(missing());
    }
    Ok(visit.response(json!({"username":name})))
}

pub(in crate::public) async fn profile(
    State(access): State<Access>,
    Extension(reader): Extension<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(ip): Extension<IpAddr>,
    Path(username): Path<String>,
    Query(params): Query<Vec<(String, String)>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let visit = match Visitor::load(access, ip, &headers).await? {
        Ok(v) => v,
        Err(r) => return Ok(r),
    };
    let viewer = visit.viewer.as_deref();
    let r = social_reads::card(&reader, viewer, &username)
        .await?
        .ok_or_else(missing)?;
    let writer = writer.0.as_ref().ok_or_else(unavailable)?;
    let is_owner = r.relationship == "self";
    let friend = r.relationship == "friends";
    let can_read = is_owner || friend || r.public;
    let image = if r.has_picture {
        avatars(
            writer,
            viewer.unwrap_or(""),
            std::slice::from_ref(&r.user_id),
            false,
        )
        .await?
        .remove(&r.user_id)
    } else {
        None
    };
    let name = if r.trim_name {
        js_trim(&r.display_name)
    } else {
        &r.display_name
    };
    let mut card = json!({
        "user":{"id":r.user_id,"username":username,"displayName":name,"avatarUrl":image},
        "settings":{"visibility":"private"},
        "counts":{"friends":r.friends},
        "viewerState":{"isOwner":is_owner,"relationship":viewer.map(|_|r.relationship),"canViewActivities":can_read}
    });
    if r.public || is_owner {
        card["settings"] = json!({"visibility":if r.public{"public"}else{"private"},"bio":r.bio,"location":r.location,"website":r.website});
    }
    if (is_owner || friend)
        && let Some(totals) = github(&reader, &r.user_id).await?
    {
        card["github"] = totals;
    }
    if (is_owner || friend) && crate::public::travel::shared(&reader, &r.user_id).await? {
        card["travel"] = json!(true);
    }
    if can_read {
        let limit = social_reads::web_limit(&params);
        let position = param(&params, "cursor")
            .filter(|s| !s.is_empty())
            .map(|s| Cursor::decode(s).ok_or_else(invalid_cursor))
            .transpose()?;
        let mut rows =
            activities(writer, viewer, Some(&r.user_id), position.as_ref(), limit).await?;
        let more = rows.len() > limit;
        rows.truncate(limit);
        if more {
            let last = rows.last().ok_or_else(unavailable)?;
            card["nextCursor"] = json!(Cursor::from_row(last)?.encode());
        }
        card["activities"] = Value::Array(rows.iter_mut().map(|r| r["item"].take()).collect());
        card["hasMore"] = json!(more);
    }
    Ok(visit.response(card))
}

pub(super) fn invalid_cursor() -> ApiError {
    ApiError::Web(StatusCode::BAD_REQUEST, "Invalid cursor")
}
#[derive(Deserialize, Serialize)]
pub(in crate::public) struct Cursor {
    s: Option<String>,
    c: String,
    i: String,
}
impl Cursor {
    pub(in crate::public) fn from_row(row: &Value) -> Result<Self, ApiError> {
        Ok(Self {
            s: row["start"].as_str().map(str::to_owned),
            c: row["created"].as_str().ok_or_else(unavailable)?.to_owned(),
            i: row["item"]["id"]
                .as_str()
                .ok_or_else(unavailable)?
                .to_owned(),
        })
    }
    pub(in crate::public) fn encode(&self) -> String {
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(self).expect("string cursor"))
    }
    pub(in crate::public) fn decode(raw: &str) -> Option<Position> {
        let cursor: Self = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(raw).ok()?).ok()?;
        if cursor.encode() != raw {
            return None;
        }
        Position::canonical(cursor.s, cursor.c, &cursor.i)
    }
}

pub(in crate::public) async fn activities(
    writer: &PgPool,
    viewer: Option<&str>,
    owner: Option<&str>,
    position: Option<&Position>,
    limit: usize,
) -> Result<Vec<Value>, ApiError> {
    let value:Value=sqlx::query_scalar("SELECT public.kamille_api_social_activities($1,$2,$3::text::timestamp,$4::text::timestamp,$5,$6)")
        .bind(viewer).bind(owner).bind(position.and_then(|p|p.start.as_deref())).bind(position.map(|p|&p.created)).bind(position.map(|p|p.id))
        .bind(limit as i32).persistent(*PREPARE).fetch_one(writer).await.map_err(|e|ApiError::database(e,"Failed to list activities"))?;
    if let Value::Array(rows) = value {
        Ok(rows)
    } else {
        Err(unavailable())
    }
}

// Aggregate on the server. Repository names, account identity and private
// metadata must never be part of a viewer's response.
pub(crate) async fn github(reader: &PgPool, owner: &str) -> Result<Option<Value>, ApiError> {
    let result:Option<Value>=sqlx::query_scalar(r#"
        WITH calendar AS (
          SELECT (now() AT TIME ZONE coalesce((
            SELECT z.name FROM user_preferences p JOIN pg_timezone_names z ON lower(z.name)=lower(p.preferences->>'timezone')
             WHERE p.user_id=$1 LIMIT 1
          ),'UTC'))::date AS today
        ), windows AS (
          SELECT 'week' AS key,date_trunc('week',today)::date AS since,today FROM calendar
          UNION ALL SELECT 'last30Days',today-29,today FROM calendar
        ), totals AS (
          SELECT w.key, jsonb_build_object(
            'commits',coalesce(sum(g.count) FILTER(WHERE kind='commit'),0),
            'prsOpened',coalesce(sum(g.count) FILTER(WHERE kind='pr_opened'),0),
            'prsMerged',coalesce(sum(g.count) FILTER(WHERE kind='pr_merged'),0),
            'prsClosed',coalesce(sum(g.count) FILTER(WHERE kind='pr_closed'),0),
            'reviews',coalesce(sum(g.count) FILTER(WHERE kind='review'),0),
            'comments',coalesce(sum(g.count) FILTER(WHERE kind IN ('comment','review_comment')),0),
            'issuesOpened',coalesce(sum(g.count) FILTER(WHERE kind='issue_opened'),0)
          ) AS value,sum(g.count) AS count
          FROM windows w LEFT JOIN public.kamille_api_github_counts g ON g.user_id=$1 AND g.day BETWEEN w.since AND w.today
          WHERE EXISTS (SELECT FROM public.kamille_api_github_sharing WHERE user_id=$1 AND share_totals)
          GROUP BY w.key
        ) SELECT CASE WHEN sum(count)>0 THEN jsonb_object_agg(key,value) END FROM totals"#)
        .bind(owner).persistent(*PREPARE).fetch_one(reader).await.map_err(|e|ApiError::database(e,"Failed to load profile totals"))?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_cursor_is_canonical() {
        let id = "a0000000-0000-4000-8000-000000000001";
        let cursor = Cursor {
            s: None,
            c: "2026-04-03 12:34:56.123456".into(),
            i: id.into(),
        };
        assert!(Cursor::decode(&cursor.encode()).is_some());
        let wrong = URL_SAFE_NO_PAD.encode(format!(
            r#"{{"s":null,"c":"{}","i":"{id}","e":false}}"#,
            cursor.c
        ));
        assert!(Cursor::decode(&wrong).is_none());
    }
}
