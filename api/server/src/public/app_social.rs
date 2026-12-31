//! Bearer-only social routes. Complete a deferred read for the same viewer.
//! Private feed selections and mutation receipts are never API responses.
mod comments;
mod pictures;
mod posts;
mod relationships;
use super::{
    Contract, Writer,
    effects::{self, AppInput},
    social::{self, Kind},
};
use crate::{
    ApiError, User, comment_reads, database::PREPARE, friends, mobile::not_found, mobile_social,
    parse_uuid, people_search, social_reads,
};
use axum::{
    Extension, Json, Router,
    body::Body,
    extract::{FromRequest, Path, Request, State},
    handler::Handler,
    http::{Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{MethodFilter, MethodRouter, delete, get, on, put},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{collections::HashMap, time::Instant};
use uuid::Uuid;

type Params = HashMap<String, String>;

pub(super) fn routes() -> Router<PgPool> {
    use MethodFilter as M;
    Router::new()
        .route(
            "/api/v1/blocked-people",
            page("social.blocked", social_reads::blocks),
        )
        .route(
            "/api/v1/blocked-people/{userId}",
            operation::<true, false>(M::PUT, "social.block")
                .merge(operation::<true, false>(M::DELETE, "social.unblock")),
        )
        .route(
            "/api/v1/feed",
            operation::<false, false>(M::GET, "social.feed"),
        )
        .route(
            "/api/v1/friend-requests",
            page("social.requests", social_reads::mobile_requests),
        )
        .route(
            "/api/v1/friend-requests/{userId}",
            operation::<true, false>(M::PUT, "social.request"),
        )
        .route(
            "/api/v1/friend-requests/{userId}/accept",
            operation::<true, false>(M::POST, "social.accept"),
        )
        .route(
            "/api/v1/friend-requests/{userId}/decline",
            operation::<true, false>(M::POST, "social.decline"),
        )
        .route(
            "/api/v1/friend-requests/{userId}/cancel",
            operation::<true, false>(M::POST, "social.cancel"),
        )
        .route("/api/v1/friends", page("social.friends", friends::own))
        .route(
            "/api/v1/friends/{userId}",
            operation::<true, false>(M::DELETE, "social.remove"),
        )
        .route(
            "/api/v1/people",
            page("social.people", people_search::search),
        )
        .route(
            "/api/v1/posts/{postId}",
            operation::<false, false>(M::GET, "social.post"),
        )
        .route("/api/v1/posts/{postId}/like", put(like).delete(like))
        .route(
            "/api/v1/posts/{postId}/comments",
            page("social.comments", comments::list)
                .merge(operation::<true, true>(M::POST, "social.addComment")),
        )
        .route(
            "/api/v1/posts/{postId}/comments/{commentId}",
            operation::<true, true>(M::PATCH, "social.editComment").merge(delete(delete_comment)),
        )
        .route(
            "/api/v1/posts/{postId}/comments/{commentId}/like",
            put(like).delete(like),
        )
        .route(
            "/api/v1/profiles/{username}",
            page("social.profile", mobile_social::profile),
        )
        .route(
            "/api/v1/profiles/{username}/friends",
            page("social.profileFriends", friends::named),
        )
        .route(
            "/api/v1/profiles/{username}/posts",
            operation::<false, false>(M::GET, "social.profilePosts"),
        )
        .route(
            "/api/v1/reports",
            operation::<true, true>(M::POST, "social.report"),
        )
}

fn unavailable() -> Response {
    Contract::App.error(StatusCode::SERVICE_UNAVAILABLE)
}

// The extractor binds the receipt to the original bytes before the worker
// validates the v1 schema, locks the key and schedules after-commit effects.
fn operation<const KEY: bool, const BODY: bool>(
    method: MethodFilter,
    action: &'static str,
) -> MethodRouter<PgPool> {
    on(
        method,
        move |State(reader): State<PgPool>,
              Extension(writer): Extension<Writer>,
              Extension(user): Extension<User>,
              Path(mut params): Path<Params>,
              input: AppInput<KEY, BODY>| async move {
            let Some(writer) = writer.0 else {
                return unavailable();
            };
            let charge = match action {
                "social.addComment" | "social.editComment" => {
                    reserve(&user.id, Kind::Comment, &mut params)
                }
                "social.block" | "social.unblock" => reserve(&user.id, Kind::Block, &mut params),
                "social.report" => reserve(&user.id, Kind::Report, &mut params),
                _ => None,
            };
            let jobs = std::env::var("KAMILLE_RUST_JOBS").as_deref() == Ok("1");
            let response = if jobs
                && matches!(
                    action,
                    "social.post" | "social.feed" | "social.profilePosts"
                ) {
                posts::read(&reader, &writer, &user.id, action, &params, &input.query)
                    .await
                    .unwrap_or_else(|e| e)
            } else if jobs && let Some(cmd) = relationships::command(action) {
                relationships::apply(&writer, &user.id, cmd, &params, input.receipt).await
            } else if jobs && matches!(action, "social.addComment" | "social.editComment") {
                comments::Context {
                    reader: &reader,
                    writer: &writer,
                    user: &user,
                    params: &params,
                }
                .change(action == "social.addComment", &input.fields, input.receipt)
                .await
                .unwrap_or_else(|r| r)
            } else if jobs && action == "social.report" {
                social::app_report(
                    &reader,
                    &writer,
                    &user,
                    input.fields,
                    input.receipt,
                    params.get("socialRetryAfter").and_then(|v| v.parse().ok()),
                )
                .await
            } else {
                effects::app(&writer, &user.id, action, json!(params), input).await
            };
            if let Some(charge) = charge {
                charge.settle(&user.id, &response);
            }
            response
        },
    )
}

// The shared queries return 204 for a page requiring picture signing, a
// provider lookup or an update comment. Only those pages need a job.
fn page<T: 'static>(action: &'static str, read: impl Handler<T, PgPool>) -> MethodRouter<PgPool> {
    get(read).route_layer(middleware::from_fn(
        move |Extension(writer): Extension<Writer>,
              Extension(user): Extension<User>,
              Path(params): Path<Params>,
              mut req: Request,
              next: Next| async move {
            if action == "social.people"
                && search_counts(req.uri().query().unwrap_or_default())
                && let Some(response) = limit(&user.id, Kind::Search)
            {
                return response;
            }
            let native = std::env::var("KAMILLE_RUST_JOBS").as_deref() == Ok("1");
            if native {
                req.extensions_mut().insert(social_reads::Direct);
            }
            let (parts, body) = req.into_parts();
            let response = next.run(Request::from_parts(parts.clone(), body)).await;
            if native && response.status() == StatusCode::OK {
                return pictures::resolve(&writer, &user.id, response)
                    .await
                    .unwrap_or_else(|_| unavailable());
            }
            if response.status() != StatusCode::NO_CONTENT {
                return response;
            }
            let Some(writer) = writer.0 else {
                return unavailable();
            };
            let input = match AppInput::<false, false>::from_request(
                Request::from_parts(parts, Body::empty()),
                &(),
            )
            .await
            {
                Ok(input) => input,
                Err(error) => return error.into_response(),
            };
            effects::app(&writer, &user.id, action, json!(params), input).await
        },
    ))
}

fn search_counts(query: &str) -> bool {
    url::form_urlencoded::parse(query.as_bytes())
        .find(|(k, _)| k == "q")
        .is_some_and(|(_, q)| {
            !q.contains('\0') && !matches!(people_search::normalize(&q), Ok(None))
        })
}

fn wait_seconds(user: &str, kind: Kind) -> Option<u64> {
    let over = social::limit(user, kind)?;
    Some(
        over.headers()
            .get(header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse().ok())
            .unwrap_or(5),
    )
}

// A receipt can still be replayed after the hourly limit has been reached.
// Pass the wait only as a server-supplied path parameter. The worker checks
// it in prepare, after schema validation and receipt lookup, before any change.
struct Charge {
    kind: Kind,
    end: Instant,
}

fn reserve(user: &str, kind: Kind, params: &mut Params) -> Option<Charge> {
    if let Some(seconds) = wait_seconds(user, kind) {
        params.insert("socialRetryAfter".into(), seconds.to_string());
        return None;
    }
    let end = social::WINDOWS
        .lock()
        .ok()?
        .get(&(user.to_owned(), kind))?
        .0;
    Some(Charge { kind, end })
}

impl Charge {
    fn settle(self, user: &str, response: &Response) {
        let uncharged = response.headers().contains_key("idempotency-replayed")
            || response.status() == StatusCode::UNPROCESSABLE_ENTITY;
        if uncharged
            && let Ok(mut windows) = social::WINDOWS.lock()
            && let Some((end, used)) = windows.get_mut(&(user.to_owned(), self.kind))
            && *end == self.end
        {
            *used = used.saturating_sub(1);
        }
    }
}

// Charge the same window as the website but use the app error envelope.
fn limit(user: &str, kind: Kind) -> Option<Response> {
    let seconds = wait_seconds(user, kind)?;
    let mut response = Contract::App.limited(seconds);
    let lead = match kind {
        Kind::Search => "You've searched for a lot of people.",
        Kind::Like => "You're liking very fast.",
        Kind::Block => "You're blocking and unblocking very fast.",
        Kind::Comment => "You're commenting very fast.",
        Kind::Report => "You've sent many reports.",
    };
    let minutes = seconds.div_ceil(60).max(1);
    let unit = if minutes == 1 { "minute" } else { "minutes" };
    let message = format!("{lead} Try again in {minutes} {unit}.");
    *response.body_mut() =
        Body::from(json!({"error":{"code":"rate_limited","message":message}}).to_string());
    Some(response)
}

fn workout(post: &str) -> Option<Uuid> {
    let (kind, id) = post.split_once(':')?;
    if !kind.eq_ignore_ascii_case("workout") {
        return None;
    }
    parse_uuid(id)
}

fn like_reply(value: &Value, liked: bool) -> Response {
    let Some(count) = value["likesCount"]
        .as_u64()
        .filter(|n| *n <= i32::MAX as u64)
    else {
        return unavailable();
    };
    if value["liked"] != liked {
        return unavailable();
    }
    Json(json!({"isLiked":liked,"likeCount":count})).into_response()
}

async fn like(
    State(reader): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    method: Method,
    Path(params): Path<Params>,
    input: AppInput<false, false>,
) -> Response {
    let Some(writer) = writer.0 else {
        return unavailable();
    };
    if let Some(response) = limit(&user.id, Kind::Like) {
        return response;
    }
    let liked = method == Method::PUT;
    let comment = params.get("commentId");
    let Some(activity) = params.get("postId").and_then(|id| workout(id)) else {
        if std::env::var("KAMILLE_RUST_JOBS").as_deref() == Ok("1") {
            return comments::Context {
                reader: &reader,
                writer: &writer,
                user: &user,
                params: &params,
            }
            .react(Some(liked))
            .await
            .unwrap_or_else(|r| r);
        }
        let action = match (comment.is_some(), liked) {
            (false, true) => "social.likePost",
            (false, false) => "social.unlikePost",
            (true, true) => "social.likeComment",
            (true, false) => "social.unlikeComment",
        };
        return effects::app(&writer, &user.id, action, json!(params), input).await;
    };
    // The website's comment URL has no parent. Here the SQL call must
    // require the comment to belong to the workout in the URL as well.
    let statement = if let Some(id) = comment {
        let Some(id) = parse_uuid(id) else {
            return not_found("Comment not found.");
        };
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_write_like($1,$2,$3,$4,$5)")
            .bind(&user.id)
            .bind(Uuid::new_v4())
            .bind(activity)
            .bind(id)
            .bind(liked)
    } else {
        // Enqueue a notification atomically only on a newly added like.
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_social($1,$2,'like',$3)")
            .bind(&user.id)
            .bind(Uuid::new_v4())
            .bind(json!({"activityId":activity,"action":if liked {"add"}else{"remove"}}))
    };
    match statement.persistent(*PREPARE).fetch_one(&writer).await {
        Ok(value) => like_reply(&value, liked),
        Err(e) if e.as_database_error().and_then(|d| d.code()).as_deref() == Some("K0004") => {
            not_found(if comment.is_some() {
                "Comment not found."
            } else {
                "Post not found."
            })
        }
        Err(e) => ApiError::mobile(e).into_response(),
    }
}

async fn delete_comment(
    State(reader): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    Path(params): Path<Params>,
    input: AppInput<false, false>,
) -> Response {
    let Some(writer) = writer.0 else {
        return unavailable();
    };
    if std::env::var("KAMILLE_RUST_JOBS").as_deref() == Ok("1") {
        return comments::Context {
            reader: &reader,
            writer: &writer,
            user: &user,
            params: &params,
        }
        .react(None)
        .await
        .unwrap_or_else(|r| r);
    }
    if let (Some(activity), Some(comment)) = (
        params.get("postId").and_then(|id| workout(id)),
        params.get("commentId").and_then(|id| parse_uuid(id)),
    ) {
        let result = sqlx::query_scalar::<_, Value>(
            "SELECT public.kamille_api_write_comment($1,$2,'delete',$3,$4,NULL,NULL,NULL,NULL)",
        )
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .bind(activity)
        .bind(comment)
        .persistent(*PREPARE)
        .fetch_one(&writer)
        .await;
        match result {
            Ok(value) if value["commentsCount"].is_u64() => {
                return StatusCode::NO_CONTENT.into_response();
            }
            // No deletion occurred. The mobile contract distinguishes an
            // already absent comment from one belonging to somebody else.
            Ok(value) if value == json!({"code":"unexecuted"}) => (),
            Ok(_) => return unavailable(),
            Err(e) => {
                return match e.as_database_error().and_then(|d| d.code()).as_deref() {
                    Some("K0006") => not_found("Post not found."),
                    Some("K0004") => not_found("Comment not found."),
                    _ => ApiError::mobile(e).into_response(),
                };
            }
        }
    }
    effects::app(
        &writer,
        &user.id,
        "social.deleteComment",
        json!(params),
        input,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::AppSession;
    use axum::body::to_bytes;
    use tower::ServiceExt;

    async fn offline() -> Router {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        routes()
            .with_state(pool)
            .layer(Extension(Writer(None)))
            .layer(Extension(User {
                id: "social-viewer".into(),
            }))
            .layer(Extension(AppSession {
                id: "social-session".into(),
                signed_in_at: 1,
            }))
    }

    async fn send(app: &Router, method: &str, path: &str, key: bool) -> (StatusCode, Value) {
        let mut request = Request::builder()
            .uri(format!("/api/v1/{path}"))
            .method(method);
        if key {
            request = request.header("idempotency-key", "438c220f-9f3c-419a-a530-ccccac55c42d");
        }
        let response = app
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let value = body(response).await;
        (status, value)
    }

    async fn body(response: Response) -> Value {
        serde_json::from_slice(&to_bytes(response.into_body(), 4096).await.unwrap()).unwrap()
    }

    #[tokio::test]
    async fn native_reads_validate_before_loading_and_deferred_reads_cannot_leak_a_204() {
        let app = offline().await;
        for (path, field) in [
            ("blocked-people?cursor=bad", "cursor"),
            ("friend-requests?direction=incoming", "direction"),
            ("friends?limit=0", "limit"),
            ("profiles/me/friends?cursor=bad", "cursor"),
            ("people?q=a%00b", "q"),
            (
                "posts/workout%3A438c220f-9f3c-419a-a530-ccccac55c42d/comments?limit=0",
                "limit",
            ),
        ] {
            let (status, value) = send(&app, "GET", path, false).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{path}");
            assert_eq!(value["error"]["issues"][0]["path"], field);
        }
        assert_eq!(
            send(&app, "GET", "people?q=%40a", false).await,
            (StatusCode::OK, json!({"items":[],"nextCursor":null}))
        );
        assert_eq!(
            send(&app, "GET", "profiles/x", false).await.0,
            StatusCode::NOT_FOUND
        );
        for path in [
            "feed",
            "posts/id",
            "profiles/me/posts",
            "posts/book%3Aid/comments",
        ] {
            assert_eq!(
                send(&app, "GET", path, false).await.0,
                StatusCode::SERVICE_UNAVAILABLE,
                "{path}"
            );
        }
    }

    #[tokio::test]
    async fn exactly_the_keyed_writes_require_a_receipt_before_dispatch() {
        let app = offline().await;
        for (method, path, json_body) in [
            ("PUT", "blocked-people/x", false),
            ("DELETE", "blocked-people/x", false),
            ("PUT", "friend-requests/x", false),
            ("POST", "friend-requests/x/accept", false),
            ("POST", "friend-requests/x/decline", false),
            ("POST", "friend-requests/x/cancel", false),
            ("DELETE", "friends/x", false),
            ("POST", "posts/p/comments", true),
            ("PATCH", "posts/p/comments/c", true),
            ("POST", "reports", true),
        ] {
            let (status, value) = send(&app, method, path, false).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{method} {path}");
            assert_eq!(value["error"]["issues"][0]["path"], "Idempotency-Key");
            let (status, value) = send(&app, method, path, true).await;
            if json_body {
                assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
                assert_eq!(value["error"]["issues"][0]["path"], "Content-Type");
            } else {
                assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
            }
        }
        for (method, path) in [
            ("PUT", "posts/p/like"),
            ("DELETE", "posts/p/like"),
            ("PUT", "posts/p/comments/c/like"),
            ("DELETE", "posts/p/comments/c/like"),
            ("DELETE", "posts/p/comments/c"),
        ] {
            assert_eq!(
                send(&app, method, path, false).await.0,
                StatusCode::SERVICE_UNAVAILABLE,
                "{method} {path}"
            );
        }
    }

    #[tokio::test]
    async fn workout_likes_bind_to_the_post_and_publish_only_the_mobile_fields() {
        let id = "438C220F-9F3C-419A-A530-CCCCAC55C42D";
        assert_eq!(workout(&format!("WORKOUT:{id}")), parse_uuid(id));
        assert!(workout(&format!("book:{id}")).is_none());
        assert!(workout(&format!("workout:{id}:extra")).is_none());
        let value = json!({"likesCount":2,"liked":true,"changed":false});
        assert_eq!(
            body(like_reply(&value, true)).await,
            json!({"isLiked":true,"likeCount":2})
        );
        assert_eq!(
            like_reply(&value, false).status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(
            like_reply(&json!({"liked":true,"likesCount":-1}), true).status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    #[test]
    fn replays_do_not_exhaust_the_shared_report_limit() {
        let user = "report-retry";
        let mut params = Params::new();
        let mut replay = StatusCode::CREATED.into_response();
        replay
            .headers_mut()
            .insert("idempotency-replayed", "true".parse().unwrap());
        for _ in 0..25 {
            reserve(user, Kind::Report, &mut params)
                .unwrap()
                .settle(user, &replay);
        }
        for _ in 0..20 {
            assert!(social::limit(user, Kind::Report).is_none());
        }
        assert!(reserve(user, Kind::Report, &mut params).is_none());
        assert!(params["socialRetryAfter"].parse::<u64>().unwrap() > 0);
    }

    #[test]
    fn only_valid_searches_use_the_shared_quota() {
        assert!(!search_counts("q=%40x&q=more"));
        assert!(!search_counts("q=a%00b"));
        assert!(search_counts("q=%40%40sam"));
    }
}
