//! Read-only mobile fitness status and history. Provider refreshes, raw
//! errors and legacy stats stay with the authenticated Bun handler.
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{Duration, NaiveDateTime, SecondsFormat, Utc};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use crate::{
    ApiError, User,
    database::PREPARE,
    health_reads::app_origin,
    mobile::not_found,
    pagination::{invalid, param},
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/fitness/connections", get(connections))
        .route("/api/v1/fitness/connections/{service}/syncs", get(history))
}

const LIVE_MS: i64 = 15 * 60_000;

#[derive(FromRow)]
pub(crate) struct Connection {
    pub(crate) slug: String,
    pub(crate) display_name: String,
    pub(crate) state: String,
    pub(crate) last_synced_at: Option<NaiveDateTime>,
    pub(crate) running_since: Option<NaiveDateTime>,
    pub(crate) last_manual: Option<NaiveDateTime>,
}

impl Connection {
    pub(crate) fn present(&self, origin: &str, now: i64) -> Option<Value> {
        let name = &self.display_name;
        let state = self.state.as_str();
        let error = match state {
            "needs_reconnect" => Some(format!("{name} needs to be reconnected.")),
            "rate_limited" => Some(format!(
                "{name} asked Kamille to slow down. Kamille tries again later."
            )),
            "connected" | "not_connected" | "unavailable" => None,
            _ => return None,
        };
        let linked = !matches!(state, "not_connected" | "unavailable");
        let can_sync = linked && state != "needs_reconnect";
        // A stale run can override sync state depending on its trigger.
        // Keep that decision in Bun without exposing the trigger.
        if linked
            && self
                .running_since
                .is_some_and(|t| now - t.and_utc().timestamp_millis() >= LIVE_MS)
        {
            return None;
        }
        let retry = self
            .last_manual
            .map(|t| t + Duration::minutes(1))
            .filter(|t| can_sync && t.and_utc().timestamp_millis() > now);
        Some(json!({
            "service":self.slug, "name":name, "state":state, "error":error,
            "lastSyncedAt":self.last_synced_at.filter(|_| linked).map(iso),
            "manageUrl":format!("{origin}/dashboard/integrations#{}", self.slug),
            "isSyncing":linked && self.running_since.is_some(),
            "canSync":can_sync, "canSyncAt":retry.map(iso),
            "erasedOnDisconnect":null,
        }))
    }
}

