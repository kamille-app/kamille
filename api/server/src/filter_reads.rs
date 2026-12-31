//! Saved filters only inspect the signed-in owner's live tasks.
mod direct;
use std::collections::HashSet;

use axum::{
    Extension, Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{Days, NaiveDate};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    ApiError, User,
    database::PREPARE,
    js_trim, mobile_day,
    mobile_tasks::{CHILD_COUNTS, COMMENT_COUNT, Match, TASK_COLUMNS},
    not_found,
    pagination::param,
    parse_uuid,
};

pub(crate) async fn web(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(id): Path<String>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let Some(id) = parse_uuid(&id) else {
        return Err(ApiError::not_found("Filter not found"));
    };
    let Some(today) = param(&params, "today").and_then(calendar_date) else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    load(&pool, &user.id, id, today, None).await
}

pub(crate) async fn mobile(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(id): Path<String>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let Some(id) = parse_uuid(&id) else {
        return Ok(not_found("Filter not found."));
    };
    let (today, zone) = match mobile_day(&pool, &user.id, param(&params, "timeZone")).await {
        Ok(day) => day,
        Err(response) => return Ok(response),
    };
    load(&pool, &user.id, id, today, Some(zone)).await
}

#[derive(Default)]
struct Names {
    projects: Vec<(Uuid, String, Option<Uuid>)>,
    sections: Vec<(Uuid, String)>,
}

async fn load(
    pool: &PgPool,
    owner: &str,
    id: Uuid,
    today: NaiveDate,
    zone: Option<String>,
) -> Result<Response, ApiError> {
    let mobile = zone.is_some();
    let error = |e| {
        if mobile {
            ApiError::mobile(e)
        } else {
            ApiError::database(e, "Failed to list filter tasks")
        }
    };
    let filter = sqlx::query_scalar::<_, Value>(
        "SELECT jsonb_build_object('id',id,'name',name,'query',query,'color',color,
            'isFavorite',is_favorite,'version',version,
            CASE WHEN $3 THEN 'order' ELSE 'itemOrder' END, item_order)
           FROM task_filters WHERE id=$2 AND user_id=$1 AND deleted_at IS NULL",
    )
    .bind(owner)
    .bind(id)
    .bind(mobile)
    .persistent(*PREPARE)
    .fetch_optional(pool)
    .await
    .map_err(error)?;
    let Some(filter) = filter else {
        return if mobile {
            Ok(not_found("Filter not found."))
        } else {
            Err(ApiError::not_found("Filter not found"))
        };
    };
    let query = filter["query"].as_str().unwrap_or_default();
    let mut names = Names::default();
    if query.contains('#') {
        names.projects = sqlx::query_as(
            "SELECT id,name,parent_project_id FROM task_projects
             WHERE user_id=$1 AND deleted_at IS NULL AND archived_at IS NULL",
        )
        .bind(owner)
        .persistent(*PREPARE)
        .fetch_all(pool)
        .await
        .map_err(error)?;
    }
    if query.contains('/') {
        names.sections = sqlx::query_as(
            "SELECT id,name FROM task_sections WHERE user_id=$1 AND deleted_at IS NULL",
        )
        .bind(owner)
        .persistent(*PREPARE)
        .fetch_all(pool)
        .await
        .map_err(error)?;
    }
    let groups = match direct::compile(query, today, &names) {
        Ok(groups) => groups,
        Err(message) => return Ok(Json(if let Some(zone) = zone {
            json!({"today":today,"timeZone":zone,"filter":filter,"groups":[],"queryError":message})
        } else {
            json!({"filter":filter,"groups":[],"error":message})
        })
        .into_response()),
    };
    let sql = format!(
        "SELECT {TASK_COLUMNS}, p.name AS project_name, p.is_inbox, {COMMENT_COUNT} AS comment_count,
            dense_rank() OVER (ORDER BY t.priority DESC, t.due_date NULLS LAST,
                CASE WHEN t.due_date IS NOT NULL THEN left(t.due_time::text,5) END NULLS LAST,
                t.child_order, date_trunc('milliseconds',t.created_at)) AS position
           FROM tasks t JOIN task_projects p ON p.id=t.project_id AND p.user_id=$1
           {CHILD_COUNTS}
          WHERE t.user_id=$1 AND t.deleted_at IS NULL AND NOT t.checked
            AND p.deleted_at IS NULL AND p.archived_at IS NULL
            AND (t.section_id IS NULL OR EXISTS (
                SELECT 1 FROM task_sections s WHERE s.id=t.section_id AND s.user_id=$1))
          ORDER BY position,t.id"
    );
    let items = sqlx::query_as::<_, Match>(&sql)
        .bind(owner)
        .persistent(*PREPARE)
        .fetch_all(pool)
        .await
        .map_err(error)?;
    let mut lists = vec![Vec::new(); groups.len()];
    for task in items {
        let mut destinations = Vec::new();
        for (index, (_, matches)) in groups.iter().enumerate() {
            if matches(&task) {
                destinations.push(index);
            }
        }
        if let Some(index) = destinations.pop() {
            let data = if mobile {
                task.mobile_item()
            } else {
                task.web_result()["task"].take()
            };
            for other in destinations {
                lists[other].push(data.clone());
            }
            lists[index].push(data);
        }
    }
    let groups: Vec<_> = groups
        .into_iter()
        .zip(lists)
        .map(|((title, _), tasks)| json!({"title":title,"tasks":tasks}))
        .collect();
    Ok(Json(if let Some(zone) = zone {
        json!({"today":today,"timeZone":zone,"filter":filter,"groups":groups,"queryError":null})
    } else {
        json!({"filter":filter,"groups":groups,"error":null})
    })
    .into_response())
}

