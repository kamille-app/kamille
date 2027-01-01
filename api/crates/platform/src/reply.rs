//! HTTP replies and errors in the shapes the web and mobile clients expect.
use crate::{
    contract::{Contract, Repeat},
    database::{Error, is_busy, waited_for},
};
use axum::{
    Json,
    http::StatusCode,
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
            Self::log_database_error(error);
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

    pub fn log_database_error(error: sqlx::Error) {
        // No SQL, bind values or connection details in logs or responses.
        let code = error.as_database_error().and_then(|e| e.code());
        tracing::error!(
            sql_state = code.as_deref().unwrap_or("unavailable"),
            waited_for = waited_for(&error),
            "database read failed"
        );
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
