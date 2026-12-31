//! What an account's tasks may take up in the database, with the descriptions of
//! its projects and sections. Completed and deleted ones count, because they are
//! kept. What arrives from Todoist does not come through here.
use crate::{database::PREPARE, parse_uuid};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// Twenty tasks a day for ten years are 73,000.
const TASKS: i64 = 100_000;
/// Bytes of names and descriptions.
const TEXT: i64 = 100 << 20;

pub(in crate::public) const NO_ROOM: &str = "Your account can't hold more tasks. It has room for 100,000 tasks with 100 MB of text, and completed and deleted ones count.";

/// What a request would add. A `receipt` is the website's id of the request,
/// which is kept with the task that it made.
pub(in crate::public) enum Growth {
    Create {
        text: usize,
        receipt: Option<String>,
    },
    Duplicate {
        tasks: Vec<Uuid>,
        receipts: Vec<String>,
    },
    Describe {
        table: Table,
        id: Option<Uuid>,
        text: usize,
    },
}

#[derive(Clone, Copy)]
pub(in crate::public) enum Table {
    Tasks,
    Projects,
    Sections,
}

impl Growth {
    /// What one change of several tasks adds: only duplicating them does.
    pub(in crate::public) fn bulk(fields: &Map<String, Value>) -> Option<Self> {
        if fields.get("action") != Some(&json!("duplicate")) {
            return None;
        }
        let ids = fields.get("taskIds")?.as_array()?;
        let tasks: Vec<_> = ids
            .iter()
            .filter_map(|id| parse_uuid(id.as_str()?))
            .collect();
        let receipt = fields.get("clientRequestId").and_then(Value::as_str);
        Some(Self::Duplicate {
            // Each copy keeps the id of the request with that of its original.
            receipts: receipt.map_or_else(Vec::new, |receipt| {
                tasks.iter().map(|id| format!("{receipt}:{id}")).collect()
            }),
            tasks,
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
        Growth::Create { text, receipt } => {
            if let Some(receipt) = receipt
                && sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS (SELECT FROM tasks WHERE user_id=$1 AND client_request_id=$2)",
                )
                .bind(user)
                .bind(receipt)
                .persistent(*PREPARE)
                .fetch_one(reader)
                .await?
            {
                return Ok(true);
            }
            (1, text as i64)
        }
        // The copies are the open subtasks too. UNION counts a subtask that is
        // selected with its parent once, like the copying does. Those that an
        // earlier try has made already are not made again.
        Growth::Duplicate { tasks, receipts } => {
            sqlx::query_as(
                "WITH RECURSIVE copied(id) AS (
                    SELECT t.id FROM tasks t
                     WHERE t.user_id=$1 AND t.id=ANY($2) AND t.deleted_at IS NULL
                       AND NOT EXISTS (SELECT FROM unnest($2,$3::text[]) made(id,receipt)
                           JOIN tasks c ON c.user_id=$1 AND c.client_request_id=made.receipt
                          WHERE made.id=t.id)
                    UNION
                    SELECT t.id FROM copied c JOIN tasks t ON t.parent_task_id=c.id
                     WHERE t.user_id=$1 AND t.deleted_at IS NULL AND NOT t.checked)
                 SELECT count(*), coalesce(sum(octet_length(t.content)+octet_length(t.description)),0)::bigint
                   FROM copied JOIN tasks t USING (id)",
            )
            .bind(user)
            .bind(tasks)
            .bind(receipts)
            .persistent(*PREPARE)
            .fetch_one(reader)
            .await?
        }
        Growth::Describe { table, id, text } => {
            let sql = match table {
                Table::Tasks => {
                    "SELECT octet_length(description) FROM tasks WHERE user_id=$1 AND id=$2"
                }
                Table::Projects => {
                    "SELECT octet_length(description) FROM task_projects WHERE user_id=$1 AND id=$2"
                }
                Table::Sections => {
                    "SELECT octet_length(description) FROM task_sections WHERE user_id=$1 AND id=$2"
                }
            };
            let before = if let Some(id) = id {
                sqlx::query_scalar::<_, i32>(sql)
                    .bind(user)
                    .bind(id)
                    .persistent(*PREPARE)
                    .fetch_optional(reader)
                    .await?
            } else {
                Some(0)
            };
            // Whether it exists is for the change itself to say.
            let Some(more) = before.map(|n| text as i64 - i64::from(n)).filter(|n| *n > 0) else {
                return Ok(true);
            };
            (0, more)
        }
    };
    let (held, size): (i64, i64) = sqlx::query_as(
        "SELECT count(*), (coalesce(sum(octet_length(content)+octet_length(description)),0)
            + (SELECT coalesce(sum(octet_length(description)),0) FROM task_projects WHERE user_id=$1)
            + (SELECT coalesce(sum(octet_length(description)),0) FROM task_sections WHERE user_id=$1))::bigint
           FROM tasks WHERE user_id=$1",
    )
    .bind(user)
    .persistent(*PREPARE)
    .fetch_one(reader)
    .await?;
    Ok((tasks == 0 || held + tasks <= TASKS) && size + text <= TEXT)
}
