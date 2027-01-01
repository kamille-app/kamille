//! Bearer-only account operations and keyed, account-scoped changes.
mod deletion;
pub(super) mod picture;
mod update;
mod writes;

use super::{
    AppSession, Bucket, Contract, Limits, Repeat, Writer, contract, effects::AppInput,
    input::invalid,
};
use crate::{ApiError, User, database::PREPARE, js_trim, pagination::param, parse_uuid};
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::{Method, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/me", get(me).patch(update::save::<true>))
        .route("/api/v1/me/picture-uploads", post(picture::reserve))
        .route(
            "/api/v1/me/picture",
            put(picture::change::<true>)
                .patch(picture::change::<true>)
                .delete(picture::change::<false>),
        )
        .route("/api/v1/settings", get(settings))
        .route(
            "/api/v1/settings/account-deletion",
            get(deletion::info).post(deletion::erase),
        )
        .route(
            "/api/v1/settings/privacy",
            axum::routing::patch(update::save::<false>),
        )
        .route(
            "/api/v1/settings/weather/place",
            axum::routing::put(writes::save_weather).delete(writes::clear_weather),
        )
        .route("/api/v1/settings/weather/places", get(places))
        .route("/api/v1/notifications", get(crate::notice_reads::list))
        .route("/api/v1/notifications/read", post(mark_read))
        .route(
            "/api/v1/push/device",
            get(writes::summary)
                .put(writes::device::<true>)
                .patch(writes::device::<true>)
                .delete(writes::device::<false>),
        )
}

fn unavailable() -> Response {
    Contract::App.error(StatusCode::SERVICE_UNAVAILABLE)
}
/// The same for a step of a change with an `Idempotency-Key`, or of a read.
fn unread(e: ApiError) -> Response {
    match contract::busy(&e.into_response()) {
        Some(_) => Contract::App.busy(Repeat::Safe),
        None => unavailable(),
    }
}

fn problem(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({"error":{"code":code,"message":message}})),
    )
        .into_response()
}

async fn settings(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(super::bootstrap::Account(account)): Extension<super::bootstrap::Account>,
) -> Result<Json<Value>, ApiError> {
    crate::mobile_settings::direct_settings(
        pool,
        user,
        super::app_connections::provider_headers(),
        &account,
    )
    .await
}

async fn me(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
) -> Result<Response, ApiError> {
    crate::mobile_settings::direct_me(&pool, &user, &writer).await
}

