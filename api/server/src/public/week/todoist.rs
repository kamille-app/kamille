//! Weekly goals use Todoist's own stats, including repeats which do not
//! necessarily have a corresponding completion in the local task log.
pub(in crate::public) mod client;
mod fill;
pub(super) use fill::start as fill;
mod stats;
use crate::{ApiError, database::PREPARE};
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{Days, NaiveDate};
use client::{Error, Token};
use kamille_platform::contract::{Contract, Repeat};
use serde_json::{Value, json};
use sqlx::PgPool;
use stats::items;
use std::{
    collections::{BTreeMap, HashMap},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use tokio::sync::watch;
use uuid::Uuid;

type Answer = Result<Value, Error>;
type Refresh = watch::Receiver<Option<Answer>>;
type Running = Mutex<HashMap<String, (Instant, Refresh)>>;

fn start(pool: PgPool, user: String, token: Option<Token>) -> Result<Refresh, Error> {
    static RUNNING: OnceLock<Running> = OnceLock::new();
    let mut running = RUNNING
        .get_or_init(Mutex::default)
        .lock()
        .map_err(|_| Error::Unreachable)?;
    running.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(60));
    if token.is_none()
        && let Some((_, rx)) = running.get(&user)
    {
        return Ok(rx.clone());
    }
    if running.len() >= 1000 {
        return Err(Error::Unreachable);
    }
    let (tx, rx) = watch::channel(None);
    running.insert(user.clone(), (Instant::now(), rx.clone()));
    tokio::spawn(async move {
        let result = async {
            let token = match token {
                Some(t) => t,
                None => Token::load(&pool, &user, None).await?,
            };
            stats::refresh(&pool, &user, token).await
        }
        .await;
        tx.send_replace(Some(result));
    });
    Ok(rx)
}

pub(in crate::public) async fn read(
    reader: &PgPool,
    writer: &PgPool,
    user: &str,
    token: Option<Token>,
    wait: Duration,
) -> Result<(Value, Option<Error>), ApiError> {
    let cached=sqlx::query_as::<_,(Value,bool)>("SELECT stats,fetched_at>now()-interval '60 seconds' FROM public.todoist_productivity WHERE user_id=$1")
        .bind(user).persistent(*PREPARE).fetch_optional(reader).await.map_err(|e|ApiError::database(e,"Failed to read karma"))?;
    let (saved, fresh) = cached.unwrap_or((Value::Null, false));
    if fresh && token.is_none() {
        return Ok((saved, None));
    }
    let answer = async {
        let mut rx = start(writer.clone(), user.to_owned(), token)?;
        let ready = rx
            .wait_for(Option::is_some)
            .await
            .map_err(|_| Error::Unreachable)?;
        ready.clone().ok_or(Error::Unreachable)?
    };
    Ok(match tokio::time::timeout(wait, answer).await {
        Ok(Ok(stats)) => (stats, None),
        Ok(Err(error)) => (saved, Some(error)),
        Err(_) => (saved, None),
    })
}

pub(in crate::public) fn goal_error(error: Error) -> Response {
    let (status, body) = match error {
        // Goals are set, so the same ones can be sent again.
        Error::Waited => return Contract::Web.busy(Repeat::Safe),
        Error::Reconnect => (
            StatusCode::CONFLICT,
            json!({"error":"Reconnect Todoist to change goals","code":"reconnect"}),
        ),
        Error::Refused => (
            StatusCode::BAD_REQUEST,
            json!({"error":"Todoist doesn't take these goals"}),
        ),
        Error::Gone | Error::Unreachable => (
            StatusCode::BAD_GATEWAY,
            json!({"error":"Couldn't reach Todoist just now."}),
        ),
    };
    (status, Json(body)).into_response()
}

