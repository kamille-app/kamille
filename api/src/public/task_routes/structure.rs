use super::*;
use crate::database::PREPARE;

fn view(fields: &Fields) -> Result<Value, Response> {
    let keys = [
        "viewKey",
        "groupedBy",
        "sortedBy",
        "sortOrder",
        "showCompleted",
        "priority",
        "label",
    ];
    let mut d = selected(fields, &keys);
    for k in keys {
        let v = d.get(k).ok_or_else(|| invalid(k, "is required"))?;
        let valid = match k {
            "viewKey" => v.as_str().is_some_and(|s| {
                s.chars().count() <= 200
                    && (matches!(s, "inbox" | "today" | "upcoming")
                        || s.split_once(':').is_some_and(|(k, id)| {
                            matches!(k, "project" | "label" | "filter") && !id.is_empty()
                        }))
            }),
            "showCompleted" => v.is_boolean(),
            _ if v.is_null() => true,
            "priority" => matches!(v.as_u64(), Some(1..=4)),
            "label" => text(v, 1, 60),
            "sortOrder" => matches!(v.as_str(), Some("asc" | "desc")),
            _ => {
                matches!(
                    v.as_str(),
                    Some("added_date" | "due_date" | "deadline" | "priority" | "project")
                ) || if k == "groupedBy" {
                    v == "label"
                } else {
                    v == "alphabetically"
                }
            }
        };
        if !valid {
            return Err(invalid(k, "Invalid display option"));
        }
    }
    if d["sortedBy"].is_null() {
        d.insert("sortOrder".into(), Value::Null);
    }
    Ok(Value::Object(d))
}

pub(in crate::public) fn normalize(
    fields: &Fields,
    op: Op,
    create: bool,
) -> Result<Value, Response> {
    use Op::*;
    let keys: &[&str] = match op {
        Project => &[
            "name",
            "description",
            "color",
            "viewStyle",
            "parentProjectId",
            "isFavorite",
            "childOrder",
        ],
        Section => &["name", "description", "sectionOrder", "projectId"],
        Label => &["name", "color", "itemOrder", "isFavorite"],
        Filter => &["name", "color", "itemOrder", "isFavorite", "query"],
        View => return view(fields),
        _ => return Err(unavailable()),
    };
    let mut d = selected(fields, keys);
    if create {
        for k in ["name", "projectId", "query"] {
            if keys.contains(&k) && !d.contains_key(k) {
                return Err(invalid(k, "is required"));
            }
        }
    } else {
        d.extend(selected(fields, &["expectedVersion"]));
        if matches!(op, Project | Section) {
            d.extend(selected(fields, &["isCollapsed", "isArchived"]));
        }
        if op == Project {
            d.extend(selected(fields, &["defaultOrder"]));
        }
    }
    for (k, v) in d.iter().map(|(k, v)| (k.as_str(), v)) {
        let valid = match k {
            "name" if op == Label => {
                text(v, 1, 60)
                    && v.as_str().is_some_and(|s| {
                        !s.contains(|c: char| {
                            matches!(c, '@' | '\u{feff}') || (c.is_whitespace() && c != '\u{85}')
                        })
                    })
            }
            "name" => text(v, 1, if op == Filter { 60 } else { 120 }),
            "query" => text(v, 1, 1024),
            "color" => v
                .as_str()
                .is_some_and(crate::task_list_mutations::color_valid),
            "description" => text(v, 0, 16000),
            "viewStyle" => matches!(v.as_str(), Some("list" | "board" | "calendar")),
            "parentProjectId" if v.is_null() => true,
            "parentProjectId" | "projectId" => v.as_str().and_then(parse_uuid).is_some(),
            "expectedVersion" => v.as_u64().is_some_and(|n| n > 0),
            "isFavorite" | "isCollapsed" | "isArchived" => v.is_boolean(),
            _ => matches!(v.as_i64(), Some(-1000000..=1000000)),
        };
        if !valid {
            return Err(invalid(k, "Invalid task field"));
        }
    }
    Ok(Value::Object(d))
}

pub(in crate::public) fn refused(code: &str, reply: &Value) -> Response {
    let message = match code {
        "task_limit" | "project_limit" | "section_limit" => return local::plan_limit(code, reply),
        "label_not_found" => return missing(Op::Label),
        "filter_not_found" => return missing(Op::Filter),
        "self_parent" => "A project can't be its own parent",
        "cycle" => "A project can't move under its own sub-project",
        "inbox_parent" => "The Inbox can't have sub-projects",
        "rename_inbox" => "The Inbox can't be renamed",
        "move_inbox" => "The Inbox can't be moved under another project",
        "archive_inbox" => "The Inbox can't be archived",
        "delete_inbox" => "The Inbox can't be deleted",
        _ => return local::refused(code),
    };
    (StatusCode::BAD_REQUEST, Json(json!({"error":message}))).into_response()
}

pub(super) async fn run(
    pool: PgPool,
    actor: VerifiedWrite,
    op: Op,
    id: Option<Uuid>,
    fields: &Fields,
    delete: bool,
) -> Result<Response, Response> {
    if op == Op::Filter
        && !delete
        && let Some(q) = fields.get("query").and_then(Value::as_str)
        && let Err(message) = filter_reads::validate(js_trim(q))
    {
        return Err(invalid("query", &message));
    }
    let key = match op {
        Op::Project => "project",
        Op::Section => "section",
        Op::Label => "label",
        Op::Filter => "filter",
        Op::View => "view",
        _ => return Err(unavailable()),
    };
    let action = if delete {
        format!("delete-{key}")
    } else {
        key.to_owned()
    };
    let create = id.is_none() && op != Op::View;
    let data = if delete {
        json!({})
    } else {
        normalize(fields, op, create)?
    };
    let fail = |e| ApiError::database(e, "Failed to save task details").into_response();
    let mut tx = pool.begin().await.map_err(fail)?;
    let reply: Value =
        sqlx::query_scalar("SELECT public.kamille_api_task_structure($1,$2,$3,$4,$5)")
            .bind(actor.user_id)
            .bind(actor.operation_id)
            .bind(action)
            .bind(id)
            .bind(&data)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await
            .map_err(
                |e| match e.as_database_error().and_then(|d| d.code()).as_deref() {
                    Some("23505") if op == Op::Label => (
                        StatusCode::CONFLICT,
                        Json(json!({"error":"A label with that name already exists"})),
                    )
                        .into_response(),
                    Some("55P03") => unavailable(),
                    Some("22023") => invalid(key, "Invalid task data"),
                    _ => fail(e),
                },
            )?;
    if let Some(code) = reply["code"].as_str() {
        return Err(refused(code, &reply));
    }
    let valid = if delete {
        reply == json!({"deleted":true})
    } else if op == Op::View {
        reply["viewOptions"]["viewKey"] == data["viewKey"]
            && reply["viewOptions"]["version"].is_number()
    } else {
        reply[key]["id"]
            .as_str()
            .and_then(parse_uuid)
            .is_some_and(|v| id.is_none_or(|expected| v == expected))
            && reply[key]["version"].is_number()
            && reply[key]["name"].is_string()
    };
    if !valid {
        return Err(unavailable());
    }
    tx.commit().await.map_err(fail)?;
    Ok((
        if create {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        Json(reply),
    )
        .into_response())
}
