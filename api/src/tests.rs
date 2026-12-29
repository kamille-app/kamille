use super::*;
use axum::{body::Body, http::header::AUTHORIZATION};
use jsonwebtoken::{EncodingKey, Header, encode, get_current_timestamp};
use serde_json::Value;
use tower::ServiceExt;

const KEY: &str = "unit-test-only-01234567890123456789";
const LABELS: &str = "/api/tasks/labels";
const BOOK_CONNECTION: &str = "/api/v1/books/connection";

fn router() -> Router {
    let pool = PgPoolOptions::new()
        .connect_lazy("postgres://127.0.0.1:1/offline")
        .unwrap();
    app(pool, Verifier::new(KEY).unwrap(), None)
}

fn signed(patch: Value) -> String {
    let now = get_current_timestamp();
    let mut claims = json!({"sub":"test-user", "iss":"kamille-web", "aud":"kamille-api", "iat":now, "exp":now+30,"path":LABELS,"method":"GET"});
    for (key, value) in patch.as_object().unwrap() {
        claims[key] = value.clone();
    }
    let token = encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(KEY.as_bytes()),
    )
    .unwrap();
    format!("Bearer {token}")
}

#[tokio::test]
async fn health_is_public_and_private_data_requires_a_service_identity() {
    let app = router();
    for (path, expected) in [
        ("/healthz", 200),
        (LABELS, 401),
        ("/api/v1/books/counts", 401),
        ("/unknown", 404),
    ] {
        let request = Request::builder()
            .uri(path)
            .header("cookie", "test")
            .header("x-user-id", "other")
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), expected);
        assert_eq!(response.headers()[CACHE_CONTROL], "private, no-store");
    }
}

#[tokio::test]
async fn rejected_assertions_never_reach_the_database() {
    let app = router();
    let now = get_current_timestamp();
    for invalid in [
        json!({"iss":"kamille-mobile"}),
        json!({"iss":"other"}),
        json!({"aud":"other"}),
        json!({"path":"/api/tasks/sections"}),
        json!({"sub":" "}),
        json!({"method":"POST"}),
        json!({"exp":now-1,"iat":now-12}),
        json!({"iat":now+8,"exp":now+10}),
        json!({"exp":now+90}),
        json!({"iat":null}),
    ] {
        let request = Request::builder()
            .uri(LABELS)
            .header(AUTHORIZATION, signed(invalid))
            .body(Body::empty())
            .unwrap();
        assert_eq!(app.clone().oneshot(request).await.unwrap().status(), 401);
    }
    for bad in ["Bearer invalid", "Basic invalid"] {
        let request = Request::builder()
            .uri(LABELS)
            .header(AUTHORIZATION, signed(json!({})))
            .header(AUTHORIZATION, bad)
            .body(Body::empty())
            .unwrap();
        assert_eq!(app.clone().oneshot(request).await.unwrap().status(), 401);
    }
    assert!(Verifier::new("too short").is_err());
}

#[tokio::test]
async fn push_device_ignores_unsigned_hints_and_defers_incomplete_claims() {
    let app = router();
    let path = "/api/v1/push/device";
    let key = "a".repeat(64);
    for (mut claims, status) in [
        (json!({}), 204),
        (json!({"deviceKey":key}), 204),
        (json!({"pushAvailable":true}), 204),
        (json!({"deviceKey":"bad","pushAvailable":false}), 204),
        (json!({"deviceKey":key,"pushAvailable":"false"}), 401),
    ] {
        claims["iss"] = json!("kamille-mobile");
        claims["path"] = json!(path);
        let request = Request::builder()
            .uri(path)
            .header(AUTHORIZATION, signed(claims))
            .header("x-kamille-device-key", key.as_str())
            .header("x-kamille-push-available", "true")
            .body(Body::empty())
            .unwrap();
        assert_eq!(app.clone().oneshot(request).await.unwrap().status(), status);
    }
}