type Predicate = Box<dyn Fn(&Match) -> bool + Send + Sync>;

pub(crate) fn validate(query: &str) -> Result<(), String> {
    direct::compile(
        query,
        NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        &Names::default(),
    )
    .map(|_| ())
}

fn normal(s: &str) -> String {
    s.split(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn wildcard(pattern: &str, name: &str) -> bool {
    let name = normal(name);
    let Some((head, rest)) = pattern.split_once('*') else {
        return name == pattern;
    };
    let Some(mut remaining) = name.strip_prefix(head) else {
        return false;
    };
    let mut pieces = rest.split('*');
    let tail = pieces.next_back().unwrap_or("");
    for piece in pieces {
        let Some((_, after)) = remaining.split_once(piece) else {
            return false;
        };
        remaining = after;
    }
    remaining.ends_with(tail)
}

fn term(raw: &str, today: NaiveDate, names: &Names) -> Option<Predicate> {
    let lower = normal(raw);
    if let Some(pattern) = lower.strip_prefix('#') {
        let children = pattern.starts_with('#');
        let pattern = js_trim(pattern.strip_prefix('#').unwrap_or(pattern));
        let mut ids: HashSet<_> = names
            .projects
            .iter()
            .filter(|(_, name, _)| wildcard(pattern, name))
            .map(|(id, _, _)| *id)
            .collect();
        if children {
            loop {
                let before = ids.len();
                for (id, _, parent) in &names.projects {
                    if parent.is_some_and(|p| ids.contains(&p)) {
                        ids.insert(*id);
                    }
                }
                if before == ids.len() {
                    break;
                }
            }
        }
        return Some(Box::new(move |t| ids.contains(&t.project_id)));
    }
    if let Some(pattern) = lower.strip_prefix('/') {
        let ids: HashSet<_> = names
            .sections
            .iter()
            .filter(|(_, name)| wildcard(js_trim(pattern), name))
            .map(|(id, _)| *id)
            .collect();
        return Some(Box::new(move |t| {
            t.section_id.is_some_and(|id| ids.contains(&id))
        }));
    }
    if let Some(pattern) = lower.strip_prefix('@') {
        let pattern = js_trim(pattern).to_owned();
        return Some(Box::new(move |t| {
            t.labels.iter().any(|label| wildcard(&pattern, label))
        }));
    }
    if let Some(search) = lower.strip_prefix("search:") {
        let needle = js_trim(search).to_owned();
        if needle.is_empty() {
            return None;
        }
        return Some(Box::new(move |t| normal(&t.content).contains(&needle)));
    }
    Some(match lower.as_str() {
        "p1" | "priority 1" => Box::new(|t| t.priority == 4),
        "p2" | "priority 2" => Box::new(|t| t.priority == 3),
        "p3" | "priority 3" => Box::new(|t| t.priority == 2),
        "p4" | "priority 4" | "no priority" => Box::new(|t| t.priority == 1),
        "all" | "view all" | "no assignee" => Box::new(|_| true),
        "assigned" | "shared" => Box::new(|_| false),
        "no labels" | "no label" => Box::new(|t| t.labels.is_empty()),
        "overdue" | "od" => Box::new(move |t| t.due_date.is_some_and(|d| d < today)),
        "no date" | "no due date" => Box::new(|t| t.due_date.is_none()),
        "no time" => Box::new(|t| t.due_date.is_some() && t.due_time.is_none()),
        "recurring" => Box::new(|t| t.due_date.is_some() && t.due_is_recurring),
        "no deadline" => Box::new(|t| t.deadline_date.is_none()),
        "subtask" | "subtasks" => Box::new(|t| t.parent_task_id.is_some()),
        _ => return date_term(raw, today),
    })
}

fn calendar_date(raw: &str) -> Option<NaiveDate> {
    let day = raw.parse::<NaiveDate>().ok()?;
    (raw.len() == 10 && raw >= "0100-01-01" && day.to_string() == raw).then_some(day)
}

fn date_term(raw: &str, today: NaiveDate) -> Option<Predicate> {
    let (field, relation, value) = if let Some((key, value)) = raw.split_once(':') {
        let key = key.to_ascii_lowercase();
        let (field, relation) = key.split_once(' ').unwrap_or((&key, "on"));
        if !matches!(relation, "on" | "after" | "before") || relation == "on" && key.contains(' ') {
            return None;
        }
        let field: fn(&Match) -> Option<NaiveDate> = match field {
            "due" | "date" => |t| t.due_date,
            "deadline" => |t| t.deadline_date,
            "created" => |t| calendar_date(&t.created_at[..10]),
            _ => return None,
        };
        (
            field,
            relation.to_owned(),
            js_trim(value).to_ascii_lowercase(),
        )
    } else {
        (
            (|t: &Match| t.due_date) as fn(&Match) -> Option<NaiveDate>,
            "on".to_owned(),
            normal(raw),
        )
    };
    if relation == "on" {
        let range = value.strip_prefix("next ").unwrap_or(&value);
        if let Some(days) = range
            .strip_suffix(" days")
            .or_else(|| range.strip_suffix(" day"))
        {
            if !days.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let stop = today.checked_add_days(Days::new(days.parse().ok()?))?;
            if stop.to_string().len() != 10 {
                return None;
            }
            return Some(Box::new(move |t| {
                field(t).is_some_and(|d| d >= today && d < stop)
            }));
        }
    }
    let word = normal(&value);
    if matches!(word.as_str(), "no date" | "no due date") {
        return Some(Box::new(move |t| relation == "on" && field(t).is_none()));
    }
    let day = match word.as_str() {
        "today" => today,
        "tomorrow" | "tom" => today.succ_opt()?,
        "yesterday" => today.pred_opt()?,
        _ => {
            direct::date(&word, NaiveDate::from_ymd_opt(2026, 1, 1)?)?;
            let Some(d) = direct::date(&word, today) else {
                return Some(Box::new(|_| false));
            };
            d
        }
    };
    if day.to_string().len() != 10 {
        return None;
    }
    Some(Box::new(move |t| {
        field(t).is_some_and(|d| match relation.as_str() {
            "before" => d < day,
            "after" => d > day,
            _ => d == day,
        })
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcards_are_anchored_and_do_not_overlap() {
        assert!(wildcard("r*k*ll", "  ROCK   and Roll"));
        assert!(!wildcard("rock*k", "Rock"));
        assert!(!wildcard("a*b", "aba"));
        assert!(wildcard("**", ""));
    }
}