async fn connections(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    let rows = sqlx::query_as::<_, Connection>(
        "SELECT p.slug, p.display_name,
                CASE WHEN p.enabled THEN coalesce(a.state, 'not_connected') ELSE 'unavailable' END AS state,
                a.last_synced_at, a.running_since, a.last_manual
           FROM public.integration_providers p
           LEFT JOIN public.kamille_api_fitness_connections a
             ON a.provider_slug = p.slug AND a.user_id = $1
          WHERE p.deleted_at IS NULL AND p.slug IN ('hevy','strava','whoop')
          ORDER BY CASE p.slug WHEN 'hevy' THEN 1 WHEN 'strava' THEN 2 ELSE 3 END",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(ApiError::mobile)?;
    if rows.len() != 3 {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let origin = app_origin();
    let now = Utc::now().timestamp_millis();
    let mut items = Vec::with_capacity(3);
    for row in rows {
        let Some(mut item) = row.present(&origin, now) else {
            return Ok(StatusCode::NO_CONTENT.into_response());
        };
        if row.slug == "strava" && !matches!(row.state.as_str(), "not_connected" | "unavailable") {
            item["erasedOnDisconnect"] = stored_strava(&pool, &user.id)
                .await
                .map_err(ApiError::mobile)?;
        }
        items.push(item);
    }
    Ok(Json(json!({"items":items,"nextCursor":null})).into_response())
}

/// What disconnecting Strava would erase.
pub(crate) async fn stored_strava(pool: &PgPool, user: &str) -> Result<Value, sqlx::Error> {
    let (workouts, deleted, photos) = sqlx::query_as::<_, (i64, i64, i64)>(
        "SELECT count(*),
                count(*) FILTER (WHERE deleted_at IS NOT NULL OR status = 'deleted'),
                (SELECT count(*) FROM public.strava_activity_photos WHERE user_id = $1)
           FROM public.activities
          WHERE user_id = $1 AND provider_slug = 'strava'",
    )
    .bind(user)
    .persistent(*PREPARE)
    .fetch_one(pool)
    .await?;
    Ok(json!({"workoutCount":workouts,"deletedWorkoutCount":deleted,"photoCount":photos}))
}

pub(crate) type Cursor = (NaiveDateTime, Uuid);
const TIME: &str = "%Y-%m-%dT%H:%M:%S%.6f";

pub(crate) fn encode((time, id): Cursor) -> String {
    URL_SAFE_NO_PAD.encode(format!("{}|{id}", time.format(TIME)))
}

pub(crate) fn decode(raw: &str) -> Option<Cursor> {
    // 26 timestamp bytes, one separator and 36 UUID bytes. Buffer.from
    // also ignores one dangling base64 digit after the last complete group.
    if !(84..=85).contains(&raw.len())
        || !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return None;
    }
    let bytes = URL_SAFE_NO_PAD.decode(&raw[..84]).ok()?;
    let (time, id) = std::str::from_utf8(&bytes).ok()?.split_once('|')?;
    let date = NaiveDateTime::parse_from_str(time, TIME).ok()?;
    if time != date.format(TIME).to_string()
        || time.starts_with("0000")
        || time.contains(":60.")
        || id.len() != 36
    {
        return None;
    }
    Some((date, Uuid::parse_str(id).ok()?))
}

#[derive(FromRow)]
struct Run {
    id: Uuid,
    started_at: NaiveDateTime,
    finished_at: Option<NaiveDateTime>,
    status: String,
    changes: Option<Value>,
    needs_bun: bool,
}

fn iso(time: NaiveDateTime) -> String {
    time.and_utc().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn number(n: u64) -> String {
    match n {
        1_000_000 => "1,000,000".to_owned(),
        1000.. => format!("{},{:03}", n / 1000, n % 1000),
        _ => n.to_string(),
    }
}

// Only the first verb per kind names the object, independently for each list.
fn describe(entries: &Value, provider: &str) -> Option<(Option<String>, Option<String>)> {
    let mut changes = Vec::new();
    let mut problems = Vec::new();
    let mut seen = Vec::new();
    for entry in entries.as_array()? {
        let kind = entry["kind"].as_str()?;
        if seen.contains(&kind) {
            return None;
        }
        seen.push(kind);
        let (one, many) = match kind {
            "workout" => ("workout", "workouts"),
            "workout_export" => ("workout for Hevy", "workouts for Hevy"),
            "routine" => ("routine", "routines"),
            "routine_folder" => ("routine folder", "routine folders"),
            "exercise" => ("exercise", "exercises"),
            "measurement" => ("measurement", "measurements"),
            "activity" => ("activity", "activities"),
            "activity_details" => ("activity's details", "activities' details"),
            "whoop_day" => ("day", "days"),
            "change" => ("change", "changes"),
            _ => return None,
        };
        let append = |list: &mut Vec<String>, fields: &[(&str, &str)]| {
            let mut first = true;
            for &(key, verb) in fields {
                let Some(count) = entry.get(key) else {
                    continue;
                };
                let n = count.as_u64()?;
                if n > 1_000_000 {
                    return None;
                }
                if n == 0 {
                    continue;
                }
                let value = number(n);
                let label = if n == 1 { one } else { many };
                list.push(if first {
                    format!("{value} {label} {verb}")
                } else {
                    format!("{value} {verb}")
                });
                first = false;
            }
            Some(())
        };
        append(
            &mut changes,
            &[
                ("added", "added"),
                ("updated", "updated"),
                ("removed", "removed"),
                ("changed", "changed"),
                ("sent", &format!("sent to {provider}")),
            ],
        )?;
        append(
            &mut problems,
            &[
                ("failed", "couldn't be imported"),
                ("sendFailed", &format!("couldn't be sent to {provider}")),
            ],
        )?;
    }
    let words = |phrases: Vec<String>| (!phrases.is_empty()).then(|| phrases.join(", "));
    Some((words(changes), words(problems)))
}

impl Run {
    fn present(&self, provider: &str, now: i64) -> Option<(Value, bool)> {
        if self.needs_bun {
            return None;
        }
        let stale = self.status == "running"
            && now - self.started_at.and_utc().timestamp_millis() > LIVE_MS;
        let status = if stale {
            "failed"
        } else {
            self.status.as_str()
        };
        let (changes, problems) = if status == "running" {
            (None, None)
        } else {
            describe(self.changes.as_ref()?, provider)?
        };
        let error = match status {
            "failed" if stale => {
                Some("The sync was interrupted. Kamille tries again on the next sync.")
            }
            "failed" => Some("The sync failed. Kamille tries again on the next sync."),
            _ => None,
        };
        let keep = status != "done" || changes.is_some() || problems.is_some();
        Some((
            json!({
                "id":self.id, "startedAt":iso(self.started_at), "finishedAt":self.finished_at.map(iso),
                "status":status, "changes":changes, "problems":problems, "error":error,
            }),
            keep,
        ))
    }
}

async fn history(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(service): Path<String>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    // The history presenter uses registry names, even for revoked accounts.
    let provider = match service.as_str() {
        "hevy" => "Hevy",
        "strava" => "Strava",
        "whoop" => "Whoop",
        _ => return Ok(not_found("There is no such connection.")),
    };
    let mut issues = vec![];
    let raw = param(&params, "limit").unwrap_or("20");
    let limit = raw.parse::<usize>().ok().filter(|n| {
        raw.len() <= 3 && raw.bytes().all(|b| b.is_ascii_digit()) && (1..=100).contains(n)
    });
    if limit.is_none() {
        issues.push(json!({"path":"limit","message":"limit must be from 1 to 100"}));
    }
    let cursor = param(&params, "cursor");
    let mut before = cursor.and_then(decode);
    if let Some(raw) = cursor
        && before.is_none()
    {
        // Date.parse can normalize some out-of-range dates that chrono rejects.
        if (84..=85).contains(&raw.len()) {
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        issues
            .push(json!({"path":"cursor","message":"cursor must be a nextCursor from this list"}));
    }
    let include = param(&params, "include").unwrap_or("changes");
    if !matches!(include, "changes" | "all") {
        issues.push(json!({"path":"include","message":"include must be one of changes, all"}));
    }
    let Some(limit) = limit.filter(|_| issues.is_empty()) else {
        return Ok(invalid(issues));
    };
    let limit = limit.min(50);
    let take = limit + 1;
    let all = include == "all";
    let now = Utc::now().timestamp_millis();
    let mut items = Vec::new();
    let mut last_kept = None;
    // The reference page reads at most five batches of candidates. During a
    // rolling deploy a run with no indexed totals can still have no changes.
    let mut next = None;
    'pages: for _ in 0..5 {
        // Page by ID first so the security-barrier view only validates the
        // selected summaries. Keep the partial index predicate and keyset
        // bound visible even in generic prepared plans.
        let mut query = QueryBuilder::<Postgres>::new(
            "WITH page AS (
                SELECT id FROM public.kamille_api_fitness_syncs WHERE user_id = ",
        );
        query
            .push_bind(&user.id)
            .push(" AND provider_slug = ")
            .push_bind(&service);
        if !all {
            query.push(" AND is_candidate");
        }
        if let Some((time, id)) = before {
            query
                .push(" AND (started_at, id) < (")
                .push_bind(time)
                .push(", ")
                .push_bind(id)
                .push(")");
        }
        let rows = query
            .push(" ORDER BY started_at DESC, id DESC LIMIT ")
            .push_bind(take as i64)
            .push(
                ")
                SELECT id, started_at, finished_at, status, changes, needs_bun
                  FROM public.kamille_api_fitness_syncs
                 WHERE user_id = $1 AND provider_slug = $2 AND id = ANY(ARRAY(SELECT id FROM page))
                 ORDER BY started_at DESC, id DESC",
            )
            .build_query_as::<Run>()
            .persistent(*PREPARE)
            .fetch_all(&pool)
            .await
            .map_err(ApiError::mobile)?;
        for row in &rows {
            before = Some((row.started_at, row.id));
            let Some((item, noteworthy)) = row.present(provider, now) else {
                return Ok(StatusCode::NO_CONTENT.into_response());
            };
            if all || noteworthy {
                if items.len() == limit {
                    next = last_kept;
                    break 'pages;
                }
                items.push(item);
                last_kept = before;
            }
        }
        if rows.len() < take {
            next = None;
            break;
        }
        next = before;
    }
    Ok(Json(json!({"items":items,"nextCursor":next.map(encode)})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_cursor_preserves_microseconds_and_normalizes_uuid_case() {
        let raw = "2026-03-22T14:00:02.123456|AAAAAAAA-AAAA-AAAA-AAAA-AAAAAAAAAAAA";
        let pair = decode(&URL_SAFE_NO_PAD.encode(raw)).unwrap();
        assert_eq!(encode(pair), URL_SAFE_NO_PAD.encode(raw.replace('A', "a")));
        assert!(decode("wrong").is_none());
    }

    #[test]
    fn labels_counts_and_problems_independently() {
        let counts = json!([
            {"kind":"activity","added":1001,"updated":1,"failed":1},
            {"kind":"activity_details","failed":2},
            {"kind":"change","sent":1,"sendFailed":2},
        ]);
        assert_eq!(
            describe(&counts, "Strava"),
            Some((
                Some("1,001 activities added, 1 updated, 1 change sent to Strava".into()),
                Some("1 activity couldn't be imported, 2 activities' details couldn't be imported, 2 changes couldn't be sent to Strava".into())
            ))
        );
        assert_eq!(describe(&json!([]), "Hevy"), Some((None, None)));
        assert!(describe(&json!([{"kind":"workout"},{"kind":"workout"}]), "Hevy").is_none());
        assert!(describe(&json!([{"kind":"workout","added":1.5}]), "Hevy").is_none());
    }

    #[test]
    fn cooldown_is_independent_of_sync_permission_and_running_state() {
        let start = NaiveDateTime::parse_from_str("2026-03-22T14:00:02.123456", TIME).unwrap();
        let now = start.and_utc().timestamp_millis();
        let mut row = Connection {
            slug: "hevy".into(),
            display_name: "Hevy".into(),
            state: "connected".into(),
            last_synced_at: Some(start),
            running_since: Some(start),
            last_manual: Some(start),
        };
        let live = row.present("https://example.test", now).unwrap();
        assert_eq!(live["canSyncAt"], "2026-03-22T14:01:02.123Z");
        assert_eq!(live["canSync"], true);
        assert_eq!(live["isSyncing"], true);
        assert!(row.present("", now + 60_000).unwrap()["canSyncAt"].is_null());
        assert!(row.present("", now + LIVE_MS + 1).is_none());
        row.state = "needs_reconnect".into();
        let reconnect = row.present("", now).unwrap();
        assert_eq!(reconnect["canSync"], false);
        assert!(reconnect["canSyncAt"].is_null());
        assert_eq!(reconnect["error"], "Hevy needs to be reconnected.");
        row.state = "unavailable".into();
        let disabled = row.present("", now).unwrap();
        assert!(disabled["lastSyncedAt"].is_null());
        assert_eq!(disabled["isSyncing"], false);
        row.state = "needs_bun".into();
        assert!(row.present("", now).is_none());
    }

    #[test]
    fn interrupted_history_and_unsupported_runs() {
        let start = NaiveDateTime::parse_from_str("2026-03-22T14:00:02.123456", TIME).unwrap();
        let now = start.and_utc().timestamp_millis();
        let mut run = Run {
            id: Uuid::nil(),
            started_at: start,
            finished_at: None,
            status: "running".into(),
            changes: Some(json!([])),
            needs_bun: false,
        };
        assert_eq!(
            run.present("Whoop", now + LIVE_MS).unwrap().0["status"],
            "running"
        );
        assert_eq!(
            run.present("Whoop", now + LIVE_MS + 1).unwrap().0["status"],
            "failed"
        );
        run.status = "done".into();
        assert!(!run.present("Whoop", now).unwrap().1);
        run.changes = None;
        assert!(run.present("Whoop", now).is_none());
        run.needs_bun = true;
        run.changes = Some(json!([]));
        assert!(run.present("Whoop", now).is_none());
    }
}
