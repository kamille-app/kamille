//! HTTP replies and errors in the shapes the web and mobile clients expect.
use crate::{
    connections::Undone,
    contract::{Contract, Repeat},
    database::{Error, is_busy, log},
    files, input,
    lane::Missed,
    media_jobs, pictures, uploads,
};
use axum::{
    Json,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

// Bun's Response.json() includes the charset. Preserve it on those routes.
pub fn web_json(data: serde_json::Value) -> Response {
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "application/json;charset=utf-8",
        )],
        Json(data),
    )
        .into_response()
}

pub enum ApiError {
    Web(StatusCode, &'static str),
    Mobile,
    /// The database was busy, and the route has not said what a repeat would
    /// do. Until it does with `repeat`, this is answered like a failure: with
    /// the message of a web route, or as `Mobile`.
    Waited(Option<&'static str>),
    Busy(Contract, Repeat),
}

impl ApiError {
    pub fn not_found(message: &'static str) -> Self {
        Self::Web(StatusCode::NOT_FOUND, message)
    }

    /// For a route of the app. Data that cannot be used looks the same to it as a
    /// database that failed.
    pub fn mobile(error: impl Into<Error>) -> Self {
        Self::failed(error.into(), None)
    }

    /// For a route of the website, which says what failed.
    pub fn database(error: impl Into<Error>, message: &'static str) -> Self {
        Self::failed(error.into(), Some(message))
    }

    fn failed(error: Error, message: Option<&'static str>) -> Self {
        if let Error::Database(error) = error {
            let waited = is_busy(&error);
            log(&error);
            if waited {
                return Self::Waited(message);
            }
        }
        match message {
            Some(message) => Self::Web(StatusCode::INTERNAL_SERVER_ERROR, message),
            None => Self::Mobile,
        }
    }

    /// Says what a repeat would do, if the database was busy.
    pub fn repeat(self, repeat: Repeat) -> Self {
        match self {
            Self::Waited(Some(_)) => Self::Busy(Contract::Web, repeat),
            Self::Waited(None) => Self::Busy(Contract::App, repeat),
            Self::Busy(contract, _) => Self::Busy(contract, repeat),
            other => other,
        }
    }
}

/// The answers of the website. The app mostly looks only at whether there is one.
impl From<Undone> for ApiError {
    fn from(undone: Undone) -> Self {
        match undone {
            Undone::Busy => Self::Web(
                StatusCode::CONFLICT,
                "Another connection change is in progress",
            ),
            Undone::Hidden => Self::not_found("Provider not found"),
            Undone::Unavailable => Self::Web(
                StatusCode::SERVICE_UNAVAILABLE,
                "Service temporarily unavailable",
            ),
            Undone::Database(error) => Self::database(error, "Could not update integration"),
        }
    }
}

impl Missed {
    /// The answer of a route of the app.
    pub fn app(self) -> Response {
        match self {
            Self::Busy => Contract::App.busy(Repeat::Safe),
            Self::Failed => Contract::App.error(StatusCode::INTERNAL_SERVER_ERROR),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        match self {
            Self::Web(status, message) => {
                (status, Json(json!({ "error": message }))).into_response()
            }
            Self::Mobile => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error": {
                    "code": "internal_error", "message": "Something went wrong. Try again."
                }})),
            )
                .into_response(),
            Self::Waited(message) => {
                let failure = match message {
                    Some(message) => Self::Web(StatusCode::INTERNAL_SERVER_ERROR, message),
                    None => Self::Mobile,
                };
                let mut response = failure.into_response();
                response.extensions_mut().insert(Repeat::CheckFirst);
                response
            }
            Self::Busy(contract, repeat) => contract.busy(repeat),
        }
    }
}

pub fn not_found(message: &str) -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(json!({"error": {"code": "not_found", "message": message}})),
    )
        .into_response()
}

pub fn invalid(issues: Vec<Value>) -> Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({"error": {
            "code": "invalid_request",
            "message": "The request is not valid.",
            "issues": issues,
        }})),
    )
        .into_response()
}

impl From<files::Error> for ApiError {
    fn from(error: files::Error) -> Self {
        match error {
            files::Error::Unavailable => {
                Self::Web(StatusCode::SERVICE_UNAVAILABLE, "File storage unavailable")
            }
            files::Error::Missing => Self::not_found("File not found"),
            files::Error::TooLarge => Self::Web(
                StatusCode::BAD_REQUEST,
                "Uploaded file exceeds the approved size",
            ),
            files::Error::Database(error) => Self::database(error, "Could not load file"),
        }
    }
}
impl IntoResponse for files::Error {
    fn into_response(self) -> Response {
        ApiError::from(self).into_response()
    }
}

