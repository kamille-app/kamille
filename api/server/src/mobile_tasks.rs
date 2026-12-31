//! Web and iPhone task search. Reads needing Inbox creation defer to Bun.
use axum::{
    Extension, Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::NaiveDate;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{ApiError, User, js_trim};

// Match normalizeTaskQuery: ECMAScript whitespace, then lowercase, then
// truncate to 100 UTF-16 code units. A supplementary character counts as two.
fn normalize(raw: &str) -> Option<String> {
    let words = raw
        .split(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>();
    let folded = words.join(" ").to_lowercase();
    let units = folded.encode_utf16().take(100).collect::<Vec<_>>();
    let truncated = String::from_utf16_lossy(&units);
    let query = js_trim(&truncated);
    (query.encode_utf16().count() >= 2).then(|| query.to_owned())
}

#[derive(FromRow)]
pub(crate) struct Match {
    pub(crate) id: Uuid,
    pub(crate) project_id: Uuid,
    project_name: String,
    is_inbox: bool,
    pub(crate) section_id: Option<Uuid>,
    pub(crate) parent_task_id: Option<Uuid>,
    pub(crate) content: String,
    description: String,
    pub(crate) priority: i16,
    pub(crate) labels: Vec<String>,
    pub(crate) due_date: Option<NaiveDate>,
    pub(crate) due_time: Option<String>,
    due_timezone: Option<String>,
    due_string: Option<String>,
    pub(crate) due_is_recurring: bool,
    due_lang: String,
    pub(crate) deadline_date: Option<NaiveDate>,
    deadline_lang: Option<String>,
    duration: Option<Value>,
    child_order: i32,
    day_order: i32,
    is_collapsed: bool,
    is_uncompletable: bool,
    checked: bool,
    completed_at: Option<String>,
    total: i64,
    done: i64,
    comment_count: i64,
    pub(crate) created_at: String,
    updated_at: String,
    version: i32,
}

impl Match {
    /// About how many bytes the task takes in a response.
    pub(crate) fn size(&self) -> usize {
        1024 + self.content.len()
            + self.description.len()
            + self
                .labels
                .iter()
                .map(|label| label.len() + 3)
                .sum::<usize>()
    }

    pub(crate) fn mobile_item(self) -> Value {
        let due = self.due_date.map(|date| {
            let zone = self.due_time.as_ref().and(self.due_timezone);
            let recurrence = self
                .due_is_recurring
                .then(|| self.due_string.unwrap_or_else(|| date.to_string()));
            json!({"date": date, "time": self.due_time, "timeZone": zone, "recurrence": recurrence})
        });
        json!({
            "id": self.id, "projectId": self.project_id,
            "sectionId": self.section_id, "parentId": self.parent_task_id,
            "title": self.content, "description": self.description,
            "priority": 5 - self.priority, "labels": self.labels,
            "due": due, "deadline": self.deadline_date, "duration": self.duration,
            "order": self.child_order, "dayOrder": self.day_order,
            "isCompletable": !self.is_uncompletable,
            "isCompleted": self.checked, "completedAt": self.completed_at,
            "subtaskCount": {"total": self.total, "completed": self.done},
            "commentCount": self.comment_count,
            "createdAt": self.created_at, "updatedAt": self.updated_at, "version": self.version
        })
    }

    pub(crate) fn web_result(self) -> Value {
        let due = self.due_date.map(|date| {
            json!({
                "date": date, "time": self.due_time, "timezone": self.due_timezone,
                "string": self.due_string.unwrap_or_else(|| date.to_string()),
                "isRecurring": self.due_is_recurring, "lang": self.due_lang
            })
        });
        let deadline = self.deadline_date.map(|date| {
            json!({
                "date": date, "lang": self.deadline_lang.as_deref().unwrap_or("en")
            })
        });
        json!({
            "project": {"name": self.project_name, "isInbox": self.is_inbox},
            "task": {
                "id": self.id, "projectId": self.project_id,
                "sectionId": self.section_id, "parentTaskId": self.parent_task_id,
                "content": self.content, "description": self.description,
                "priority": self.priority, "labels": self.labels,
                "due": due, "deadline": deadline, "duration": self.duration,
                "childOrder": self.child_order, "dayOrder": self.day_order,
                "isCollapsed": self.is_collapsed,
                "isUncompletable": self.is_uncompletable, "checked": self.checked,
                "completedAt": self.completed_at,
                "createdAt": self.created_at, "updatedAt": self.updated_at,
                "version": self.version,
                "subtasks": {"total": self.total, "done": self.done}, "commentCount": self.comment_count
            }
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Results {
    items: Vec<Value>,
    next_cursor: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct WebResults {
    results: Vec<Value>,
}

pub(crate) async fn web_search(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Json<WebResults>, ApiError> {
    // The website strips NULs and accepts missing queries. Its picker always
    // returns up to ten hits without looking up comment counts.
    let query = params
        .iter()
        .find(|(key, _)| key == "q")
        .and_then(|(_, raw)| normalize(&raw.replace('\0', "")));
    let results = match query {
        Some(text) => find(&pool, &user.id, &text, 10, false)
            .await
            .map_err(|e| ApiError::database(e, "Failed to search tasks"))?
            .into_iter()
            .map(Match::web_result)
            .collect(),
        None => Vec::new(),
    };
    Ok(Json(WebResults { results }))
}

pub(crate) async fn search(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let first = |key: &str| {
        params
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    };
    let raw_limit = first("limit").unwrap_or("10");
    let limit = raw_limit.parse::<i32>().ok().filter(|n| {
        raw_limit.len() <= 3
            && raw_limit.bytes().all(|b| b.is_ascii_digit())
            && (1..=50).contains(n)
    });
    let query = first("q");
    let mut issues = Vec::new();
    if limit.is_none() {
        issues.push(json!({"path": "limit", "message": "limit must be from 1 to 50"}));
    }
    match query {
        None => issues.push(json!({"path": "q", "message": "q is required"})),
        Some(raw) if raw.contains('\0') => {
            issues.push(json!({"path": "q", "message": "q must be text"}))
        }
        _ => {}
    }
    if !issues.is_empty() {
        return Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({"error": {
                "code": "invalid_request", "message": "The request is not valid.",
                "issues": issues,
            }})),
        )
            .into_response());
    }

    let items = match (query.and_then(normalize), limit) {
        (Some(text), Some(limit)) => find(&pool, &user.id, &text, limit, true)
            .await
            .map_err(ApiError::mobile)?
            .into_iter()
            .map(Match::mobile_item)
            .collect(),
        _ => Vec::new(),
    };
    Ok(Json(Results {
        items,
        next_cursor: None,
    })
    .into_response())
}

// Same columns and counts for search, individual tasks and mobile lists.
// Only these constant SQL fragments are interpolated. $1 is always the owner.
pub(crate) const TASK_COLUMNS: &str = r#"
    t.id, t.project_id, t.section_id,
    (SELECT parent.id FROM tasks parent
      WHERE parent.id = t.parent_task_id AND parent.user_id = $1) AS parent_task_id,
    t.content, t.description, t.priority, t.labels, t.due_date,
    left(t.due_time::text, 5) AS due_time, t.due_timezone, t.due_string,
    t.due_is_recurring, t.due_lang, t.deadline_date, t.deadline_lang,
    CASE WHEN t.duration_amount IS NOT NULL AND t.duration_unit IS NOT NULL
         THEN json_build_object('amount', t.duration_amount, 'unit', t.duration_unit)
    END AS duration,
    t.child_order, t.day_order, t.is_uncompletable, t.is_collapsed, t.checked,
    children.total, children.done,
    to_char(t.completed_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS completed_at,
    to_char(t.created_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS created_at,
    to_char(t.updated_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS updated_at, t.version"#;

pub(crate) const COMMENT_COUNT: &str = "(
    SELECT count(*) FROM todoist_links l
    JOIN todoist_comments c ON c.user_id = l.user_id AND c.remote_task_id = l.remote_id
    WHERE l.user_id = $1 AND l.kind = 'task' AND l.local_id = t.id
)";

pub(crate) const CHILD_COUNTS: &str = "
    CROSS JOIN LATERAL (
        SELECT count(*) AS total, count(*) FILTER (WHERE c.checked) AS done
          FROM tasks c
          JOIN task_projects cp ON cp.id = c.project_id AND cp.user_id = c.user_id
         WHERE c.user_id = $1 AND c.parent_task_id = t.id AND c.deleted_at IS NULL
           AND (c.section_id IS NULL OR EXISTS (
                SELECT 1 FROM task_sections cs WHERE cs.id = c.section_id AND cs.user_id = $1))
    ) children";

// Same ranking and tie breaks as findTasks. Only count children and comments
// for the page of matches. The tasks_completed_check constraint guarantees
// completedAt is null on this open-task list.
async fn find(
    pool: &PgPool,
    user_id: &str,
    query: &str,
    limit: i32,
    comments: bool,
) -> Result<Vec<Match>, sqlx::Error> {
    let sql = format!(
        r#"WITH candidates AS (
               SELECT t.id, p.name AS project_name, p.is_inbox, t.due_date, t.priority, t.created_at,
                      lower(t.content) AS name, lower(t.description) AS notes
                 FROM tasks t
                 JOIN task_projects p ON p.id = t.project_id AND p.user_id = t.user_id
                WHERE t.user_id = $1 AND t.deleted_at IS NULL AND NOT t.checked
                  AND p.deleted_at IS NULL AND p.archived_at IS NULL
                  AND (t.section_id IS NULL OR EXISTS (
                      SELECT 1 FROM task_sections s WHERE s.id = t.section_id AND s.user_id = $1))
           ), ranked AS (
               SELECT id, project_name, is_inbox, due_date, priority, created_at, greatest(
                   CASE
                     WHEN name = $2 THEN 1.0::real
                     WHEN strpos(name, $2) = 1 THEN 0.95::real
                     WHEN strpos(' ' || name, ' ' || $2) > 0 THEN 0.9::real
                     WHEN strpos(name, $2) > 0 THEN 0.8::real
                     WHEN cardinality($3::text[]) > 1 AND
                       (SELECT bool_and(strpos(name, w) > 0) FROM unnest($3::text[]) AS w)
                       THEN 0.75::real
                     WHEN strpos(notes, $2) > 0 THEN 0.6::real
                     WHEN cardinality($3::text[]) > 1 AND
                       (SELECT bool_and(strpos(name || ' ' || notes, w) > 0)
                          FROM unnest($3::text[]) AS w) THEN 0.55::real
                     ELSE 0::real
                   END,
                   least(greatest(similarity(name, $2), word_similarity($2, name),
                                  word_similarity($2, notes) * 0.8), 0.5::real)
               ) AS score
               FROM candidates
           ), page AS (
               SELECT id, project_name, is_inbox, score FROM ranked WHERE score >= 0.35
               ORDER BY score DESC, due_date NULLS LAST, priority DESC, created_at, id
               LIMIT $4
           )
           SELECT {TASK_COLUMNS}, page.project_name, page.is_inbox,
                  CASE WHEN $5 THEN {COMMENT_COUNT} ELSE 0 END AS comment_count
             FROM page JOIN tasks t ON t.id = page.id AND t.user_id = $1
             {CHILD_COUNTS}
            ORDER BY page.score DESC, t.due_date NULLS LAST, t.priority DESC, t.created_at, t.id"#,
    );
    sqlx::query_as::<_, Match>(&sql)
        .bind(user_id)
        .bind(query)
        .bind(query.split(' ').collect::<Vec<_>>())
        .bind(limit)
        .bind(comments)
        .persistent(*crate::database::PREPARE)
        .fetch_all(pool)
        .await
}

#[cfg(test)]
mod tests {
    use super::normalize;

    #[test]
    fn normalization_matches_the_javascript_string_limits() {
        assert_eq!(normalize("  a "), None);
        assert_eq!(normalize("📝").as_deref(), Some("📝"));
        assert_eq!(
            normalize("  Groceries\u{feff} \t MILK ").as_deref(),
            Some("groceries milk")
        );
        assert_eq!(normalize(&("a".repeat(99) + " 📝")), Some("a".repeat(99)));
        assert_eq!(normalize(&"📝".repeat(60)), Some("📝".repeat(50)));
    }
}