#[tokio::test]
async fn deletion_status_requires_signed_context_and_never_handles_post() {
    let app = router();
    for (path, issuer) in [
        ("/api/account/delete", "kamille-web"),
        ("/api/v1/settings/account-deletion", "kamille-mobile"),
    ] {
        for (method, expected) in [("GET", 204), ("POST", 401)] {
            let request = Request::builder()
                .method(method)
                .uri(format!("{path}?username=ignored&isAdmin=true"))
                .header(
                    AUTHORIZATION,
                    signed(json!({"iss":issuer,"path":path,"method":method})),
                )
                .header("x-kamille-username", "ignored")
                .body(Body::empty())
                .unwrap();
            assert_eq!(
                app.clone().oneshot(request).await.unwrap().status(),
                expected
            );
        }
    }
}

#[tokio::test]
async fn no_mutating_method_is_registered() {
    let request = Request::builder()
        .uri(LABELS)
        .method("POST")
        .header(AUTHORIZATION, signed(json!({})))
        .body(Body::empty())
        .unwrap();
    assert!(
        !router()
            .oneshot(request)
            .await
            .unwrap()
            .status()
            .is_success()
    );
}

#[tokio::test]
async fn writes_require_a_separate_pool_and_bounded_signed_body() {
    let pool = PgPoolOptions::new()
        .connect_lazy("postgres://127.0.0.1:1/offline")
        .unwrap();
    let enabled = app(
        pool.clone(),
        Verifier::new(KEY).unwrap(),
        Some((
            pool,
            write_auth::WriteVerifier::new("separate-secret-for-testing-writes-only").unwrap(),
        )),
    );
    let id = "e52166cd-2ed3-44d7-bbe6-a5bf4f238bf7";
    for (method, path, limit) in [
        (
            "POST",
            format!("/api/feed/updates/book%3A{id}%3Astarted/comments"),
            16_384,
        ),
        (
            "POST",
            format!("/api/feed/updates/book:{id}:finished/likes"),
            8192,
        ),
        ("POST", "/api/fitness/workouts".to_owned(), 131_072),
        ("PATCH", format!("/api/fitness/workouts/{id}"), 131_072),
        ("DELETE", format!("/api/fitness/workouts/{id}"), 8192),
        ("POST", format!("/api/fitness/workouts/{id}/hevy"), 8192),
        ("POST", format!("/api/fitness/workouts/{id}/refresh"), 8192),
        ("POST", format!("/api/fitness/workouts/{id}/routine"), 8192),
        ("POST", format!("/api/fitness/live/{id}/finish"), 131_072),
        (
            "POST",
            "/api/integrations/spotify/disconnect".to_owned(),
            8192,
        ),
        ("POST", "/api/integrations/disconnect/hevy".to_owned(), 8192),
        ("POST", "/api/integrations/github/sync".to_owned(), 8192),
        (
            "POST",
            "/api/integrations/google-calendar/sync".to_owned(),
            8192,
        ),
        ("POST", "/api/integrations/hardcover/sync".to_owned(), 8192),
        ("POST", "/api/integrations/hevy/sync".to_owned(), 8192),
        ("POST", "/api/integrations/spotify/sync".to_owned(), 8192),
        ("POST", "/api/integrations/strava/sync".to_owned(), 8192),
        ("POST", "/api/integrations/todoist/sync".to_owned(), 8192),
        ("POST", "/api/integrations/whoop/sync".to_owned(), 8192),
        ("POST", format!("/api/tasks/{id}/comments"), 131_072),
        ("PATCH", format!("/api/tasks/{id}/comments/{id}"), 131_072),
        ("DELETE", format!("/api/tasks/{id}/comments/{id}"), 131_072),
        ("PATCH", "/api/tasks/karma".to_owned(), 8192),
        ("POST", format!("/api/v1/tasks/{id}/comments"), 131_072),
        (
            "PATCH",
            format!("/api/v1/tasks/{id}/comments/{id}"),
            131_072,
        ),
        (
            "DELETE",
            format!("/api/v1/tasks/{id}/comments/{id}"),
            131_072,
        ),
        ("PATCH", "/api/v1/tasks/productivity/goals".to_owned(), 8192),
        ("POST", "/api/v1/tasks/reorder".to_owned(), 40_960),
        ("POST", "/api/v1/tasks/reorder-day".to_owned(), 20_480),
        (
            "POST",
            "/api/v1/tasks/reschedule-overdue".to_owned(),
            20_480,
        ),
        ("POST", "/api/v1/tasks/bulk".to_owned(), 8192),
        ("POST", format!("/api/v1/tasks/{id}/duplicate"), 8192),
        ("POST", format!("/api/v1/tasks/{id}/reschedule"), 8192),
        ("POST", format!("/api/v1/tasks/completions/{id}/undo"), 8192),
        ("POST", "/api/muse/token".to_owned(), 8192),
        (
            "PUT",
            "/api/integrations/google-calendar/calendars".to_owned(),
            40960,
        ),
        ("POST", "/api/integrations/github/setup".to_owned(), 8192),
        ("POST", "/api/integrations/hevy/connect".to_owned(), 8192),
        (
            "POST",
            "/api/integrations/whoop/disconnect".to_owned(),
            8192,
        ),
        ("POST", "/api/uploads/presign".to_owned(), 8192),
        ("POST", "/api/v1/me/picture-uploads".to_owned(), 8192),
        ("PUT", "/api/v1/me/picture".to_owned(), 8192),
        ("PATCH", "/api/v1/me/picture".to_owned(), 8192),
        ("DELETE", "/api/v1/me/picture".to_owned(), 8192),
        ("PUT", "/api/v1/push/device".to_owned(), 8192),
        ("PATCH", "/api/v1/push/device".to_owned(), 8192),
        ("DELETE", "/api/v1/push/device".to_owned(), 8192),
        ("PUT", "/api/v1/apple-health".to_owned(), 8192),
        ("DELETE", "/api/v1/apple-health".to_owned(), 8192),
        ("DELETE", format!("/api/v1/connector-tokens/{id}"), 8192),
        ("DELETE", format!("/api/v1/ai-apps/{id}"), 8192),
        ("DELETE", "/api/v1/connections/spotify".to_owned(), 8192),
        ("POST", "/api/v1/connections/hevy/sync".to_owned(), 8192),
        ("POST", "/api/v1/settings/account-deletion".to_owned(), 8192),
        ("POST", "/api/uploads/complete".to_owned(), 8192),
        ("POST", "/api/nutrition/photos/uploads".to_owned(), 8192),
        ("POST", "/api/watching/entries".to_owned(), 8192),
        ("POST", "/api/profile/set-picture".to_owned(), 8192),
        ("POST", format!("/api/watching/entries/{id}/episodes"), 8192),
        ("POST", "/api/watching/logs".to_owned(), 8192),
        ("POST", format!("/api/watching/entries/{id}/logs"), 8192),
        ("POST", "/api/watching/imports".to_owned(), 1_048_576),
        ("POST", "/api/watching/imports/upload".to_owned(), 8192),
        ("POST", format!("/api/watching/imports/{id}/match"), 8192),
        ("POST", format!("/api/watching/imports/{id}/confirm"), 8192),
        ("POST", "/api/v1/watching/imports".to_owned(), 1_048_576),
        ("POST", "/api/v1/watching/imports/uploads".to_owned(), 8192),
        ("POST", format!("/api/v1/watching/imports/{id}/start"), 8192),
        (
            "PATCH",
            format!("/api/v1/watching/imports/{id}/rows/0"),
            8192,
        ),
        ("DELETE", format!("/api/v1/watching/imports/{id}"), 8192),
        ("POST", "/api/v1/watching/diary".to_owned(), 8192),
        ("POST", "/api/v1/watching/titles".to_owned(), 8192),
        ("PUT", format!("/api/v1/watching/titles/{id}/status"), 8192),
        (
            "POST",
            format!("/api/v1/watching/titles/{id}/episode-marks"),
            8192,
        ),
        ("POST", "/api/fitness/live".to_owned(), 8192),
        ("PATCH", format!("/api/fitness/live/{id}"), 1_048_576),
        ("DELETE", format!("/api/fitness/live/{id}"), 8192),
        ("POST", "/api/fitness/routines".to_owned(), 1_048_576),
        ("PATCH", format!("/api/fitness/routines/{id}"), 1_048_576),
        ("DELETE", format!("/api/fitness/routines/{id}"), 8192),
        ("POST", "/api/nutrition/entries/batch".to_owned(), 49152),
        ("POST", "/api/nutrition/check-ins".to_owned(), 8192),
        (
            "POST",
            format!("/api/nutrition/photos/uploads/{id}/attach"),
            8192,
        ),
        ("DELETE", format!("/api/nutrition/photos/{id}"), 8192),
        ("POST", "/api/recipes".to_owned(), 1_048_576),
        ("POST", "/api/oauth/consent".to_owned(), 8192),
        ("POST", "/api/recipes/match".to_owned(), 8192),
        ("POST", "/api/recipes/import".to_owned(), 8192),
        ("PUT", format!("/api/recipes/{id}"), 1_048_576),
        ("PATCH", format!("/api/recipes/{id}"), 8192),
        ("POST", format!("/api/recipes/{id}/copy"), 8192),
        ("POST", format!("/api/recipes/{id}/log"), 8192),
        ("POST", "/api/v1/nutrition/recipes".to_owned(), 1_048_576),
        (
            "POST",
            "/api/v1/nutrition/recipes/match-ingredient".to_owned(),
            8192,
        ),
        ("POST", "/api/v1/nutrition/recipes/import".to_owned(), 8192),
        ("PUT", format!("/api/v1/nutrition/recipes/{id}"), 1_048_576),
        ("PATCH", format!("/api/v1/nutrition/recipes/{id}"), 8192),
        ("POST", format!("/api/v1/nutrition/recipes/{id}/copy"), 8192),
        ("POST", format!("/api/v1/nutrition/recipes/{id}/log"), 8192),
        (
            "POST",
            format!("/api/v1/nutrition/recipes/{id}/photo-uploads"),
            8192,
        ),
        ("PUT", format!("/api/v1/nutrition/recipes/{id}/photo"), 8192),
        (
            "DELETE",
            format!("/api/v1/nutrition/recipes/{id}/photo"),
            8192,
        ),
    ] {
        for (size, status) in [(limit, 401), (limit + 1, 413)] {
            let request = Request::builder()
                .method(method)
                .uri(&path)
                .body(Body::from(vec![0u8; size]))
                .unwrap();
            assert_eq!(
                enabled.clone().oneshot(request).await.unwrap().status(),
                status,
                "{method} {path}"
            );
        }
    }
    for path in ["/api/notifications/read", "/api/v1/notifications/read"] {
        for (service, bytes, status) in [
            (router(), 1, 404),
            (enabled.clone(), 1, 401),
            (enabled.clone(), 8193, 413),
        ] {
            let request = Request::builder()
                .method("POST")
                .uri(path)
                .header(AUTHORIZATION, signed(json!({"path":path, "method":"POST"})))
                .body(Body::from(vec![0u8; bytes]))
                .unwrap();
            let response = service.oneshot(request).await.unwrap();
            assert_eq!(response.status(), status);
        }
    }
}