impl From<pictures::Error> for ApiError {
    fn from(error: pictures::Error) -> Self {
        let (status, message) = match error {
            pictures::Error::Busy => (StatusCode::SERVICE_UNAVAILABLE, "Image processing busy"),
            pictures::Error::Unreadable => {
                (StatusCode::BAD_REQUEST, "The image could not be read.")
            }
            pictures::Error::TooManyPixels => {
                (StatusCode::BAD_REQUEST, "The image has too many pixels.")
            }
        };
        Self::Web(status, message)
    }
}
impl IntoResponse for pictures::Error {
    fn into_response(self) -> Response {
        ApiError::from(self).into_response()
    }
}

/// The answers of the website. The app has its own for some of these statuses.
impl From<uploads::Error> for ApiError {
    fn from(error: uploads::Error) -> Self {
        use uploads::Error;
        let (status, message) = match error {
            Error::Missing => (StatusCode::NOT_FOUND, "File not found"),
            Error::Rejected => (StatusCode::BAD_REQUEST, "Invalid request data"),
            Error::NotPending => (StatusCode::BAD_REQUEST, "File is not in pending status"),
            Error::Stale => (StatusCode::CONFLICT, "This upload is no longer pending"),
            Error::Held => (
                StatusCode::CONFLICT,
                "This photo is still being saved. Try again in two minutes.",
            ),
            Error::File(error) => return error.into(),
            Error::Picture(error) => return error.into(),
            Error::Database {
                error,
                claim,
                repeat,
            } => {
                let message = if claim {
                    "Failed to claim upload"
                } else {
                    "Failed to save file"
                };
                let error = Self::database(error, message);
                return match repeat {
                    Some(repeat) => error.repeat(repeat),
                    None => error,
                };
            }
        };
        Self::Web(status, message)
    }
}

/// For the app, while another check of the file holds it.
pub const CHECKING: &str =
    "This is still being checked. Try again in a few seconds. Sometimes it takes two minutes.";

/// Whether `uploads::verify` failed because the file is held: by another check, or by this
/// one, which could not let go of it. A repeat is refused until that has ended.
pub fn held(e: &ApiError) -> bool {
    matches!(
        e,
        ApiError::Web(StatusCode::CONFLICT, _) | ApiError::Busy(_, Repeat::CheckFirst)
    )
}

/// The answers of the app.
impl From<uploads::Unfit> for Response {
    fn from(unfit: uploads::Unfit) -> Self {
        let (field, message) = match unfit {
            uploads::Unfit::Type => ("contentType", "Expected a JPEG, PNG, GIF or WebP picture."),
            uploads::Unfit::Size => ("sizeBytes", "Invalid picture size."),
            uploads::Unfit::NoStorage => {
                return Contract::App.error(StatusCode::SERVICE_UNAVAILABLE);
            }
        };
        input::invalid(true, field, message)
    }
}
impl IntoResponse for uploads::SignedPut {
    fn into_response(self) -> Response {
        let reply = json!({"id":self.id,"putUrl":self.url,"headers":{"Content-Type":self.mime},"putExpiresAt":self.put_until,"useBefore":self.use_until});
        let mut response = (StatusCode::CREATED, Json(reply)).into_response();
        if self.replayed {
            let headers = response.headers_mut();
            headers.insert(
                "idempotency-replayed",
                header::HeaderValue::from_static("true"),
            );
        }
        response
    }
}

/// The answers of the website.
impl From<media_jobs::Error> for Response {
    fn from(error: media_jobs::Error) -> Self {
        const FAILED: &str = "Failed to update media";
        let busy = StatusCode::TOO_MANY_REQUESTS;
        let error = match error {
            media_jobs::Error::Limited => ApiError::Web(busy, "Too many requests"),
            media_jobs::Error::Database(e) => ApiError::database(e, FAILED).repeat(Repeat::Safe),
            media_jobs::Error::Unread(e) => {
                ApiError::database(e, FAILED).repeat(Repeat::CheckFirst)
            }
            media_jobs::Error::Unavailable => {
                ApiError::Web(StatusCode::SERVICE_UNAVAILABLE, "Media service unavailable")
            }
            media_jobs::Error::Refused {
                status,
                body,
                retry_after,
            } => {
                let status = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
                let mut response = (status, Json(body)).into_response();
                if let Some(seconds) = retry_after {
                    let headers = response.headers_mut();
                    headers.insert(header::RETRY_AFTER, seconds.into());
                }
                return response;
            }
        };
        error.into_response()
    }
}

