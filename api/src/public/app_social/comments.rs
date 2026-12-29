//! App posts include the parent key even when the corresponding web
//! operation only takes a comment ID. Keep that binding through the write.
use super::*;
use crate::{
    comment_reads::{Comment, position},
    feed_reactions::update_key,
    nutrition::js_trim,
    pagination::{encode_cursor, invalid},
    public::input,
};
use axum::extract::{Query, State};
use serde_json::Map;

fn post_missing() -> Response {
    not_found("Post not found.")
}
fn missing() -> Response {
    not_found("Comment not found.")
}
fn conflict(code: &str, msg: &str) -> Response {
    (
        StatusCode::CONFLICT,
        Json(json!({"error":{"code":code,"message":msg}})),
    )
        .into_response()
}
fn denied(delete: bool) -> Response {
    let verb = if delete { "delete" } else { "edit" };
    (StatusCode::FORBIDDEN,Json(json!({"error":{"code":"forbidden","message":format!("Only its author can {verb} a comment.")}}))).into_response()
}
pub(super) struct Context<'a> {
    pub reader: &'a PgPool,
    pub writer: &'a PgPool,
    pub user: &'a User,
    pub params: &'a Params,
}
impl Context<'_> {
    async fn subject(&self) -> Result<Value, Response> {
        let raw = self
            .params
            .get("postId")
            .ok_or_else(post_missing)?
            .to_ascii_lowercase();
        if let Some(activity) = workout(&raw) {
            return Ok(json!({"activityId":activity}));
        }
        let key = update_key(&raw).ok_or_else(post_missing)?;
        let mut d = json!({"updateKey":key});
        social::resolve_provider(self.reader, self.writer, &self.user.id, &mut d)
            .await
            .map_err(|e| match e {
                ApiError::Web(StatusCode::NOT_FOUND, _) => post_missing(),
                _ => unavailable(),
            })?;
        Ok(d)
    }
    async fn submit(
        &self,
        cmd: &str,
        data: &Value,
        receipt: Option<(Uuid, String)>,
    ) -> Result<Value, Response> {
        let (id, hash) = receipt.unzip();
        let result = sqlx::query_scalar::<_, Value>(
            "SELECT public.kamille_api_app_comment($1,$2,$3,$4,$5,$6)",
        )
        .bind(&self.user.id)
        .bind(Uuid::new_v4())
        .bind(cmd)
        .bind(data)
        .bind(id)
        .bind(hash)
        .persistent(*PREPARE)
        .fetch_one(self.writer)
        .await;
        let value = match result {
            Ok(v) => v,
            Err(e) => {
                return Err(
                    match e.as_database_error().and_then(|d| d.code()).as_deref() {
                        Some("K0004") => missing(),
                        Some("K0006") => post_missing(),
                        Some("K0002") => conflict(
                            "idempotency_key_reused",
                            "This Idempotency-Key belongs to another request.",
                        ),
                        Some("K0003") => conflict("id_taken", "That id is already in use."),
                        _ => ApiError::mobile(e).into_response(),
                    },
                );
            }
        };
        match value["code"].as_str() {
            Some("not_found") => Err(post_missing()),
            Some("comment_not_found") if cmd == "delete" => {
                Err(StatusCode::NO_CONTENT.into_response())
            }
            Some("comment_not_found") => Err(missing()),
            Some("id_taken") => Err(conflict("id_taken", "That id is already in use.")),
            Some("limit") => Err(Contract::App.limited(value["seconds"].as_u64().unwrap_or(60))),
            Some("forbidden") => Err(denied(cmd == "delete")),
            Some("version_conflict") | None => Ok(value),
            _ => Err(unavailable()),
        }
    }
    pub(super) async fn react(&self, liked: Option<bool>) -> Result<Response, Response> {
        let mut d = self.subject().await?;
        let comment = self.params.get("commentId");
        if let Some(id) = comment {
            d["commentId"] = json!(parse_uuid(id).ok_or_else(missing)?);
        }
        let cmd = match (liked, comment.is_some()) {
            (None, _) => "delete",
            (Some(true), true) => "like_comment",
            (Some(false), true) => "unlike_comment",
            (Some(true), false) => "like",
            (Some(false), false) => "unlike",
        };
        let r = self.submit(cmd, &d, None).await?;
        Ok(match liked {
            Some(liked) => like_reply(&r, liked),
            None => StatusCode::NO_CONTENT.into_response(),
        })
    }
    pub(super) async fn change(
        &self,
        create: bool,
        f: &Map<String, Value>,
        receipt: Option<(Uuid, String)>,
    ) -> Result<Response, Response> {
        let body = f
            .get("body")
            .and_then(Value::as_str)
            .map(js_trim)
            .filter(|s| (1..=2000).contains(&s.encode_utf16().count()) && !s.contains('\0'))
            .ok_or_else(|| input::invalid(true, "body", "Enter 1 to 2000 characters"))?;
        let id = if create {
            f.get("id")
                .and_then(Value::as_str)
                .and_then(parse_uuid)
                .filter(|id| id.get_version_num() == 4)
                .ok_or_else(|| input::invalid(true, "id", "Expected a new UUID"))?
        } else {
            self.params
                .get("commentId")
                .and_then(|id| parse_uuid(id))
                .ok_or_else(missing)?
        };
        let mut d = self.subject().await?;
        d["body"] = json!(body);
        d["commentId"] = json!(id);
        d["delay"] = json!(
            self.params
                .get("socialRetryAfter")
                .and_then(|s| s.parse::<i32>().ok())
        );
        if !create && let Some(v) = f.get("version").filter(|v| !v.is_null()) {
            d["version"] = json!(v.as_i64().filter(|n| *n > 0).ok_or_else(|| input::invalid(
                true,
                "version",
                "Expected a positive integer"
            ))?);
        }
        let r = self
            .submit(if create { "create" } else { "edit" }, &d, receipt)
            .await?;
        let mut rows = self.rows(&d, Some(id), None, 1).await?;
        let item = rows.pop().ok_or_else(missing)?.mobile(&self.user.id);
        let rendered = pictures::resolve(
            &Writer(Some(self.writer.clone())),
            &self.user.id,
            Json(item).into_response(),
        )
        .await
        .map_err(|_| unavailable())?;
        if r["code"] == "version_conflict" {
            let bytes = axum::body::to_bytes(rendered.into_body(), 131072)
                .await
                .map_err(|_| unavailable())?;
            let current: Value = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
            return Err((StatusCode::CONFLICT,Json(json!({"error":{"code":"version_conflict","message":"This changed since you loaded it. Refresh and try again.","current":current}}))).into_response());
        }
        let mut answer = rendered;
        if create {
            *answer.status_mut() = StatusCode::CREATED;
        }
        if r["replayed"] == true {
            answer.headers_mut().insert(
                "idempotency-replayed",
                header::HeaderValue::from_static("true"),
            );
        }
        Ok(answer)
    }
    async fn rows(
        &self,
        d: &Value,
        id: Option<Uuid>,
        after: Option<(String, Uuid)>,
        limit: usize,
    ) -> Result<Vec<Comment>, Response> {
        let actor = &self.user.id;
        let rows = if let Some(activity) = d["activityId"].as_str().and_then(parse_uuid) {
            let id = id.ok_or_else(missing)?;
            if !crate::mobile_social::workout_visible(self.reader, actor, activity)
                .await
                .map_err(|_| unavailable())?
            {
                return Err(post_missing());
            }
            sqlx::query_as::<_,Comment>(r#"WITH blocked AS (
 SELECT blocked_id AS id FROM public.user_blocks WHERE blocker_id=$1
 UNION SELECT blocker_id FROM public.user_blocks WHERE blocked_id=$1
 )
 SELECT c.id,c.user_id,c.author_name,c.body,false AS needs_bun,
 to_char(c.created_at,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS created_at,
 to_char(c.updated_at,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS updated_at,
 greatest(0,c.likes_count-(SELECT count(*) FROM public.comment_likes l WHERE l.comment_id=c.id AND l.user_id IN (SELECT id FROM blocked)))::int AS likes_count,
 EXISTS(SELECT FROM public.comment_likes l WHERE l.comment_id=c.id AND l.user_id=$1) AS liked
 FROM public.kamille_api_workout_comments c WHERE c.activity_id=$2 AND c.id=$3 AND c.user_id=$1"#)
 .bind(actor).bind(activity).bind(id).persistent(*PREPARE).fetch_all(self.reader).await
        } else {
            let owner=self.submit("list",&json!({"updateKey":d["updateKey"],"checkedOwner":d["checkedOwner"],"checkedKey":d["checkedKey"]}),None).await?;
            let (time, after_id) = after.unzip();
            if time.as_deref().is_some_and(|s| s.starts_with("0000-")) {
                return Ok(vec![]);
            }
            sqlx::query_as::<_,Comment>(r#"WITH blocked AS (
 SELECT blocked_id AS id FROM public.user_blocks WHERE blocker_id=$1
 UNION SELECT blocker_id FROM public.user_blocks WHERE blocked_id=$1
 )
 SELECT c.id,c.user_id,c.author_name,c.body,false AS needs_bun,
 to_char(c.created_at,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS created_at,
 to_char(c.updated_at,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS updated_at,
 (SELECT count(*)::int FROM public.feed_update_comment_likes l WHERE l.comment_id=c.id AND l.user_id NOT IN (SELECT id FROM blocked)) AS likes_count,
 EXISTS(SELECT FROM public.feed_update_comment_likes l WHERE l.comment_id=c.id AND l.user_id=$1) AS liked
 FROM public.kamille_api_feed_comments c
 WHERE c.owner_id=$2 AND c.update_key=$3 AND c.user_id NOT IN (SELECT id FROM blocked)
 AND c.owner_id NOT IN (SELECT id FROM blocked)
 AND (c.owner_id=$1 OR EXISTS(SELECT FROM public.kamille_api_friends f WHERE f.owner_id=$1 AND f.user_id=c.owner_id))
 AND ($4::uuid IS NULL OR c.id=$4)
 AND ($5::text IS NULL OR (c.created_at,c.id)<($5::text::timestamp,$6))
 ORDER BY c.created_at DESC,c.id DESC LIMIT $7"#)
 .bind(actor).bind(owner["owner"].as_str().ok_or_else(post_missing)?).bind(d["updateKey"].as_str()).bind(id).bind(time).bind(after_id).bind(limit as i64)
 .persistent(*PREPARE).fetch_all(self.reader).await
        };
        rows.map_err(|e| ApiError::mobile(e).into_response())
    }
}

pub(super) async fn list(
    State(reader): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    Path(params): Path<Params>,
    uri: axum::http::Uri,
    Query(query): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let raw = params.get("postId").cloned().unwrap_or_default();
    let jobs = std::env::var("KAMILLE_RUST_JOBS").as_deref() == Ok("1");
    if !jobs || workout(&raw).is_some() {
        return comment_reads::list(
            jobs.then_some(Extension(social_reads::Direct)),
            State(reader),
            Extension(user),
            uri,
            Path(raw),
            Query(query),
        )
        .await;
    }
    let Some(writer) = writer.0 else {
        return Ok(unavailable());
    };
    let ctx = Context {
        reader: &reader,
        writer: &writer,
        user: &user,
        params: &params,
    };
    let (limit, after) = match social_reads::mobile_page(&query, position, Vec::new()) {
        Ok(p) => p,
        Err(issues) => return Ok(invalid(issues)),
    };
    let d = match ctx.subject().await {
        Ok(v) => v,
        Err(e) => return Ok(e),
    };
    let mut rows = match ctx.rows(&d, None, after, limit + 1).await {
        Ok(rows) => rows,
        Err(e) => return Ok(e),
    };
    let more = rows.len() > limit;
    rows.truncate(limit);
    let next = rows
        .last()
        .filter(|_| more)
        .map(|r| encode_cursor("comments", &r.created_at, &r.id.to_string()));
    let items: Vec<_> = rows.iter().map(|r| r.mobile(&user.id)).collect();
    Ok(Json(json!({"items":items,"nextCursor":next})).into_response())
}
