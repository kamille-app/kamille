//! How each group of routes says that a request failed.
use axum::{
    Json,
    http::{HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::json;

#[derive(Clone, Copy)]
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
    pub fn business_response(self, method: Method, response: Response) -> Response {
        // A 204 from a read means that this service could not finish it. Never
        // publish it as success.
        if method == Method::GET && response.status() == StatusCode::NO_CONTENT {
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
    fn read_handoffs_fail_closed_without_changing_empty_write_responses() {
        for contract in [Contract::Web, Contract::App] {
            let empty = || StatusCode::NO_CONTENT.into_response();
            let read = contract.business_response(Method::GET, empty());
            assert_eq!(read.status(), StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(read.headers()[header::CONTENT_TYPE], "application/json");
            let write = contract.business_response(Method::DELETE, empty());
            assert_eq!(write.status(), StatusCode::NO_CONTENT);
        }
    }
}
