//! Todoist productivity projection. The direct web API can ask for a stale
//! snapshot when the provider fails. The private adapter requires fresh data.
use std::collections::{BTreeMap, HashMap, HashSet};

use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{
    ApiError, User,
    pagination::{invalid, param},
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/tasks/karma", get(read))
        .route("/api/v1/tasks/productivity", get(read))
}

// No row means disconnected. A connected account with no usable cache
// returns SQL NULL. Keep the web project's first appearance across days,
// then weeks, even if its local link or project is no longer available.
const READ: &str = r#"
SELECT CASE WHEN s.user_id IS NOT NULL THEN jsonb_build_object(
    'connected', true, 'notice', NULL,
    'stats', s.stats - 'weekLog',
    'fetchedAt', to_char(s.fetched_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
    'history', coalesce((
        SELECT jsonb_agg(jsonb_build_object('date', d.day, 'karma', d.karma) ORDER BY d.day)
        FROM todoist_karma_days d
        WHERE d.user_id = s.user_id AND d.day >= (now() AT TIME ZONE 'UTC')::date - 365
    ), '[]'::jsonb),
    'projects', coalesce((
        SELECT jsonb_agg(jsonb_build_object(
            'remoteProjectId', ids.remote_id, 'projectId', p.id, 'name', p.name, 'color', p.color
        ) ORDER BY ids.period_ord, ids.count_ord)
        FROM (
            SELECT DISTINCT ON (c.item->>'remoteProjectId')
                c.item->>'remoteProjectId' AS remote_id, b.ord AS period_ord, c.ord AS count_ord
            FROM jsonb_array_elements((s.stats->'days') || (s.stats->'weeks'))
                WITH ORDINALITY AS b(bucket, ord)
            CROSS JOIN LATERAL jsonb_array_elements(b.bucket->'byProject')
                WITH ORDINALITY AS c(item, ord)
            ORDER BY c.item->>'remoteProjectId', b.ord, c.ord
        ) ids
        LEFT JOIN todoist_links l ON l.user_id = s.user_id AND l.kind = 'project'
            AND l.remote_id = ids.remote_id
        LEFT JOIN task_projects p ON p.user_id = s.user_id AND p.id = l.local_id
            AND p.deleted_at IS NULL
    ), '[]'::jsonb)
) END
FROM public.kamille_api_todoist a
LEFT JOIN todoist_productivity s ON s.user_id = a.user_id AND NOT $2
    AND ($3 OR s.fetched_at > now() - interval '60 seconds')
WHERE a.user_id = $1
"#;

#[cfg(feature = "native-auth")]
pub(crate) async fn snapshot(pool: &PgPool, user: &str) -> Result<Value, ApiError> {
    let row = sqlx::query_scalar::<_, Option<Value>>(READ)
        .bind(user)
        .bind(false)
        .bind(true)
        .persistent(*crate::database::PREPARE)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::database(e, "Failed to read karma"))?;
    Ok(match row {
        None => json!({"connected":false}),
        Some(Some(value)) => value,
        Some(None) => {
            json!({"connected":true,"notice":null,"stats":null,"fetchedAt":null,"projects":[],"history":[]})
        }
    })
}

pub(crate) async fn read(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
    uri: Uri,
) -> Result<Response, ApiError> {
    let mobile = uri.path().starts_with("/api/v1/");
    let refresh = match (mobile, param(&params, "refresh")) {
        (false, value) => value == Some("1"),
        (true, None | Some("false")) => false,
        (true, Some("true")) => true,
        _ => {
            return Ok(invalid(vec![json!({
                "path": "refresh", "message": "refresh must be one of true, false"
            })]));
        }
    };
    let page = sqlx::query_scalar::<_, Option<Value>>(READ)
        .bind(&user.id)
        .bind(refresh)
        .bind(false)
        .persistent(*crate::database::PREPARE)
        .fetch_optional(&pool)
        .await
        .map_err(|error| {
            if mobile {
                ApiError::mobile(error)
            } else {
                ApiError::database(error, "Failed to read karma")
            }
        })?;
    let page = match page {
        None => json!({"connected": false}),
        Some(None) => return Ok(StatusCode::NO_CONTENT.into_response()),
        Some(Some(page)) => page,
    };
    Ok(Json(if mobile { productivity(&page) } else { page }).into_response())
}

