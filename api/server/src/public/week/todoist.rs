//! Weekly goals use Todoist's own stats, including repeats which do not
//! necessarily have a corresponding completion in the local task log.
pub(in crate::public) mod client;
mod fill;
mod stats;
use super::{Contract, Repeat};
use crate::{ApiError, User, database::PREPARE, pagination::param};
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{Days, NaiveDate};
use client::{Error, Token};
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

fn task_view(current: NaiveDate, prefs: &Value, stats: &Value) -> Value {
    let settings = &prefs["weeklyGoals"];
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

pub(super) async fn linked(
    reader: &PgPool,
    writer: &PgPool,
    user: &User,
    params: &[(String, String)],
    mut change: Option<Value>,
) -> Result<Response, ApiError> {
    let mut updated = None;
    if let Some(data) = &change
        && data["goal"] == "tasks"
        && data.get("target").is_some()
    {
        if !data.as_object().is_some_and(|o| o.len() == 2)
            || !matches!(data["target"].as_u64(), Some(1..=10000))
        {
            return Err(super::invalid());
        }
        let answer = async {
            let mut token = Token::load(writer, &user.id, None).await?;
            token
                .command(
                    writer,
                    &user.id,
                    "update_goals",
                    json!({"weekly_goal":data["target"]}),
                    Uuid::new_v4(),
                )
                .await?;
            Ok(token)
        }
        .await;
        match answer {
            Ok(token) => updated = Some(token),
            Err(e) => return Ok(goal_error(e)),
        }
        change = Some(json!({"goal":"tasks","on":true}));
    }
    let mut result = super::local(reader, writer, user, params, change).await?;
    let prefs=sqlx::query_scalar::<_,Value>("SELECT jsonb_build_object('timezone',preferences->'timezone','weeklyGoals',preferences->'weeklyGoals') FROM public.user_preferences WHERE user_id=$1")
        .bind(&user.id).persistent(*PREPARE).fetch_optional(reader).await.map_err(|e|ApiError::database(e,"Failed to load weekly goals"))?.unwrap_or(Value::Null);
    let current = result["week"]
        .as_str()
        .and_then(|s| s.parse::<NaiveDate>().ok())
        .ok_or_else(super::unavailable)?;
    let (mut stats, failure) =
        read(reader, writer, &user.id, updated, Duration::from_secs(3)).await?;
    if stats.is_object() && !stats["weekLog"].is_object() {
        stats["weekLog"] = stats::merge(&Value::Null, &stats);
    }
    let mut tasks = task_view(current, &prefs, &stats);
    tasks["notice"] = match failure {
        Some(Error::Reconnect) => json!("Reconnect Todoist to see your latest tasks."),
        _ if stats.is_null() => json!("Couldn't reach Todoist just now."),
        Some(_) => json!("Couldn't reach Todoist just now. Showing what Kamille read last."),
        None => Value::Null,
    };
    let mut filling = false;
    if stats["weekLog"]["filled"] != true && !items(&stats["weekLog"]["weeks"]).is_empty() {
        let zone = crate::viewer_zone(
            reader,
            param(params, "timeZone"),
            prefs["timezone"].as_str(),
        )
        .await
        .map_err(|e| ApiError::database(e, "Failed to load time zone"))?
        .ok_or_else(super::invalid)?;
        filling = fill::start(reader.clone(), writer.clone(), user.id.clone(), zone, stats);
    }
    tasks["filling"] = json!(filling);
    result["goals"]["tasks"] = tasks;
    Ok(Json(result).into_response())
}