pub(crate) async fn own_picture(
    reader: &PgPool,
    writer: &Writer,
    user: &str,
    result: &mut Value,
) -> Result<(), ApiError> {
    let pool = writer.0.as_ref().ok_or(ApiError::Mobile)?;
    let Some(url) = super::social::avatars(pool, user, &[user.to_owned()], false)
        .await?
        .remove(user)
    else {
        return Ok(());
    };
    if !url.starts_with("/api/files/") {
        result["avatarUrl"] = json!(url);
        result["largeAvatarUrl"] = json!(url);
        return Ok(());
    }
    let Some(id) = url
        .strip_prefix("/api/files/")
        .and_then(|s| s.split_once("/view"))
        .and_then(|(id, _)| parse_uuid(id))
    else {
        return Ok(());
    };
    let visible=sqlx::query_scalar::<_,bool>(
        "SELECT f.is_public AND NOT coalesce(p.is_private,false)
         FROM public.storage_files f LEFT JOIN public.kamille_api_profile_photos p ON p.user_id=f.user_id
         WHERE f.id=$1 AND f.user_id=$2 AND f.deleted_at IS NULL AND f.status IN ('uploaded','verified')
           AND (p.id IS NULL OR p.file_id=f.id)")
        .bind(id).bind(user).persistent(*PREPARE).fetch_optional(reader).await.map_err(|e|ApiError::mobile(e).repeat(Repeat::Safe))?;
    if let Some(public) = visible {
        result["picture"] = json!({"isPublic":public});
        let (small, large) = tokio::join!(
            super::files::loadable(writer, user, Some(id), Some("small")),
            super::files::loadable(writer, user, Some(id), Some("medium"))
        );
        result["avatarUrl"] = json!(small);
        result["largeAvatarUrl"] = json!(large);
    }
    Ok(())
}

async fn places(
    Extension(limits): Extension<Arc<Limits>>,
    Extension(user): Extension<User>,
    query: Query<Vec<(String, String)>>,
) -> Response {
    let Some(q) = param(&query, "q").filter(|s| !s.contains('\0')) else {
        return invalid(true, "q", "q is needed");
    };
    if js_trim(q).encode_utf16().count() >= 2
        && let Some(wait) = limits.hit(Bucket::Places(user.id))
    {
        return Contract::App.limited(wait);
    }
    crate::place_search::mobile_places(query).await
}

fn selector(fields: &Map<String, Value>) -> Result<Vec<Uuid>, Response> {
    match (fields.get("all"), fields.get("ids")) {
        (Some(Value::Bool(true)), None) => Ok(vec![]),
        (None, Some(Value::Array(ids))) if (1..=100).contains(&ids.len()) => ids
            .iter()
            .enumerate()
            .map(|(i, id)| {
                id.as_str()
                    .and_then(parse_uuid)
                    .ok_or_else(|| invalid(true, &format!("ids.{i}"), "Expected a UUID"))
            })
            .collect(),
        (None, Some(_)) => Err(invalid(true, "ids", "Send from 1 to 100 notification ids")),
        (Some(v), _) if v.as_bool() != Some(true) => Err(invalid(true, "all", "all must be true")),
        _ => Err(invalid(true, "", "Send either ids or all")),
    }
}

async fn mark_read(
    Extension(Writer(writer)): Extension<Writer>,
    Extension(user): Extension<User>,
    input: AppInput<false, true>,
) -> Result<Response, ApiError> {
    let ids = match selector(&input.fields) {
        Ok(ids) => ids,
        Err(response) => return Ok(response),
    };
    if writer.is_none() {
        return Ok(unavailable());
    }
    let count =
        super::notifications::mark(&Writer(writer), &user, true, ids.is_empty(), ids).await?;
    Ok(Json(json!({"unreadCount":count})).into_response())
}

#[cfg(test)]
mod tests {
    use super::super::bootstrap::Account;
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        extract::Request,
    };
    use kamille_api::identity::{CookieName, Identity};
    use tower::ServiceExt;

    #[test]
    fn marking_everything_requires_explicit_true_and_excludes_an_id_list() {
        let id = Uuid::new_v4();
        let parse = |v: Value| selector(v.as_object().unwrap());
        assert!(parse(json!({"all":true})).unwrap().is_empty());
        assert_eq!(
            parse(json!({"ids":[id],"userId":"other"})).unwrap(),
            vec![id]
        );
        for value in [
            json!({}),
            json!({"all":false}),
            json!({"ids":[]}),
            json!({"ids":vec![id;101]}),
            json!({"ids":["bogus"]}),
            json!({"all":true,"ids":[id]}),
            json!({"all":false,"ids":[id]}),
        ] {
            assert_eq!(parse(value).unwrap_err().status(), 422);
        }
    }

    async fn offline() -> Router {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let identity = Identity::new(
            pool.clone(),
            b"synthetic-unavailable-test-session-key",
            CookieName::Secure,
        )
        .unwrap();
        routes()
            .with_state(pool)
            .layer(Extension(Writer(None)))
            .layer(Extension(User { id: "sam".into() }))
            .layer(Extension(AppSession::for_tests()))
            .layer(Extension(Account(json!({"id":"sam","username":"sam"}))))
            .layer(Extension(Arc::new(identity)))
            .layer(Extension(Arc::new(Limits::default())))
    }

    async fn send(app: &Router, method: &str, path: &str, body: &str) -> (u16, Value) {
        let request = Request::builder()
            .method(method)
            .uri(format!("/api/v1/{path}"))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let reply = app.clone().oneshot(request).await.unwrap();
        let status = reply.status().as_u16();
        let bytes = to_bytes(reply.into_body(), 4096).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    #[tokio::test]
    async fn sensitive_limits_follow_the_account_across_clients() {
        let app = offline().await;
        let limits = Arc::new(Limits::default());
        for _ in 0..30 {
            assert!(limits.hit(Bucket::Places("sam".into())).is_none());
        }
        let user = User { id: "sam".into() };
        for (text, status) in [("o", 200), ("oslo", 429)] {
            let response = places(
                Extension(limits.clone()),
                Extension(user.clone()),
                Query(vec![("q".into(), text.into())]),
            )
            .await;
            assert_eq!(response.status(), status);
        }
        let path = "settings/account-deletion";
        for _ in 0..5 {
            assert_eq!(
                send(&app, "POST", path, r#"{"confirmText":"other"}"#)
                    .await
                    .0,
                422
            );
        }
        assert_eq!(
            send(&app, "POST", path, r#"{"confirmText":"sam"}"#).await.0,
            429
        );
    }

    #[tokio::test]
    async fn dispatches_all_methods_and_challenges_only_keyed_changes() {
        let app = offline().await;
        for (method, path) in [
            ("PATCH", "me"),
            ("POST", "me/picture-uploads"),
            ("PUT", "me/picture"),
            ("PATCH", "me/picture"),
            ("DELETE", "me/picture"),
            ("PATCH", "settings/privacy"),
            ("PUT", "settings/weather/place"),
            ("DELETE", "settings/weather/place"),
            ("PUT", "push/device"),
            ("PATCH", "push/device"),
            ("DELETE", "push/device"),
        ] {
            let (status, body) = send(&app, method, path, "{}").await;
            assert_eq!(status, 422, "{method} {path}");
            assert_eq!(body["error"]["issues"][0]["path"], "Idempotency-Key");
        }
        for (path, status) in [
            ("me", 500),
            ("settings", 500),
            ("notifications", 500),
            ("push/device", 503),
            ("settings/account-deletion", 500),
            ("settings/weather/places?q=a", 200),
            ("settings/weather/places", 422),
            ("settings/notifications", 404),
            ("notifications/unread-count", 404),
        ] {
            assert_eq!(send(&app, "GET", path, "").await.0, status, "{path}");
        }
        assert_eq!(
            send(&app, "POST", "notifications/read", r#"{"all":true}"#)
                .await
                .0,
            503
        );
        assert_eq!(send(&app, "POST", "notifications/read", "{}").await.0, 422);
        let path = "settings/account-deletion";
        let (status, body) = send(
            &app,
            "POST",
            path,
            r#"{"userId":"other","confirmText":"other"}"#,
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["issues"][0]["path"], "confirmText");
        // Without a valid bearer, the erasure fails before any database access.
        assert_eq!(
            send(&app, "POST", path, r#"{"confirmText":"sam"}"#).await.0,
            401
        );
    }
}