fn items(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

pub(crate) fn productivity(page: &Value) -> Value {
    let stats = &page["stats"];
    let goals = &stats["goals"];
    let projects: HashMap<_, _> = items(&page["projects"])
        .iter()
        .filter_map(|p| Some((p["remoteProjectId"].as_str()?, p)))
        .collect();
    let by_project = |count: &Value| {
        let project = count["remoteProjectId"]
            .as_str()
            .and_then(|id| projects.get(id));
        json!({
            "projectId": project.map(|p| &p["projectId"]),
            "name": project.map(|p| &p["name"]),
            "color": project.map(|p| &p["color"]),
            "completed": count["completed"]
        })
    };
    let periods = |key: &str| {
        items(&stats[key])
            .iter()
            .map(|period| {
                let mut row = period.clone();
                row["byProject"] =
                    Value::Array(items(&period["byProject"]).iter().map(by_project).collect());
                row
            })
            .collect::<Vec<_>>()
    };
    let updates: Vec<_> = items(&stats["karmaUpdates"])
        .iter()
        .map(|update| {
            json!({
                "at": update["at"], "karma": update["newKarma"],
                "gained": update["gained"], "lost": update["lost"],
                "gainReason": reasons(&update["gainReasons"]),
                "lossReason": reasons(&update["lossReasons"])
            })
        })
        .collect();
    json!({
        "availability": if page["connected"] == true { "ready" } else { "todoist_not_connected" },
        "fetchedAt": page["fetchedAt"], "isStale": !page["notice"].is_null(),
        "karma": stats["karma"], "karmaTrend": stats["karmaTrend"],
        "karmaChange": stats["karmaLastUpdate"],
        "karmaLevel": stats["karma"].as_i64().map(level),
        "karmaHistory": series(&page["history"], stats),
        "karmaUpdates": updates, "completedTotal": stats["completedCount"],
        "days": periods("days"), "weeks": periods("weeks"),
        "goals": goals.as_object().map(|_| json!({
            "daily": goals["dailyGoal"], "weekly": goals["weeklyGoal"],
            "daysOff": goals["daysOff"], "isOnVacation": goals["vacationMode"],
            "isKarmaEnabled": goals["karmaDisabled"] != true,
            "dailyStreak": {
                "current": goals["currentDailyStreak"]["count"],
                "longest": goals["maxDailyStreak"]["count"]
            },
            "weeklyStreak": {
                "current": goals["currentWeeklyStreak"]["count"],
                "longest": goals["maxWeeklyStreak"]["count"]
            }
        }))
    })
}

// Saved days win over Todoist averages. The latest day's current score
// overrides both, even when the Todoist day differs from today's UTC date.
fn series(history: &Value, stats: &Value) -> Vec<Value> {
    let mut days = BTreeMap::new();
    for point in items(history).iter().chain(items(&stats["karmaGraph"])) {
        if let Some(date) = point["date"].as_str() {
            days.entry(date).or_insert(&point["karma"]);
        }
    }
    if let Some(date) = items(&stats["days"])
        .last()
        .and_then(|d| d["date"].as_str())
    {
        days.insert(date, &stats["karma"]);
    }
    days.into_iter()
        .map(|(date, karma)| json!({"date":date, "karma":karma}))
        .collect()
}

fn level(karma: i64) -> Value {
    const LEVELS: [(&str, i64); 8] = [
        ("Beginner", 0),
        ("Novice", 500),
        ("Intermediate", 2500),
        ("Professional", 5000),
        ("Expert", 7500),
        ("Master", 10000),
        ("Grand Master", 20000),
        ("Enlightened", 50000),
    ];
    let index = LEVELS
        .iter()
        .rposition(|&(_, min)| karma >= min)
        .unwrap_or(0);
    let (name, from) = LEVELS[index];
    let next = LEVELS
        .get(index + 1)
        .map(|(name, from)| json!({"name":name, "from":from}));
    json!({"name":name, "from":from, "next":next})
}

fn reasons(codes: &Value) -> Option<String> {
    let mut seen = HashSet::new();
    let mut result = String::new();
    for code in items(codes)
        .iter()
        .filter_map(Value::as_i64)
        .filter(|n| seen.insert(*n))
    {
        let text = match code {
            1 => "Added tasks",
            2 => "Completed tasks",
            3 => "Used advanced features",
            4 => "Used Todoist",
            5 => "Joined the beta",
            6 => "Visited Todoist's help",
            7 => "Upgraded to Pro",
            8 => "Finished the getting started guide",
            9 => "Reached the daily goal",
            10 => "Reached the weekly goal",
            50 => "Tasks overdue too long",
            51 => "Tasks postponed",
            52 => "Inactive for a while",
            _ => continue,
        };
        if result.is_empty() {
            result.push_str(text);
        } else {
            result.push_str(", ");
            result.push_str(&text.to_ascii_lowercase());
        }
    }
    (!result.is_empty()).then_some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_boundaries_and_last_level() {
        assert_eq!(level(499)["name"], "Beginner");
        assert_eq!(level(500)["name"], "Novice");
        assert_eq!(
            level(49_999)["next"],
            json!({"name":"Enlightened", "from":50000})
        );
        assert_eq!(level(50_000)["next"], Value::Null);
    }

    #[test]
    fn reasons_keep_first_occurrence_and_lowercase_later_names() {
        assert_eq!(
            reasons(&json!([99, 2, 4, 2, 7])).as_deref(),
            Some("Completed tasks, used todoist, upgraded to pro")
        );
        assert_eq!(reasons(&json!([99])), None);
    }
}