impl files::Link {
    /// The answer to a request for the file.
    pub fn redirect(self) -> Result<Response, ApiError> {
        let mut r = StatusCode::FOUND.into_response();
        let h = r.headers_mut();
        let location = self.url.parse();
        h.insert(
            header::LOCATION,
            location.map_err(|_| files::Error::Unavailable)?,
        );
        let scope = if self.public { "public" } else { "private" };
        let cache = format!("{scope}, max-age={}", self.seconds);
        h.insert(header::CACHE_CONTROL, cache.parse().unwrap());
        if !self.public {
            h.insert(header::VARY, header::HeaderValue::from_static("Cookie"));
        }
        Ok(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::busy;
    use axum::http::header::RETRY_AFTER;
    use sqlx::Error::{PoolClosed, PoolTimedOut};

    async fn told(answer: ApiError) -> (u16, bool, String) {
        let answer = answer.into_response();
        let status = answer.status().as_u16();
        let again = answer.headers().contains_key(RETRY_AFTER);
        let body = axum::body::to_bytes(answer.into_body(), 1024).await;
        (
            status,
            again,
            String::from_utf8(body.unwrap().into()).unwrap(),
        )
    }

    #[tokio::test]
    async fn an_upload_says_what_is_wrong_with_it() {
        use uploads::Error::{self, *};
        let failed = |claim, repeat| Error::Database {
            error: PoolTimedOut.into(),
            claim,
            repeat,
        };
        for (error, status, text) in [
            (Missing, 404, "File not found"),
            (Rejected, 400, "Invalid request data"),
            (Stale, 409, "This upload is no longer pending"),
            (
                Held,
                409,
                "This photo is still being saved. Try again in two minutes.",
            ),
            (File(files::Error::Missing), 404, "File not found"),
            (
                File(files::Error::Unavailable),
                503,
                "File storage unavailable",
            ),
            (
                File(files::Error::TooLarge),
                400,
                "Uploaded file exceeds the approved size",
            ),
            (Picture(pictures::Error::Busy), 503, "Image processing busy"),
            (
                Picture(pictures::Error::Unreadable),
                400,
                "The image could not be read.",
            ),
            (
                Picture(pictures::Error::TooManyPixels),
                400,
                "The image has too many pixels.",
            ),
            (failed(false, None), 500, "Failed to save file"),
            (failed(true, None), 500, "Failed to claim upload"),
        ] {
            // Only what is wrong with the file itself ends the upload.
            assert_eq!(error.is_final(), status == 400, "{text}");
            let error = ApiError::from(error);
            assert_eq!(held(&error), status == 409, "{text}");
            let body = json!({"error":text}).to_string();
            assert_eq!(told(error).await, (status, false, body));
        }
        let old = told(NotPending.into()).await;
        assert!(old.0 == 400 && old.2.contains("File is not in pending status"));
        let free = ApiError::from(failed(true, Some(Repeat::Safe)));
        assert!(!held(&free));
        assert_eq!(told(free).await.0, 503);
        assert!(held(&failed(false, Some(Repeat::CheckFirst)).into()));
    }

    #[test]
    fn a_change_that_waited_for_its_turn_can_come_back() {
        let failed = Missed::Failed.app();
        assert_eq!(failed.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(Missed::Busy.app().headers()[RETRY_AFTER], "5");
    }

    #[tokio::test]
    async fn a_route_says_what_a_repeat_would_do() {
        for failed in [|e| ApiError::database(e, "Failed"), ApiError::mobile] {
            let (status, again, text) = told(failed(PoolTimedOut).repeat(Repeat::Safe)).await;
            assert_eq!((status, again), (503, true));
            assert!(text.contains("Nothing was wrong with your request"));
            let saved = failed(PoolTimedOut).repeat(Repeat::CheckFirst);
            let (status, again, text) = told(saved).await;
            assert_eq!((status, again), (503, false));
            assert!(text.contains("may have been saved") && !text.contains("Nothing"));
        }
    }

    #[tokio::test]
    async fn other_failures_and_other_routes_stay_as_they_were() {
        for failed in [|e| ApiError::database(e, "Failed"), ApiError::mobile] {
            let real = told(failed(PoolClosed)).await;
            assert_eq!((real.0, real.1), (500, false));
            assert_eq!(told(failed(PoolClosed).repeat(Repeat::Safe)).await, real);
            // A route that says nothing about a repeat answers as before.
            assert_eq!(told(failed(PoolTimedOut)).await, real);
        }
    }

    #[test]
    fn an_answer_keeps_that_the_database_was_busy() {
        let waited = ApiError::mobile(PoolTimedOut).into_response();
        assert_eq!(busy(&waited), Some(Repeat::CheckFirst));
        let told = Contract::App.repeat(waited, Repeat::Safe);
        assert_eq!(told.headers()[RETRY_AFTER], "5");
        let real = Contract::App.repeat(ApiError::Mobile.into_response(), Repeat::Safe);
        assert_eq!(real.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(busy(&real), None);
    }
}