#[tokio::test]
async fn polls_settings_and_connections_require_the_right_issuer_and_get() {
    let app = router();
    for path in [
        "/api/tasks/changes",
        "/api/v1/tasks/changes",
        "/api/settings/notifications",
        BOOK_CONNECTION,
        "/api/v1/music/connection",
        "/api/v1/music/feed-sharing",
        "/api/v1/fitness/connections",
        "/api/v1/fitness/connections/hevy/syncs",
    ] {
        let (issuer, other) = if path.starts_with("/api/v1/") {
            ("kamille-mobile", "kamille-web")
        } else {
            ("kamille-web", "kamille-mobile")
        };
        let template = path.replace("/hevy/", "/{service}/");
        for (method, iss) in [("GET", other), ("PATCH", issuer)] {
            let request = Request::builder()
                .method(method)
                .uri(path)
                .header(
                    AUTHORIZATION,
                    signed(json!({"iss":iss,"path":path,"method":method})),
                )
                .body(Body::empty())
                .unwrap();
            let response = app.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), 401, "{method} {path}");
            assert_eq!(response.headers()["x-kamille-route"], template);
            assert_eq!(response.headers()[CACHE_CONTROL], "private, no-store");
        }
    }
}

#[tokio::test]
async fn hardcover_context_is_scoped_to_the_exact_signed_path() {
    // Inspect the middleware output without issuing a provider lookup.
    let probe = Router::new()
        .fallback(|request: Request| async move {
            assert_eq!(
                request
                    .extensions()
                    .get::<book_connection::HardcoverContext>()
                    .is_some(),
                matches!(
                    request.uri().path(),
                    BOOK_CONNECTION | "/api/reading/catalog" | "/api/reading/search"
                )
            );
            StatusCode::OK
        })
        .layer(middleware::from_fn_with_state(
            Verifier::new(KEY).unwrap(),
            auth::require_user,
        ));
    for (path, iss) in [
        (BOOK_CONNECTION, "kamille-mobile"),
        ("/api/reading/catalog", "kamille-web"),
        ("/api/reading/search", "kamille-web"),
        ("/api/v1/books/connection/syncs", "kamille-mobile"),
        ("/api/v1/music/connection", "kamille-mobile"),
        ("/api/settings/notifications", "kamille-web"),
    ] {
        let request = Request::builder()
            .uri(path)
            .header(
                AUTHORIZATION,
                signed(json!({
                    "path":path, "iss":iss, "hardcover":{"configured":false,"catalog":true}
                })),
            )
            .body(Body::empty())
            .unwrap();
        assert_eq!(probe.clone().oneshot(request).await.unwrap().status(), 200);
    }
}

