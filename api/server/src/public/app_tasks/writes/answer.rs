//! As with a receipt created by a previous app version, return the current
//! row on replay. Never return the private receipt as the mobile answer.
use super::*;
use crate::{
    ApiError,
    database::PREPARE,
    mobile::not_found,
    mobile_tasks::{CHILD_COUNTS, COMMENT_COUNT, Match, TASK_COLUMNS},
};
use axum::{body::to_bytes, http::HeaderValue};

fn failed() -> Response {
    Contract::App.error(StatusCode::INTERNAL_SERVER_ERROR)
}

pub(super) fn error(action: &str, body: &Value) -> Response {
    let Some(code) = body["code"].as_str() else {
        return failed();
    };
    let conflict = |reason: &str, message: &str| {
        (
            StatusCode::CONFLICT,
            Json(json!({"error":{"code":reason,"message":message}})),
        )
            .into_response()
    };
    match code {
        "not_found" => not_found(match action {
            "tasks.addTask" | "tasks.addSection" | "tasks.editProject" | "tasks.removeProject" => {
                "Project not found."
            }
            "tasks.editSection" | "tasks.removeSection" => "Section not found.",
            "tasks.editLabel" | "tasks.removeLabel" => "Label not found.",
            "tasks.editFilter" | "tasks.removeFilter" => "Filter not found.",
            _ => "Task not found.",
        }),
        "project_not_found" => not_found("Project not found."),
        "section_not_found" => not_found("Section not found."),
        "completion_not_found" => not_found("Completion not found."),
        "task_not_found" => not_found("Task not found."),
        "idempotency_key_reused" => {
            conflict(code, "This Idempotency-Key belongs to another request.")
        }
        "id_taken" => conflict(code, "That id is already in use."),
        "name_taken" => conflict(code, "A label with that name already exists."),
        "version_conflict" if body["current"].is_object() => (
            StatusCode::CONFLICT,
            Json(json!({"error":{
            "code":code,"message":"This changed since you loaded it. Refresh and try again.",
            "current":body["current"]}})),
        )
            .into_response(),
        "not_latest" => conflict(
            "undo_unavailable",
            "Only the latest completion can be undone.",
        ),
        "already_open" => conflict("undo_unavailable", "This task is already open."),
        "date_changed" => conflict(
            "undo_unavailable",
            "This task's date changed since it was completed, so it can't be undone.",
        ),
        "bad_request" => super::super::super::input::invalid(true, "", "Invalid task data"),
        _ => failed(),
    }
}

pub(super) async fn present(
    reader: &PgPool,
    writer: &PgPool,
    user: &User,
    action: &str,
    reply: Response,
) -> Response {
    let status = reply.status();
    let Some(body) = decode(reply).await else {
        return failed();
    };
    if status != StatusCode::OK {
        return error(action, &body);
    }
    let Some(replayed) = body["replayed"].as_bool() else {
        return failed();
    };
    let expected = match action {
        a if a.starts_with("tasks.remove") => StatusCode::NO_CONTENT,
        a if a.starts_with("tasks.add") || a == "tasks.duplicateTask" => StatusCode::CREATED,
        _ => StatusCode::OK,
    };
    if body["status"] != expected.as_u16() || body.get("result").is_none() {
        return failed();
    }
    if !replayed
        && body["scheduled"] != true
        && action != "tasks.reorderDay"
        && sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_enqueue($1,$2,'todoist-push')")
            .bind(&user.id)
            .bind(Uuid::new_v4())
            .persistent(*PREPARE)
            .fetch_one(writer)
            .await
            .is_err()
    {
        // The change and its receipt are committed. The next scheduled sync
        // also discovers outstanding pushes through the task versions.
        tracing::warn!("Could not schedule Todoist push after a mobile task change");
    }
    let mut response = if expected == StatusCode::NO_CONTENT {
        expected.into_response()
    } else {
        match load(reader, writer, user, action, &body["result"]).await {
            Ok(value) => (expected, Json(value)).into_response(),
            Err(response) => return response,
        }
    };
    if replayed {
        response
            .headers_mut()
            .insert("idempotency-replayed", HeaderValue::from_static("true"));
    }
    response
}

