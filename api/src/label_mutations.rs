use axum::{
    Extension, Router,
    routing::{delete, patch, post},
};
use sqlx::PgPool;

use crate::task_list_mutations::{Kind, write};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/tasks/labels", post(write))
        .route("/api/tasks/labels/{id}", patch(write))
        .route("/api/tasks/labels/{id}", delete(write))
        .route("/api/v1/tasks/labels", post(write))
        .route("/api/v1/tasks/labels/{id}", patch(write))
        .route("/api/v1/tasks/labels/{id}", delete(write))
        .layer(Extension(Kind::Label))
}