#[tokio::test]
async fn connection_reads_validate_context_and_history_before_sql() {
    let app = router();
    let incomplete = json!({"hardcover":{"configured":true}});
    let malformed = json!({"hardcover":{"configured":"true","catalog":true}});
    for (path, query, mut claims, status) in [
        (
            BOOK_CONNECTION,
            "?configured=true&catalog=true",
            json!({}),
            204,
        ),
        (BOOK_CONNECTION, "", incomplete, 401),
        (BOOK_CONNECTION, "", malformed, 401),
        (
            "/api/v1/music/connection",
            "?historyDays=30",
            json!({}),
            204,
        ),
        (
            "/api/v1/fitness/connections/unknown/syncs",
            "?limit=0",
            json!({}),
            404,
        ),
        (
            "/api/v1/fitness/connections/hevy/syncs",
            "?limit=0",
            json!({}),
            422,
        ),
    ] {
        claims["iss"] = json!("kamille-mobile");
        claims["path"] = json!(path);
        let request = Request::builder()
            .uri(format!("{path}{query}"))
            .header(AUTHORIZATION, signed(claims))
            .header("x-kamille-hardcover-configured", "true")
            .header("x-kamille-hardcover-catalog", "true")
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), status, "{path}{query}");
        if status == 204 {
            assert!(
                axum::body::to_bytes(response.into_body(), 0)
                    .await
                    .unwrap()
                    .is_empty()
            );
        }
    }
}

#[test]
fn pause_is_explicit_and_rejects_typos() {
    assert_eq!(writer_paused(Err(env::VarError::NotPresent)), Ok(false));
    assert_eq!(writer_paused(Ok("0".into())), Ok(false));
    assert_eq!(writer_paused(Ok("1".into())), Ok(true));
    assert!(writer_paused(Ok("true".into())).is_err());
}
