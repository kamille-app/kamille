//! Credentialed requests from a separately hosted SPA. OAuth discovery and
//! token endpoints retain their own, cookie-free protocol policy.
use super::*;
use axum::http::HeaderValue;

pub(super) fn allowed(headers: &HeaderMap, site: &str) -> bool {
    headers.get_all(header::ORIGIN).iter().count() == 1
        && headers[header::ORIGIN] == site
        && headers.get_all("sec-fetch-site").iter().count() <= 1
        && headers
            .get("sec-fetch-site")
            .is_none_or(|v| v == "same-site" || v == "same-origin")
}

pub(super) async fn serve(State(site): State<&'static str>, req: Request, next: Next) -> Response {
    let path = req.uri().path();
    let browser_api = path.starts_with("/api/") && !path.starts_with("/api/v1/");
    let approved = browser_api && allowed(req.headers(), site);
    let preflight = browser_api
        && req.method() == Method::OPTIONS
        && req
            .headers()
            .contains_key(header::ACCESS_CONTROL_REQUEST_METHOD);
    let mut res = if preflight {
        if !approved {
            return StatusCode::FORBIDDEN.into_response();
        }
        StatusCode::NO_CONTENT.into_response()
    } else {
        next.run(req).await
    };
    let redirect = res.status().is_redirection();
    let headers = res.headers_mut();
    // Auth, provider callbacks and the OAuth consent screen return to the SPA.
    if redirect && headers.contains_key(header::LOCATION) {
        let location = headers[header::LOCATION].to_str().unwrap_or_default();
        if location.starts_with('/')
            && !location.starts_with("//")
            && !location.starts_with("/api/")
            && let Ok(value) = HeaderValue::from_str(&format!("{site}{location}"))
        {
            headers.insert(header::LOCATION, value);
        }
    }
    if browser_api {
        headers.append(header::VARY, HeaderValue::from_static("Origin"));
    }
    if approved {
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            HeaderValue::from_static(site),
        );
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_CREDENTIALS,
            HeaderValue::from_static("true"),
        );
        if preflight {
            headers.insert(
                header::ACCESS_CONTROL_ALLOW_METHODS,
                HeaderValue::from_static("GET, POST, PUT, PATCH, DELETE"),
            );
            headers.insert(
                header::ACCESS_CONTROL_ALLOW_HEADERS,
                HeaderValue::from_static("Content-Type, Idempotency-Key, Cache-Control, Pragma"),
            );
            headers.insert(
                header::ACCESS_CONTROL_MAX_AGE,
                HeaderValue::from_static("600"),
            );
        } else {
            headers.insert(
                header::ACCESS_CONTROL_EXPOSE_HEADERS,
                HeaderValue::from_static("Retry-After, X-Retry-After, Idempotency-Replayed"),
            );
        }
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use tower::ServiceExt;
    const SITE: &str = "https://example.test";

    async fn request(method: Method, path: &str, origin: &str) -> Response {
        let app = Router::new()
            .route("/api/data", get(|| async { StatusCode::UNAUTHORIZED }))
            .route(
                "/api/return",
                get(|| async { axum::response::Redirect::to("/dashboard?x=1") }),
            )
            .layer(middleware::from_fn_with_state(SITE, serve));
        let mut builder = axum::http::Request::builder()
            .method(method.clone())
            .uri(path)
            .header(header::ORIGIN, origin)
            .header("sec-fetch-site", "same-site");
        if method == Method::OPTIONS {
            builder = builder.header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST");
        }
        app.oneshot(builder.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn scoped_preflight_and_error_responses() {
        let r = request(Method::OPTIONS, "/api/data", SITE).await;
        assert_eq!(r.status(), 204);
        assert_eq!(r.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], SITE);
        assert_eq!(
            r.headers()[header::ACCESS_CONTROL_ALLOW_CREDENTIALS],
            "true"
        );
        for other in [
            "null",
            "https://other.example.test",
            "https://example.test.evil",
            "http://example.test",
        ] {
            let r = request(Method::OPTIONS, "/api/data", other).await;
            assert_eq!(r.status(), 403);
            assert!(
                !r.headers()
                    .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            );
        }
        let r = request(Method::GET, "/api/data", SITE).await;
        assert_eq!(r.status(), 401);
        assert_eq!(r.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], SITE);
        for path in ["/api/v1/tasks", "/oauth/token", "/mcp"] {
            let r = request(Method::GET, path, SITE).await;
            assert!(
                !r.headers()
                    .contains_key(header::ACCESS_CONTROL_ALLOW_CREDENTIALS)
            );
        }
        let r = request(Method::GET, "/api/return", SITE).await;
        assert_eq!(
            r.headers()[header::LOCATION],
            "https://example.test/dashboard?x=1"
        );
    }
}
