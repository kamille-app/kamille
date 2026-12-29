//! Web task reads. Changes that enqueue Todoist syncs stay with the writer.
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    routing::get,
};
use chrono::{NaiveDateTime, SecondsFormat};
use serde::{Serialize, Serializer};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{ApiError, User};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/tasks/labels", get(labels))
        .route("/api/tasks/filters", get(filters))
        .route("/api/tasks/view-options", get(view_options))
        .route("/api/tasks/sections", get(sections))
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Label {
    id: Uuid,
    name: String,
    color: String,
    item_order: i32,
    is_favorite: bool,
    version: i32,
}

#[derive(Serialize)]
pub(crate) struct Labels {
    labels: Vec<Label>,
}

pub(crate) async fn labels(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Labels>, ApiError> {
    let labels = sqlx::query_as(
        "SELECT id, name, color, item_order, is_favorite, version
           FROM task_labels
          WHERE user_id = $1 AND deleted_at IS NULL
          ORDER BY item_order, name",
    )
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(|error| ApiError::database(error, "Failed to list labels"))?;
    Ok(Json(Labels { labels }))
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Filter {
    id: Uuid,
    name: String,
    query: String,
    color: String,
    item_order: i32,
    is_favorite: bool,
    version: i32,
}

#[derive(Serialize)]
pub(crate) struct Filters {
    filters: Vec<Filter>,
}

pub(crate) async fn filters(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Filters>, ApiError> {
    let filters = sqlx::query_as(
        "SELECT id, name, query, color, item_order, is_favorite, version
           FROM task_filters
          WHERE user_id = $1 AND deleted_at IS NULL
          ORDER BY item_order, name, created_at",
    )
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(|error| ApiError::database(error, "Failed to list filters"))?;
    Ok(Json(Filters { filters }))
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct ViewOptions {
    view_key: String,
    grouped_by: Option<String>,
    sorted_by: Option<String>,
    sort_order: Option<String>,
    show_completed: bool,
    priority: Option<i16>,
    label: Option<String>,
    version: i32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Views {
    view_options: Vec<ViewOptions>,
}

pub(crate) async fn view_options(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Views>, ApiError> {
    let view_options = sqlx::query_as(
        "SELECT view_key, grouped_by, sorted_by, sort_order, show_completed,
                priority_filter AS priority, label_filter AS label, version
           FROM task_view_options
          WHERE user_id = $1",
    )
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(|error| ApiError::database(error, "Failed to list view options"))?;
    Ok(Json(Views { view_options }))
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Section {
    id: Uuid,
    project_id: Uuid,
    name: String,
    description: String,
    section_order: i32,
    is_collapsed: bool,
    is_archived: bool,
    #[serde(serialize_with = "iso_millis")]
    created_at: NaiveDateTime,
    #[serde(serialize_with = "iso_millis")]
    updated_at: NaiveDateTime,
    version: i32,
}

// Postgres stores UTC without a zone. Match Date.toISOString(), including .000Z.
fn iso_millis<S: Serializer>(value: &NaiveDateTime, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&value.and_utc().to_rfc3339_opts(SecondsFormat::Millis, true))
}

#[derive(Serialize)]
pub(crate) struct Sections {
    sections: Vec<Section>,
}

// URLSearchParams.get uses the first value. ArkType's string.uuid accepts
// hyphenated UUIDs of versions 1–8, plus nil and max.
fn section_project_id(params: &[(String, String)]) -> Result<Option<Uuid>, ApiError> {
    let Some((_, value)) = params.iter().find(|(key, _)| key == "projectId") else {
        return Ok(None);
    };
    if value.is_empty() {
        return Ok(None);
    }
    crate::parse_uuid(value)
        .map(Some)
        .ok_or_else(|| ApiError::not_found("Project not found"))
}

pub(crate) async fn sections(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Json<Sections>, ApiError> {
    let project = section_project_id(&params)?;
    let sections = sqlx::query_as(
        "SELECT id, project_id, name, description, section_order, is_collapsed,
                archived_at IS NOT NULL AS is_archived, created_at, updated_at, version
           FROM task_sections s
          WHERE user_id = $1 AND deleted_at IS NULL
            AND EXISTS (SELECT 1 FROM task_projects p WHERE p.id = s.project_id AND p.user_id = s.user_id)
            AND ($2::uuid IS NULL OR project_id = $2)
          ORDER BY section_order, created_at, id",
    )
    .bind(&user.id)
    .bind(project)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(|error| ApiError::database(error, "Failed to list sections"))?;
    Ok(Json(Sections { sections }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_use_utc_with_millisecond_precision() {
        let section = Section {
            id: Uuid::nil(),
            project_id: Uuid::max(),
            name: "Home".into(),
            description: String::new(),
            section_order: 1,
            is_collapsed: false,
            is_archived: true,
            created_at: "2025-04-05T17:12:09".parse().unwrap(),
            updated_at: "2025-04-05T17:13:09.123999".parse().unwrap(),
            version: 3,
        };
        let value = serde_json::to_value(section).unwrap();
        assert_eq!(value["createdAt"], "2025-04-05T17:12:09.000Z");
        assert_eq!(value["updatedAt"], "2025-04-05T17:13:09.123Z");
    }

    #[test]
    fn project_id_uses_the_first_value_and_ignores_empty_filters() {
        let pair = |value: &str| (String::from("projectId"), value.to_owned());
        assert!(matches!(section_project_id(&[]), Ok(None)));
        assert!(matches!(
            section_project_id(&[pair(""), pair("bad")]),
            Ok(None)
        ));
        let id = Uuid::parse_str("12345678-1234-4123-8123-123456789abc").unwrap();
        for valid in [id, Uuid::nil(), Uuid::max()] {
            let result =
                section_project_id(&[pair(&valid.to_string().to_uppercase()), pair("bad")]);
            assert!(matches!(result, Ok(Some(parsed)) if parsed == valid));
        }
        for invalid in [
            "not-a-uuid",
            "12345678123441238123123456789abc",
            "12345678-1234-9123-8123-123456789abc",
            "12345678-1234-4123-0123-123456789abc",
        ] {
            assert!(section_project_id(&[pair(invalid)]).is_err());
        }
    }
}
