//! HTTP replies and errors in the shapes the web and mobile clients expect.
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
}

impl ApiError {
    pub fn not_found(message: &'static str) -> Self {
        Self::Web(StatusCode::NOT_FOUND, message)
    }

    pub fn mobile(error: sqlx::Error) -> Self {
        Self::log_database_error(error);
        Self::Mobile
    }

    pub fn database(error: sqlx::Error, message: &'static str) -> Self {
        Self::log_database_error(error);
        Self::Web(StatusCode::INTERNAL_SERVER_ERROR, message)
    }

    pub fn log_database_error(error: sqlx::Error) {
        // No SQL, bind values or connection details in logs or responses.
        let code = error.as_database_error().and_then(|e| e.code());
        tracing::error!(
            sql_state = code.as_deref().unwrap_or("unavailable"),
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