fn task_view(current: NaiveDate, settings: &Value, stats: &Value) -> Value {
    let paused = items(&settings["pausedWeeks"]);
    let mut log = BTreeMap::new();
    let mut started = false;
    for item in items(&stats["weekLog"]["weeks"]) {
        let Some(d) = item["week"]
            .as_str()
            .and_then(|s| s.parse::<NaiveDate>().ok())
        else {
            continue;
        };
        started |= item["completed"].as_u64().unwrap_or_default() > 0;
        log.insert(
            d,
            (
                item["goal"].as_u64(),
                started.then(|| item["completed"].as_u64()).flatten(),
            ),
        );
    }
    let current_target = stats["goals"]["weeklyGoal"].as_u64();
    let mut weeks = Vec::new();
    let mut continuing = true;
    let mut streak = 0;
    let mut day = current;
    while continuing || weeks.len() < 12 {
        let (target, count) = log.get(&day).copied().unwrap_or_default();
        let target = if day == current {
            current_target
        } else {
            target.or(current_target)
        }
        .filter(|&n| n > 0);
        let count = count.or_else(|| (day == current).then_some(0));
        let state = if paused.contains(&json!(day)) {
            "paused"
        } else if count.zip(target).is_some_and(|(c, t)| c >= t) {
            "hit"
        } else if day == current {
            if target.is_none() { "none" } else { "open" }
        } else if stats::reached(stats, day) {
            "hit"
        } else if target.is_none() || count.is_none() {
            "none"
        } else {
            "missed"
        };
        if continuing {
            match state {
                "hit" => streak += 1,
                "paused" | "open" => {}
                _ => continuing = false,
            }
        }
        if weeks.len() < 12 {
            weeks.push(json!({"week":day,"target":target,"count":count,"state":state}));
        }
        day = day - Days::new(7);
    }
    weeks.reverse();
    let now = &weeks[11];
    json!({"source":"todoist","on":settings["tasks"]["off"]!=true && !now["target"].is_null(),
        "target":now["target"],"count":now["count"],"weeks":weeks,"streak":streak})
}

/// A new weekly target for tasks is saved in Todoist, where the goal is. What is left of the
/// change turns the goal on here. The token is for reading the goal afterwards.
pub(super) async fn save_target(
    writer: &PgPool,
    user: &str,
    change: &mut Option<Value>,
) -> Result<Option<Token>, Response> {
    let Some(data) = change
        .as_ref()
        .filter(|data| data["goal"] == "tasks" && data.get("target").is_some())
    else {
        return Ok(None);
    };
    if !data.as_object().is_some_and(|o| o.len() == 2)
        || !matches!(data["target"].as_u64(), Some(1..=10000))
    {
        let invalid = ApiError::Web(StatusCode::BAD_REQUEST, "Invalid request data");
        return Err(invalid.into_response());
    }
    let answer = async {
        let mut token = Token::load(writer, user, None).await?;
        token
            .command(
                writer,
                user,
                "update_goals",
                json!({"weekly_goal":data["target"]}),
                Uuid::new_v4(),
            )
            .await?;
        Ok(token)
    }
    .await;
    let token = answer.map_err(goal_error)?;
    *change = Some(json!({"goal":"tasks","on":true}));
    Ok(Some(token))
}

/// The weekly goal for tasks of somebody with Todoist.
pub(super) struct Goal {
    pub answer: Value,
    /// What is saved, if weeks before it are missing. `fill` reads them.
    pub missing: Option<Value>,
}

/// `settings` are the person's weekly goals, and `current` is the Monday of this week.
pub(super) async fn goal(
    reader: &PgPool,
    writer: &PgPool,
    user: &str,
    token: Option<Token>,
    settings: &Value,
    current: NaiveDate,
) -> Result<Goal, ApiError> {
    let (mut stats, failure) = read(reader, writer, user, token, Duration::from_secs(3)).await?;
    if stats.is_object() && !stats["weekLog"].is_object() {
        stats["weekLog"] = stats::merge(&Value::Null, &stats);
    }
    let mut answer = task_view(current, settings, &stats);
    answer["notice"] = match failure {
        Some(Error::Reconnect) => json!("Reconnect Todoist to see your latest tasks."),
        _ if stats.is_null() => json!("Couldn't reach Todoist just now."),
        Some(_) => json!("Couldn't reach Todoist just now. Showing what Kamille read last."),
        None => Value::Null,
    };
    let missing =
        stats["weekLog"]["filled"] != true && !items(&stats["weekLog"]["weeks"]).is_empty();
    Ok(Goal {
        answer,
        missing: missing.then_some(stats),
    })
}
