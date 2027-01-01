//! How each group of routes says that a request failed.
pub use crate::repeat::Repeat;
use axum::{
    Json,
    http::{HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::json;

/// The refusal of a `clientRequestId` that came with other fields before. It may
/// have been meant as a repeat, and a new ID would then save a duplicate.
pub const REUSED_ID: &str = "This clientRequestId was already used with other fields. To repeat that call, send the same fields again. For another change, use a new clientRequestId.";

/// Whether a response says that the database was busy. An `ApiError` that
/// nobody has given a `Repeat` counts as `CheckFirst`.
pub fn busy(response: &Response) -> Option<Repeat> {
    response.extensions().get().copied()
}

#[derive(Clone, Copy, Debug)]
pub enum Contract {
    Auth,
    Web,
    App,
}
impl Contract {
    pub fn for_path(path: &str) -> Self {
        if path == "/api/v1" || path.starts_with("/api/v1/") {
            Self::App
        } else if path.starts_with("/api/auth/") {
            Self::Auth
        } else {
            Self::Web
        }
    }
    /// A handler answers 204 for what it could not finish, and that must not look like
    /// success. A read never means an empty answer, and neither does a PUT or PATCH, which
    /// answers with what it changed, perhaps after it was saved. A POST or DELETE can mean
    /// it, so there only the header of an unfinished change tells.
    pub fn business_response(self, method: Method, response: Response) -> Response {
        let unfinished = matches!(method, Method::GET | Method::PUT | Method::PATCH)
            || response
                .headers()
                .get("x-kamille-write")
                .is_some_and(|value| value == "unexecuted");
        if unfinished && response.status() == StatusCode::NO_CONTENT {
            self.error(StatusCode::SERVICE_UNAVAILABLE)
        } else {
            response
        }
    }

    pub fn limited(self, seconds: u64) -> Response {
        let mut response = self.error(StatusCode::TOO_MANY_REQUESTS);
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, seconds.into());
        response
    }
    /// The database was busy.
    pub fn busy(self, repeat: Repeat) -> Response {
        let status = StatusCode::SERVICE_UNAVAILABLE;
        let mut response = self.say(status, "unavailable", repeat.message());
        if repeat == Repeat::Safe {
            let headers = response.headers_mut();
            headers.insert(header::RETRY_AFTER, crate::lane::WAIT.into());
        }
        response.extensions_mut().insert(repeat);
        response
    }

    /// Says what a repeat would do, if `response` says that the database was
    /// busy. Any other response stays as it is.
    pub fn repeat(self, response: Response, repeat: Repeat) -> Response {
        match busy(&response) {
            Some(_) => self.busy(repeat),
            None => response,
        }
    }

    pub fn error(self, status: StatusCode) -> Response {
        let (code, message) = match status {
            StatusCode::UNAUTHORIZED => ("unauthorized", "Sign in again."),
            StatusCode::FORBIDDEN => ("forbidden", "Invalid origin."),
            StatusCode::NOT_FOUND => ("not_found", "Not found."),
            StatusCode::METHOD_NOT_ALLOWED => ("method_not_allowed", "Method not allowed."),
            StatusCode::PAYLOAD_TOO_LARGE => ("payload_too_large", "Request too large."),
            StatusCode::UNSUPPORTED_MEDIA_TYPE => ("unsupported_media_type", "Expected JSON."),
            StatusCode::TOO_MANY_REQUESTS => {
                ("rate_limited", "Too many requests. Try again later.")
            }
            StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => {
                ("invalid_request", "Invalid request.")
            }
            StatusCode::INTERNAL_SERVER_ERROR => {
                ("internal_error", "Something went wrong. Try again.")
            }
            _ => ("unavailable", "Temporarily unavailable."),
        };
        self.say(status, code, message)
    }

    fn say(self, status: StatusCode, code: &str, message: &str) -> Response {
        let body = match self {
            Self::Auth => json!({"code":code.to_ascii_uppercase(), "message":message}),
            Self::App => json!({"error":{"code":code, "message":message}}),
            Self::Web => {
                json!({"error": if status == StatusCode::UNAUTHORIZED {"Unauthorized"} else {message}})
            }
        };
        let mut response = (status, Json(body)).into_response();
        if matches!(self, Self::App) && status == StatusCode::UNAUTHORIZED {
            response
                .headers_mut()
                .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_not_finished_never_looks_like_success() {
        let empty = || StatusCode::NO_CONTENT.into_response();
        let marked = || (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]);
        for contract in [Contract::Web, Contract::App] {
            let refused = |method: Method, response: Response| {
                let response = contract.business_response(method, response);
                assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
                assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
                assert!(!response.headers().contains_key("x-kamille-write"));
            };
            for method in [Method::GET, Method::PUT, Method::PATCH] {
                refused(method, empty());
            }
            for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
                refused(method, marked().into_response());
            }
        }
    }

    #[test]
    fn an_intended_empty_answer_stays() {
        for contract in [Contract::Web, Contract::App] {
            for method in [Method::POST, Method::DELETE, Method::OPTIONS] {
                let empty = StatusCode::NO_CONTENT.into_response();
                let response = contract.business_response(method, empty);
                assert_eq!(response.status(), StatusCode::NO_CONTENT);
            }
            let saved = Json(json!({"id":1})).into_response();
            let response = contract.business_response(Method::PATCH, saved);
            assert_eq!(response.status(), StatusCode::OK);
        }
    }
}
