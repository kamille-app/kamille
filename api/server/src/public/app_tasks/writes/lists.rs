use super::*;
use crate::{
    database::PREPARE,
    public::{
        input::invalid,
        task_routes::{Op, structure},
        week::todoist::client::{Error, Token},
    },
};
use axum::body::to_bytes;

fn goals(fields: &Fields) -> Result<Value, Response> {
    let mut command = json!({});
    for (name, to) in [
        ("daily", "dailyGoal"),
        ("weekly", "weeklyGoal"),
        ("daysOff", "daysOff"),
        ("isOnVacation", "vacationMode"),
        ("isKarmaEnabled", "karmaDisabled"),
    ] {
        if let Some(value) = fields.get(name) {
            command[to] = if name == "isKarmaEnabled" {
                json!(
                    !value
                        .as_bool()
                        .ok_or_else(|| invalid(true, name, "must be boolean"))?
                )
            } else {
                value.clone()
            };
        }
    }
    crate::task_comments::goals(command.to_string().as_bytes())
        .filter(|v| v != &json!({}))
        .ok_or_else(|| invalid(true, "", "Invalid Todoist goals"))
}

async fn prepare(action: &str, fields: &Fields) -> Result<(&'static str, Value), Response> {
    if action == "tasks.editGoals" {
        return Ok(("goals", goals(fields)?));
    }
    if action == "tasks.saveTaskViewOptions" {
        let mut d = json!({});
        for (key, to) in [
            ("view", "viewKey"),
            ("viewId", "viewId"),
            ("sortBy", "sortedBy"),
            ("groupBy", "groupedBy"),
            ("sortOrder", "sortOrder"),
            ("label", "label"),
            ("priority", "priority"),
            ("showCompleted", "showCompleted"),
        ] {
            let v = fields
                .get(key)
                .ok_or_else(|| invalid(true, key, "is required"))?;
            d[to] = if key == "priority" && !v.is_null() {
                priority(v).ok_or_else(|| invalid(true, key, "Invalid priority"))?
            } else {
                v.clone()
            };
        }
        let view = d["viewKey"].as_str().unwrap_or_default().to_owned();
        let id = d["viewId"].as_str().and_then(parse_uuid);
        if !d["viewId"].is_null() && id.is_none() {
            return Err(invalid(true, "viewId", "Invalid view ID"));
        }
        if matches!(view.as_str(), "project" | "label" | "filter") {
            let id = id.ok_or_else(|| invalid(true, "viewId", "A view ID is required"))?;
            d["viewKey"] = json!(format!("{view}:{id}"));
        } else if !matches!(view.as_str(), "inbox" | "today" | "upcoming") {
            return Err(invalid(true, "view", "Invalid view"));
        }
        let mut out = match structure::normalize(d.as_object().unwrap(), Op::View, false) {
            Ok(v) => v,
            Err(e) => return Err(phone::validation(e).await),
        };
        out["viewKey"] = json!(view);
        out["viewId"] = json!(id);
        return Ok(("view", out));
    }
    let (op, kind, remove, order) = if action.ends_with("Project") {
        (Op::Project, "project", "delete-project", "childOrder")
    } else if action.ends_with("Section") {
        (Op::Section, "section", "delete-section", "sectionOrder")
    } else if action.ends_with("Label") {
        (Op::Label, "label", "delete-label", "itemOrder")
    } else if action.ends_with("Filter") {
        (Op::Filter, "filter", "delete-filter", "itemOrder")
    } else {
        return Err(unavailable());
    };
    if action.starts_with("tasks.remove") {
        return Ok((remove, json!({})));
    }
    let create = action.starts_with("tasks.add");
    let mut d = Fields::new();
    for (key, v) in fields {
        let key = match key.as_str() {
            "name" | "description" | "query" => {
                d.insert(
                    key.clone(),
                    json!(js_trim(v.as_str().ok_or_else(|| invalid(
                        true,
                        key,
                        "must be text"
                    ))?)),
                );
                continue;
            }
            "order" => order,
            "parentId" if op == Op::Project => "parentProjectId",
            "projectId" if op == Op::Section => "projectId",
            "isFavorite" | "color" if op != Op::Section => key,
            "viewStyle" if op == Op::Project => key,
            "isArchived" if !create && matches!(op, Op::Project | Op::Section) => key,
            "isCollapsed" if !create && op == Op::Project => key,
            _ => continue,
        };
        d.insert(key.into(), v.clone());
    }
    if !create {
        if d.is_empty() {
            return Err(invalid(true, "", "send at least one field to change"));
        }
        d.insert(
            "expectedVersion".into(),
            fields
                .get("version")
                .cloned()
                .ok_or_else(|| invalid(true, "version", "is required"))?,
        );
    }
    let mut data = match structure::normalize(&d, op, create) {
        Ok(v) => v,
        Err(e) => return Err(phone::validation(e).await),
    };
    if create {
        data["newId"] = json!(phone::uuid(fields.get("id").unwrap_or(&Value::Null))?);
    }
    Ok((kind, data))
}

