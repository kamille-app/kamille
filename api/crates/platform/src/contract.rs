//! How each group of routes says that a request failed.
use axum::{
    Json,
    http::{HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

/// What the person can do after a busy database refused a request. Only the
/// route knows which one is true, so it has to say it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Repeat {
    /// Nothing was saved, or sending the same request again does nothing twice:
    /// it has an `Idempotency-Key` or another ID from the client, or it sets the
    /// same values again.
    Safe,
    /// An earlier step was saved, and a repeat would do it again or be refused.
    CheckFirst,
}
impl Repeat {
    pub fn message(self) -> &'static str {
        match self {
            Self::Safe => {
                "Kamille is busy right now. Nothing was wrong with your request. Try again in a moment."
            }
            Self::CheckFirst => {
                "Kamille is busy right now, and part of this may have been saved. Check that first, before you try again."
            }
        }
    }

    /// The result of an assistant's tool. An assistant makes up a new ID for
    /// each call, unless it is told to send the same one again.
    pub fn tool(self) -> Value {
        let text = match self {
            Self::Safe => {
                "Kamille is busy right now. Nothing was wrong with your request. Try again in a moment. If the call had a clientRequestId, send the same one with the same fields."
            }
            Self::CheckFirst => {
                "Kamille is busy right now, and this may already be saved. Try again in a moment. If the call had a clientRequestId, send the same one with the same fields, so that it is not saved twice."
            }
        };
        json!({"isError":true,"content":[{"type":"text","text":text}]})
    }
}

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
