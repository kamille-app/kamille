//! What an account's tasks may take up in the database. Completed and deleted
//! tasks count, because they are kept. Tasks that arrive from Todoist do not
//! come through here.
use crate::{database::PREPARE, parse_uuid};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// Twenty tasks a day for ten years are 73,000.
const TASKS: i64 = 100_000;
/// Bytes of names and descriptions.
const TEXT: i64 = 100 << 20;

pub(in crate::public) const NO_ROOM: &str = "Your account can't hold more tasks. It has room for 100,000 tasks with 100 MB of text, and completed and deleted ones count.";

/// What a request would add.
pub(in crate::public) enum Growth {
    Create { text: usize },
    Duplicate { tasks: Vec<Uuid> },
    Describe { task: Uuid, text: usize },
}

impl Growth {
    /// What one change of several tasks adds: only duplicating them does.
    pub(in crate::public) fn bulk(fields: &Map<String, Value>) -> Option<Self> {
        if fields.get("action") != Some(&json!("duplicate")) {
            return None;
        }
        let ids = fields.get("taskIds")?.as_array()?;
        let tasks = ids.iter().filter_map(|id| parse_uuid(id.as_str()?));
        Some(Self::Duplicate {
            tasks: tasks.collect(),
        })
    }
}

/// Whether there is room for it. Everything that adds nothing is always
/// possible, also for an account that is over its allowance.
pub(in crate::public) async fn fits(
    reader: &PgPool,
    user: &str,
    growth: Growth,
) -> Result<bool, sqlx::Error> {
    let (tasks, text) = match growth {
        Growth::Create { text } => (1, text as i64),
        // The copies are the open subtasks too. UNION counts a subtask that is
        // selected with its parent once, like the copying does.
        Growth::Duplicate { tasks } => {
            sqlx::query_as(
                "WITH RECURSIVE copied(id) AS (
                    SELECT id FROM tasks WHERE user_id=$1 AND id=ANY($2) AND deleted_at IS NULL
                    UNION
                    SELECT t.id FROM copied c JOIN tasks t ON t.parent_task_id=c.id
                     WHERE t.user_id=$1 AND t.deleted_at IS NULL AND NOT t.checked)
                 SELECT count(*), coalesce(sum(octet_length(t.content)+octet_length(t.description)),0)::bigint
                   FROM copied JOIN tasks t USING (id)",
            )
            .bind(user)
            .bind(tasks)
            .persistent(*PREPARE)
            .fetch_one(reader)
            .await?
        }
        Growth::Describe { task, text } => {
            let before = sqlx::query_scalar::<_, i32>(
                "SELECT octet_length(description) FROM tasks WHERE user_id=$1 AND id=$2",
            )
            .bind(user)
            .bind(task)
            .persistent(*PREPARE)
            .fetch_optional(reader)
            .await?;
            // Whether the task exists is for the change itself to say.
            let Some(more) = before.map(|n| text as i64 - i64::from(n)).filter(|n| *n > 0) else {
                return Ok(true);
            };
            (0, more)
        }
    };
    let (held, size): (i64, i64) = sqlx::query_as(
        "SELECT count(*), coalesce(sum(octet_length(content)+octet_length(description)),0)::bigint
           FROM tasks WHERE user_id=$1",
    )
    .bind(user)
    .persistent(*PREPARE)
    .fetch_one(reader)
    .await?;
    Ok((tasks == 0 || held + tasks <= TASKS) && size + text <= TEXT)
}
