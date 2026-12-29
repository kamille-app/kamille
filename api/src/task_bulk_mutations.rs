//! Web dates commit once. Other actions use one transaction per selected
//! root, so a refusal never undoes earlier changes or merges their sync marks.
use crate::{database::PREPARE, parse_uuid, training_week::web_date, write_auth::VerifiedWrite};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};
use std::collections::HashSet;
use uuid::Uuid;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/tasks/bulk", post(write))
        .layer(DefaultBodyLimit::max(20_480))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Input {
    action: String,
    task_ids: Vec<String>,
    target: Value,
}

struct Command {
    action: String,
    ids: Vec<Uuid>,
    data: Value,
}
fn canonical(s: &str) -> Option<Uuid> {
    parse_uuid(s).filter(|id| id.to_string() == s)
}
fn command(body: &[u8]) -> Option<Command> {
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    let Input {
        action,
        task_ids,
        target,
    } = serde_json::from_slice(body).ok()?;
    if !(1..=500).contains(&task_ids.len()) || (action != "date" && task_ids.len() > 50) {
        return None;
    }
    let mut seen = HashSet::new();
    let ids = task_ids
        .iter()
        .map(|s| canonical(s).filter(|id| seen.insert(*id)))
        .collect::<Option<Vec<_>>>()?;
    let data = match action.as_str() {
        "date" | "deadline" if target.is_null() || web_date(target.as_str()?).is_ok() => {
            json!({"date":target})
        }
        "priority" if matches!(target.as_u64(), Some(1..=4)) => json!({"priority":target}),
        "move" => {
            let [project, section] = target.as_array()?.as_slice() else {
                return None;
            };
            canonical(project.as_str()?)?;
            if !section.is_null() {
                canonical(section.as_str()?)?;
            }
            json!({"projectId":project,"sectionId":section})
        }
        "complete" | "delete" if target.is_null() => json!({}),
        _ => return None,
    };
    Some(Command { action, ids, data })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    targets: Vec<Uuid>,
    followed: usize,
    kept: usize,
}
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Receipt {
    done: usize,
    skipped: usize,
    subtasks_kept: usize,
    failed: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<&'static str>,
    completion_ids: Vec<Uuid>,
    // Selected children count as done even if their root was skipped.
    writes: usize,
}
fn selection(cmd: &Command, value: &Value) -> Option<(Vec<Uuid>, Receipt)> {
    let total = cmd.ids.len();
    if cmd.action == "date" {
        let done = usize::try_from(value["done"].as_u64()?).ok()?;
        if done > total || value != &json!({"done":done}) {
            return None;
        }
        return Some((
            vec![],
            Receipt {
                done,
                skipped: total - done,
                writes: usize::from(done > 0),
                ..Default::default()
            },
        ));
    }
    let Selection {
        targets,
        followed,
        kept,
    } = Selection::deserialize(value).ok()?;
    let mut remaining = cmd.ids.iter();
    if !value.is_object()
        || targets.len().checked_add(followed)?.checked_add(kept)? > total
        || (kept > 0 && cmd.action != "move")
        || (followed > 0 && !matches!(cmd.action.as_str(), "move" | "delete" | "complete"))
        || !targets
            .iter()
            .all(|id| remaining.any(|candidate| candidate == id))
    {
        return None;
    }
    let skipped = total - targets.len() - followed - kept;
    Some((
        targets,
        Receipt {
            done: followed,
            subtasks_kept: kept,
            skipped,
            ..Default::default()
        },
    ))
}

