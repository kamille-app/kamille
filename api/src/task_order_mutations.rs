//! Reorder local siblings. Only the changes are returned, including moved
//! siblings the request omitted. SQL collects counts in the same transaction.
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Due {
    pub(crate) date: String,
    pub(crate) time: Option<String>,
    pub(crate) timezone: Option<String>,
    pub(crate) string: String,
    pub(crate) is_recurring: bool,
    pub(crate) lang: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Deadline {
    date: String,
    lang: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Duration {
    amount: i32,
    unit: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Counts {
    pub(crate) total: u32,
    pub(crate) done: u32,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Task {
    pub(crate) id: Uuid,
    pub(crate) project_id: Uuid,
    pub(crate) section_id: Option<Uuid>,
    pub(crate) parent_task_id: Option<Uuid>,
    content: String,
    description: String,
    priority: u8,
    labels: Vec<String>,
    pub(crate) due: Option<Due>,
    deadline: Option<Deadline>,
    duration: Option<Duration>,
    pub(crate) child_order: i32,
    pub(crate) day_order: i32,
    is_collapsed: bool,
    is_uncompletable: bool,
    pub(crate) checked: bool,
    completed_at: Option<String>,
    created_at: String,
    updated_at: String,
    pub(crate) version: i32,
    pub(crate) subtasks: Counts,
    comment_count: u32,
}

pub(crate) fn valid_snapshot(t: &Task) -> bool {
    (1..=4).contains(&t.priority)
        && t.version >= 1
        && t.subtasks.done <= t.subtasks.total
        && t.completed_at.is_some() == t.checked
        && t.duration
            .as_ref()
            .is_none_or(|d| d.amount > 0 && matches!(d.unit.as_str(), "minute" | "day"))
}
