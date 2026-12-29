use axum::{
    Extension, Router,
    routing::{delete, patch, post},
};
use sqlx::PgPool;

use crate::task_list_mutations::{Kind, write};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/tasks/filters", post(write))
        .route("/api/tasks/filters/{id}", patch(write))
        .route("/api/tasks/filters/{id}", delete(write))
        .route("/api/v1/tasks/filters", post(write))
        .route("/api/v1/tasks/filters/{id}", patch(write))
        .route("/api/v1/tasks/filters/{id}", delete(write))
        .layer(Extension(Kind::Filter))
}