impl Receipt {
    fn record(&mut self, action: &str, id: Uuid, row: Value) -> Option<()> {
        if let Some(code) = row["code"].as_str() {
            if row.as_object()?.len() != 1 {
                return None;
            }
            let message = match code {
                "not_found" => "Task not found",
                "changed" => "This changed since you loaded it. Refresh and try again.",
                "project_not_found" if action == "move" => "Project not found",
                "archived" if action == "move" => "That project is archived",
                "section_not_found" if action == "move" => "Section not found",
                "wrong_project" if action == "move" => "That section belongs to another project",
                _ => return None,
            };
            self.failed += 1;
            self.error.get_or_insert(message);
        } else {
            let completion = if action == "complete" {
                let key = canonical(row["completionId"].as_str()?)?;
                if self.completion_ids.contains(&key) {
                    return None;
                }
                Some(key)
            } else {
                None
            };
            if row != json!({"id":id,"completionId":completion}) {
                return None;
            }
            if let Some(key) = completion {
                self.completion_ids.push(key);
            }
            self.done += 1;
            self.writes += 1;
        }
        Some(())
    }
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "task batch failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}
fn db_error(error: sqlx::Error) -> Response {
    failure(error.as_database_error().and_then(|e| e.code()).as_deref())
}

// Each commit has its own replay claim bound to this signed request and
// target. The parent claim guards selection, including an empty batch.
fn operation(parent: Uuid, task: Uuid) -> Uuid {
    let digest = Sha256::new()
        .chain_update(parent.as_bytes())
        .chain_update(task.as_bytes())
        .finalize();
    Uuid::from_slice(&digest[..16]).expect("16-byte identifier")
}
async fn run(
    conn: &mut PgConnection,
    user: &str,
    key: Uuid,
    ids: &[Uuid],
    action: &str,
    data: &Value,
) -> Result<Value, sqlx::Error> {
    sqlx::query_scalar("SELECT public.kamille_api_bulk_tasks($1,$2,$3,$4,$5)")
        .bind(user)
        .bind(key)
        .bind(ids)
        .bind(action)
        .bind(data)
        .persistent(*PREPARE)
        .fetch_one(conn)
        .await
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(v): Extension<VerifiedWrite>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&body).filter(|_| !headers.contains_key("x-kamille-write")) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let initial = match run(
        &mut tx,
        &v.user_id,
        v.operation_id,
        &cmd.ids,
        &cmd.action,
        &cmd.data,
    )
    .await
    {
        Ok(value) => value,
        Err(e) => return db_error(e),
    };
    if initial == json!({"code":"unexecuted"}) {
        if tx.commit().await.is_err() {
            return failure(None);
        }
        return (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response();
    }
    let Some((targets, mut result)) = selection(&cmd, &initial) else {
        return failure(None);
    };
    let action = format!("apply_{}", cmd.action);
    // Keep the first edit in the selection transaction. No later outcome
    // can authorize a local retry, including timeout or malformed receipt.
    for (index, id) in targets.into_iter().enumerate() {
        if index != 0 {
            if tx.commit().await.is_err() {
                return failure(None);
            }
            let Ok(next) = pool.begin().await else {
                return failure(None);
            };
            tx = next;
        }
        let row = match run(
            &mut tx,
            &v.user_id,
            operation(v.operation_id, id),
            &[id],
            &action,
            &cmd.data,
        )
        .await
        {
            Ok(value) => value,
            Err(e) => return db_error(e),
        };
        if result.record(&cmd.action, id, row).is_none() {
            return failure(None);
        }
    }
    if tx.commit().await.is_err() {
        return failure(None);
    }
    Json(result).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "f88da371-5838-4512-8ab5-debc49d6bf60";
    const SECOND: &str = "8ab21cd6-b4f5-4d47-8454-2d5b72d89866";
    #[test]
    fn exact_input() {
        let accepted = |v: Value| command(v.to_string().as_bytes()).is_some();
        assert!(accepted(
            json!({"action":"date","taskIds":[ID],"target":null})
        ));
        assert!(accepted(
            json!({"action":"move","taskIds":[ID],"target":[SECOND,null]})
        ));
        for bad in [
            json!({"action":"date","taskIds":[ID]}),
            json!({"action":"date","taskIds":[ID],"target":"2025-02-29"}),
            json!({"action":"priority","taskIds":[ID],"target":5}),
            json!({"action":"delete","taskIds":[ID,ID],"target":null}),
            json!({"action":"apply_delete","taskIds":[ID],"target":null}),
            json!({"action":"complete","taskIds":[ID],"target":null,"userId":"other"}),
            json!({"action":"move","taskIds":[ID],"target":[SECOND]}),
        ] {
            assert!(!accepted(bad));
        }
    }
    #[test]
    fn order_and_partial_refusals() {
        let id = canonical(ID).unwrap();
        let next = canonical(SECOND).unwrap();
        let cmd = Command {
            ids: vec![id, next],
            action: "move".into(),
            data: json!({}),
        };
        for targets in [json!([next, id]), json!([id, id])] {
            assert!(selection(&cmd, &json!({"targets":targets,"kept":0,"followed":0})).is_none());
        }
        let (_, mut receipt) =
            selection(&cmd, &json!({"targets":[id,next],"kept":0,"followed":0})).unwrap();
        receipt
            .record("move", id, json!({"id":id,"completionId":null}))
            .unwrap();
        assert!(
            receipt
                .record("move", next, json!({"code":"unexecuted"}))
                .is_none()
        );
        receipt
            .record("move", next, json!({"code":"wrong_project"}))
            .unwrap();
        assert_eq!((receipt.done, receipt.failed, receipt.writes), (1, 1, 1));
        assert_ne!(operation(id, id), operation(id, next));
    }
}