fn todoist_error(e: Error) -> Response {
    let (status, code, message) = match e {
        Error::Reconnect => (
            StatusCode::CONFLICT,
            "todoist_reconnect",
            "Reconnect Todoist to change goals.",
        ),
        Error::Refused => return invalid(true, "", "Todoist doesn't take these goals"),
        // The key makes a repeat do nothing twice, also in Todoist.
        Error::Waited => return Contract::App.busy(Repeat::Safe),
        _ => (
            StatusCode::BAD_GATEWAY,
            "todoist_unavailable",
            "Couldn't reach Todoist just now.",
        ),
    };
    (
        status,
        Json(json!({"error":{"code":code,"message":message}})),
    )
        .into_response()
}

pub(super) async fn write<const BODY: bool>(
    reader: &PgPool,
    writer: &PgPool,
    user: &User,
    action: &str,
    id: Option<&str>,
    input: &AppInput<true, BODY>,
) -> Result<Response, Response> {
    let (key, hash) = input.receipt.as_ref().ok_or_else(unavailable)?;
    let target = id
        .map(|s| parse_uuid(s).ok_or_else(|| invalid(true, "id", "Invalid ID")))
        .transpose()?;
    let (kind, mut data) = prepare(action, &input.fields).await?;
    let mut answer = Value::Null;
    let mut fresh = None;
    for _ in 0..2 {
        answer = sqlx::query_scalar::<_, Value>(
            "SELECT public.kamille_api_phone_lists($1,$2,$3,$4,$5,$6,$7)",
        )
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .bind(key)
        .bind(hash)
        .bind(kind)
        .bind(target)
        .bind(&data)
        .persistent(*PREPARE)
        .fetch_one(writer)
        .await
        .map_err(|e| Missed::from(e).app())?;
        let Some(account) = answer
            .get("send")
            .and_then(Value::as_str)
            .and_then(parse_uuid)
        else {
            break;
        };
        if kind != "goals" || fresh.is_some() {
            return Err(unavailable());
        }
        let mut token = Token::load(writer, &user.id, None)
            .await
            .map_err(todoist_error)?;
        if token.account != account {
            return Err(todoist_error(Error::Reconnect));
        }
        token
            .command(writer, &user.id, "update_goals", data, *key)
            .await
            .map_err(todoist_error)?;
        data = json!({"account":account});
        fresh = Some(token);
    }
    if let Some(code) = answer["code"].as_str() {
        match code{
            "version_conflict"=>{
                let current=answer::load(reader,writer,user,action,&json!({"id":target})).await?;
                return Err(answer::error(action,&json!({"code":code,"current":current})));
            }
            "not_connected"=>return Err((StatusCode::CONFLICT,Json(json!({"error":{"code":"todoist_not_connected","message":"Connect Todoist to change goals."}}))).into_response()),
            "reconnect"=>return Err(todoist_error(Error::Reconnect)),
            "label_not_found"=>return Err(crate::not_found("Label not found.")),
            "filter_not_found"=>return Err(crate::not_found("Filter not found.")),
            "idempotency_key_reused"|"name_taken"|"id_taken"|"project_not_found"|"section_not_found"|"bad_request"=>return Err(answer::error(action,&answer)),
            _=>{
                let response=structure::refused(code,&answer);
                if !response.status().is_client_error(){return Err(unavailable());}
                let (status,reason)=if response.status()==StatusCode::FORBIDDEN{(StatusCode::FORBIDDEN,"todoist_plan_limit")}else{(StatusCode::CONFLICT,"not_allowed")};
                let bytes=to_bytes(response.into_body(),4096).await.map_err(|_|unavailable())?;
                let body:Value=serde_json::from_slice(&bytes).map_err(|_|unavailable())?;
                let message=body["error"].as_str().ok_or_else(unavailable)?;
                return Err((status,Json(json!({"error":{"code":reason,"message":format!("{}.",message.trim_end_matches('.'))}}))).into_response());
            }
        }
    }
    if kind == "goals" {
        if answer["status"] != 200 {
            return Err(unavailable());
        }
        let mut response = task_routes::karma::view(reader, writer, &user.id, fresh, true).await?;
        if answer["replayed"] == true {
            response.headers_mut().insert(
                "idempotency-replayed",
                axum::http::HeaderValue::from_static("true"),
            );
        }
        return Ok(response);
    }
    answer["scheduled"] = json!(true);
    Ok(answer::present(reader, writer, user, action, Json(answer).into_response()).await)
}