async fn decode(reply: Response) -> Option<Value> {
    let bytes = to_bytes(reply.into_body(), 16 * 1024 * 1024).await.ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub(super) async fn load(
    pool: &PgPool,
    writer: &PgPool,
    user: &User,
    action: &str,
    result: &Value,
) -> Result<Value, Response> {
    if action == "tasks.bulkTasks" {
        return Ok(result.clone());
    }
    if action == "tasks.saveTaskViewOptions" {
        let response = super::super::view_options(
            State(pool.clone()),
            Extension(user.clone()),
            Extension(Writer(Some(writer.clone()))),
        )
        .await;
        let options = decode(response).await.ok_or_else(failed)?;
        return options["items"]
            .as_array()
            .ok_or_else(failed)?
            .iter()
            .find(|opt| opt["view"] == result["view"] && opt["viewId"] == result["viewId"])
            .cloned()
            .ok_or_else(|| not_found("View not found."));
    }
    if let Some(id) = result["id"].as_str().and_then(parse_uuid) {
        return structure(pool, &user.id, action, id).await;
    }
    let many = matches!(
        action,
        "tasks.reorderDay" | "tasks.reorderTasks" | "tasks.rescheduleOverdue"
    );
    let ids: Vec<Uuid> = if many {
        serde_json::from_value(result["taskIds"].clone()).map_err(|_| failed())?
    } else {
        vec![
            result["taskId"]
                .as_str()
                .and_then(parse_uuid)
                .ok_or_else(failed)?,
        ]
    };
    let sql = format!("SELECT {TASK_COLUMNS},p.name AS project_name,p.is_inbox,{COMMENT_COUNT} AS comment_count
        FROM unnest($2::uuid[]) WITH ORDINALITY AS requested(id,rank)
        JOIN public.tasks t ON t.id=requested.id AND t.user_id=$1 AND t.deleted_at IS NULL
        JOIN public.task_projects p ON p.id=t.project_id AND p.user_id=t.user_id
        {CHILD_COUNTS}
        WHERE (t.section_id IS NULL OR EXISTS (SELECT FROM public.task_sections s WHERE s.id=t.section_id AND s.user_id=$1)) AND (t.parent_task_id IS NULL OR EXISTS (SELECT FROM public.tasks a WHERE a.id=t.parent_task_id AND a.user_id=$1))
        ORDER BY requested.rank");
    let rows = sqlx::query_as::<_, Match>(&sql)
        .bind(&user.id)
        .bind(ids)
        .persistent(*PREPARE)
        .fetch_all(pool)
        .await
        .map_err(db_error)?;
    let mut items = rows.into_iter().map(Match::mobile_item);
    if many {
        let mut body = json!({"tasks":items.collect::<Vec<_>>()});
        if action == "tasks.rescheduleOverdue" {
            body["skipped"] = result["skipped"].clone()
        }
        return Ok(body);
    }
    let task = items.next().ok_or_else(|| not_found("Task not found."))?;
    if action != "tasks.completeTask" {
        return Ok(task);
    }
    let completion = if result["completionId"].is_null() {
        Value::Null
    } else {
        let id = result["completionId"]
            .as_str()
            .and_then(parse_uuid)
            .ok_or_else(failed)?;
        sqlx::query_as::<_,crate::completions::Completion>(
            r#"SELECT c.id,c.task_id,t.project_id,c.content,
                to_char(c.completed_at,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS completed_at,
                c.completed_at::text AS at,c.due_date,left(c.due_time::text,5) AS due_time,c.due_string,
                c.next_due_date,left(c.next_due_time::text,5) AS next_due_time,c.closed,c.source,
                coalesce(c.id=(SELECT latest.id FROM public.task_completions latest
                WHERE latest.user_id=c.user_id AND latest.task_id=c.task_id AND latest.undone_at IS NULL
                ORDER BY latest.completed_at DESC,latest.created_at DESC LIMIT 1),false) AS can_undo
            FROM public.task_completions c
            JOIN public.tasks t ON t.id=c.task_id AND t.user_id=c.user_id
            WHERE c.user_id=$1 AND c.id=$2"#)
            .bind(&user.id).bind(id).persistent(*PREPARE).fetch_optional(pool).await.map_err(db_error)?
            .ok_or_else(||not_found("Completion not found."))?.present(true)
    };
    Ok(json!({"task":task,"completion":completion}))
}

fn db_error(e: sqlx::Error) -> Response {
    ApiError::mobile(e).into_response()
}

async fn structure(pool: &PgPool, user: &str, action: &str, id: Uuid) -> Result<Value, Response> {
    let (missing,sql)=match action {
        "tasks.addLabel"|"tasks.editLabel"=>("Label not found.",
            "SELECT json_build_object('id',id,'name',name,'color',color,'order',item_order,
            'isFavorite',is_favorite,'version',version) FROM public.task_labels WHERE user_id=$1 AND id=$2 AND deleted_at IS NULL"),
        "tasks.addFilter"|"tasks.editFilter"=>("Filter not found.",
            "SELECT json_build_object('id',id,'name',name,'query',query,'color',color,'order',item_order,
            'isFavorite',is_favorite,'version',version) FROM public.task_filters WHERE user_id=$1 AND id=$2 AND deleted_at IS NULL"),
        "tasks.addProject"|"tasks.editProject"=>("Project not found.",
            r#"SELECT json_build_object('id',p.id,'name',p.name,'parentId',parent.id,'description',p.description,
            'color',p.color,'viewStyle',p.view_style,'order',p.child_order,'isInbox',p.is_inbox,'isFavorite',p.is_favorite,
            'isCollapsed',p.is_collapsed,'isArchived',p.archived_at IS NOT NULL,'version',p.version,
            'createdAt', to_char(p.created_at,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
            'updatedAt', to_char(p.updated_at,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'))
            FROM public.task_projects p LEFT JOIN public.task_projects parent
            ON parent.id=p.parent_project_id AND parent.user_id=p.user_id
            WHERE p.user_id=$1 AND p.id=$2 AND p.deleted_at IS NULL"#),
        "tasks.addSection"|"tasks.editSection"=>("Section not found.",
            r#"SELECT json_build_object('id',s.id,'name',s.name,'projectId',s.project_id,'description',s.description,
            'order',s.section_order,'isArchived',s.archived_at IS NOT NULL,'version',s.version,
            'createdAt', to_char(s.created_at,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
            'updatedAt', to_char(s.updated_at,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'))
            FROM public.task_sections s JOIN public.task_projects p ON p.user_id=s.user_id AND p.id=s.project_id
            WHERE s.user_id=$1 AND s.id=$2 AND s.deleted_at IS NULL"#),
        _=>return Err(failed())
    };
    sqlx::query_scalar(sql)
        .bind(user)
        .bind(id)
        .persistent(*PREPARE)
        .fetch_optional(pool)
        .await
        .map_err(db_error)?
        .ok_or_else(|| not_found(missing))
}
