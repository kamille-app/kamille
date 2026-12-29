//! Personal weekly goals. Todoist can refresh Karma and backfill its history,
//! so Bun owns that entire read whenever the account is linked.
use std::collections::{BTreeMap, BTreeSet};

use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{Datelike, Days, NaiveDate, NaiveDateTime};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::{
    ApiError, User, database::PREPARE, fitness::page_value, nutrition::js_trim, pagination::param,
    workout_reads::time_filter,
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/weekly-goals", get(weekly_goals))
        .route("/api/fitness/summary", get(summary::<false>))
}

type Params = Vec<(String, String)>;
type Counts = BTreeMap<NaiveDate, i64>;

fn calendar_day(value: &Value) -> Option<NaiveDate> {
    let raw = value.as_str()?;
    let day = raw.parse::<NaiveDate>().ok()?;
    (day.year() >= 100 && raw.len() == 10 && day.to_string() == raw).then_some(day)
}

fn goal(
    settings: &Value,
    default: Option<i64>,
    current: NaiveDate,
    paused: &BTreeSet<NaiveDate>,
    counts: &Counts,
) -> Value {
    let max_target = if default.is_some() { 7 } else { 10_000 };
    let mut targets: Vec<_> = settings["targets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let from = calendar_day(&entry["from"])?;
            let n = entry["target"].as_f64()?;
            (n.fract() == 0.0 && n >= 1.0 && n <= max_target as f64).then_some((from, n as i64))
        })
        .collect();
    targets.sort_by_key(|&(from, _)| from);
    // Tasks use the first configured target even before its effective week.
    let initial = default.or_else(|| targets.first().map(|&(_, n)| n));
    let first = counts.keys().next().copied();
    let mut weeks = Vec::with_capacity(12);
    let mut streak = 0;
    let mut continuing = true;
    let mut week = current;
    // A streak can reach back further than the twelve weeks shown.
    while continuing || weeks.len() < 12 {
        let target = targets[..targets.partition_point(|&(from, _)| from <= week)]
            .last()
            .map(|&(_, n)| n)
            .or(initial);
        let count = (week == current || first.is_some_and(|start| week >= start))
            .then(|| counts.get(&week).copied().unwrap_or(0));
        let state = if paused.contains(&week) {
            "paused"
        } else if count.zip(target).is_some_and(|(n, t)| n >= t) {
            "hit"
        } else if target.is_none() || count.is_none() {
            "none"
        } else if week == current {
            "open"
        } else if Some(week) == first {
            "none"
        } else {
            "missed"
        };
        if continuing {
            match state {
                "hit" => streak += 1,
                "paused" | "open" => (),
                _ => continuing = false,
            }
        }
        if weeks.len() < 12 {
            weeks.push(json!({"week":week,"count":count,"target":target,"state":state}));
        }
        week = week - Days::new(7);
    }
    weeks.reverse();
    let now = &weeks[11];
    json!({
        "on": settings["off"] != true && !now["target"].is_null(),
        "target":now["target"],"count":now["count"],"streak":streak,"weeks":weeks
    })
}

// Match the browser-first zone choice. Defer ambiguous aliases and names
// that require Intl validation. Never interpolate a zone into SQL.
pub(crate) async fn viewer_zone(
    pool: &PgPool,
    requested: Option<&str>,
    stored: Option<&str>,
) -> Result<Option<String>, sqlx::Error> {
    let allowed = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_+-/".contains(&c))
    };
    let server = std::env::var("TZ").ok();
    let zone = requested
        .map(js_trim)
        .filter(|s| s.len() <= 64 && allowed(s))
        .or(stored.filter(|s| allowed(s)))
        .or(server.as_deref().filter(|s| allowed(s)))
        .unwrap_or("UTC");
    if zone.eq_ignore_ascii_case("UTC") {
        return Ok(Some("UTC".into()));
    }
    if !matches!(
        zone.split('/')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str(),
        "africa"
            | "america"
            | "antarctica"
            | "arctic"
            | "asia"
            | "atlantic"
            | "australia"
            | "europe"
            | "indian"
            | "pacific"
            | "etc"
    ) {
        return Ok(None);
    }
    sqlx::query_scalar("SELECT name FROM pg_timezone_names WHERE lower(name)=lower($1) LIMIT 1")
        .bind(zone)
        .persistent(*PREPARE)
        .fetch_optional(pool)
        .await
}

pub(crate) async fn weekly_goals(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    Ok(match load(&pool, &user, &params, false).await? {
        Some(value) => Json(value).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

pub(crate) async fn load(
    pool: &PgPool,
    user: &User,
    params: &[(String, String)],
    allow_linked: bool,
) -> Result<Option<Value>, ApiError> {
    let failed = |err| ApiError::database(err, "Failed to load weekly goals");
    let (todoist, prefs) = sqlx::query_as::<_, (bool, Value)>(
        "SELECT EXISTS (SELECT 1 FROM public.kamille_api_todoist WHERE user_id=$1),
                COALESCE((SELECT jsonb_build_object('timezone',preferences->'timezone',
                    'weeklyGoals',preferences->'weeklyGoals') FROM user_preferences WHERE user_id=$1),'{}'::jsonb)"
    ).bind(&user.id).persistent(*PREPARE).fetch_one(pool).await.map_err(failed)?;
    if todoist && !allow_linked {
        return Ok(None);
    }
    let Some(zone) = viewer_zone(pool, param(params, "timeZone"), prefs["timezone"].as_str())
        .await
        .map_err(failed)?
    else {
        return Ok(None);
    };
    let today: NaiveDate = sqlx::query_scalar("SELECT (now() AT TIME ZONE $1)::date")
        .bind(&zone)
        .persistent(*PREPARE)
        .fetch_one(pool)
        .await
        .map_err(failed)?;
    let week = today - Days::new(today.weekday().num_days_from_monday().into());
    let last = week - Days::new(7);
    // Food and workouts count distinct days through today. Completions
    // count individual top-level ticks, including recurring tasks.
    let rows = sqlx::query_as::<_, (i32, NaiveDate, i64)>(
        "WITH workouts AS (
             SELECT ((start_time AT TIME ZONE 'UTC') AT TIME ZONE $2)::date AS day
               FROM activities WHERE user_id=$1 AND status='active' AND deleted_at IS NULL
         )
         SELECT 0, date_trunc('week',local_date::timestamp)::date, count(DISTINCT local_date)
           FROM nutrition_log_entries
          WHERE user_id=$1 AND deleted_at IS NULL AND local_date <= $3 GROUP BY 2
         UNION ALL
         SELECT 1, date_trunc('week',day::timestamp)::date, count(DISTINCT day)
           FROM workouts WHERE day <= $3 GROUP BY 2
         UNION ALL
         SELECT 2, date_trunc('week',(c.completed_at AT TIME ZONE 'UTC') AT TIME ZONE $2)::date, count(*)
           FROM task_completions c JOIN tasks t ON t.id=c.task_id AND t.user_id=c.user_id
          WHERE c.user_id=$1 AND c.undone_at IS NULL AND c.parent_completion_id IS NULL
            AND t.deleted_at IS NULL GROUP BY 2"
    ).bind(&user.id).bind(zone).bind(today).persistent(*PREPARE).fetch_all(pool).await.map_err(failed)?;
    let mut counts = [Counts::new(), Counts::new(), Counts::new()];
    for (index, monday, n) in rows {
        counts[index as usize].insert(monday, n);
    }
    let settings = &prefs["weeklyGoals"];
    let paused = settings["pausedWeeks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(calendar_day)
        .collect();
    let mut tasks = goal(&settings["tasks"], None, week, &paused, &counts[2]);
    tasks["source"] = json!("kamille");
    tasks["notice"] = Value::Null;
    tasks["filling"] = json!(false);
    Ok(Some(json!({
        "week":week,"lastWeek":last,
        "paused":{"thisWeek":paused.contains(&week),"lastWeek":paused.contains(&last)},
        "goals":{
            "food":goal(&settings["food"], Some(5), week, &paused, &counts[0]),
            "workouts":goal(&settings["workouts"], Some(3), week, &paused, &counts[1]),
            "tasks":tasks
        }
    })))
}

// JavaScript accepts additional local and non-ISO dates. Let Bun parse
// those, including invalid values which the website silently ignores.
fn boundary(raw: Option<&str>, end: bool) -> Result<Option<NaiveDateTime>, ()> {
    let Some(raw) = raw.filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if let Some(time) = time_filter(raw) {
        return Ok(Some(time));
    }
    let date = calendar_day(&json!(raw)).ok_or(())?;
    Ok(if end {
        date.and_hms_milli_opt(23, 59, 59, 999)
    } else {
        date.and_hms_opt(0, 0, 0)
    })
}

pub(crate) async fn summary<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let failed = |err| ApiError::database(err, "Failed to get fitness summary");
    let page = page_value(&params, "page", 1, 1_000_000);
    let limit = page_value(&params, "limit", 20, 100);
    let source = param(&params, "source").filter(|s| matches!(*s, "strava" | "hevy"));
    let sport = param(&params, "sport").filter(|s| !s.is_empty());
    let search = param(&params, "q").unwrap_or_default().replace('\0', "");
    let q = js_trim(&search);
    let mut errors = serde_json::Map::new();
    if q.encode_utf16().count() > 200 {
        errors.insert(
            "q".into(),
            json!(["Search query must be at most 200 characters"]),
        );
    }
    if sport.is_some_and(|s| !matches!(s, "run" | "ride" | "walk" | "hike" | "strength" | "other"))
    {
        errors.insert("sport".into(), json!(["Invalid sport"]));
    }
    if !errors.is_empty() {
        return Ok((
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error":"Invalid request payload","details":{"formErrors":[],"fieldErrors":errors}
            })),
        )
            .into_response());
    }
    let (Ok(from), Ok(to)) = (
        boundary(param(&params, "from"), false),
        boundary(param(&params, "to"), true),
    ) else {
        if DIRECT {
            return Err(ApiError::Web(StatusCode::BAD_REQUEST, "Invalid date range"));
        }
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let stored = sqlx::query_scalar::<_, Option<String>>(
        "SELECT preferences->>'timezone' FROM user_preferences WHERE user_id=$1",
    )
    .bind(&user.id)
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(failed)?
    .flatten();
    let zone = viewer_zone(&pool, param(&params, "tz"), stored.as_deref())
        .await
        .map_err(failed)?;
    let zone = match zone {
        Some(zone) => zone,
        None if DIRECT => viewer_zone(&pool, None, stored.as_deref())
            .await
            .map_err(failed)?
            .unwrap_or_else(|| "UTC".into()),
        None => return Ok(StatusCode::NO_CONTENT.into_response()),
    };
    // postgres.js leaves int8 counts and numeric volume as strings. Count
    // the filtered rows even on an empty page, then enrich just that page.
    let (total, sync, defer, items) = sqlx::query_as::<_, (i64, Value, bool, Value)>(
        r#"WITH filtered AS NOT MATERIALIZED (
            SELECT id, user_id, provider_slug, source, sport, title, notes, start_time, end_time,
                   duration_sec, distance_m, elevation_gain_m, calories_kcal, avg_hr, max_hr,
                   rpe, route_polyline, visibility, status, created_at
              FROM activities
             WHERE user_id=$1 AND status='active' AND deleted_at IS NULL
               AND ($2::timestamp IS NULL OR start_time >= $2)
               AND ($3::timestamp IS NULL OR start_time <= $3)
               AND ($4::text IS NULL OR provider_slug=$4)
               AND ($5::text IS NULL OR sport=$5)
               AND ($6::text IS NULL OR title LIKE $6 OR notes LIKE $6)
        ), page AS (
            SELECT * FROM filtered ORDER BY start_time DESC NULLS FIRST, created_at DESC, id DESC
             LIMIT $7 OFFSET $8
        )
        SELECT (SELECT count(*) FROM filtered),
               COALESCE((SELECT jsonb_object_agg(provider_slug,to_char(last_synced_at,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'))
                           FROM public.kamille_api_fitness_sync WHERE user_id=$1),'{}'::jsonb),
               COALESCE(bool_or(m.has_provider_data OR w.tied),false),
               COALESCE(jsonb_agg(jsonb_build_object(
                  'id',a.id,'userId',a.user_id,'providerSlug',a.provider_slug,'externalId',m.external_id,
                  'source',a.source,'sport',a.sport,'title',a.title,'notes',a.notes,
                  'startTime',to_char(a.start_time,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
                  'endTime',to_char(a.end_time,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
                  'durationSec',a.duration_sec,'distanceM',a.distance_m,'elevationGainM',a.elevation_gain_m,
                  'caloriesKcal',a.calories_kcal,'avgHr',a.avg_hr,'maxHr',a.max_hr,'rpe',a.rpe,
                  'routePolyline',a.route_polyline,'visibility',a.visibility,'status',a.status,
                  'providerData','{}'::jsonb,'likesCount',m.likes_count,'commentsCount',m.comments_count,
                  'createdAt',to_char(a.created_at,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
                  'updatedAt',to_char(m.updated_at,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
                  'volume',s.volume,'setCount',s.n,'whoop',w.badge
               ) ORDER BY a.start_time DESC NULLS FIRST,a.created_at DESC,a.id DESC),'[]'::jsonb)
          FROM page a
          JOIN public.kamille_api_workout_summary m ON m.id=a.id AND m.user_id=a.user_id
          CROSS JOIN LATERAL (
              SELECT count(*)::text AS n, coalesce(sum(weight_kg*reps),0)::text AS volume
                FROM activity_sets WHERE activity_id=a.id AND set_type IS DISTINCT FROM 'warmup'
          ) s
          LEFT JOIN LATERAL (
              SELECT CASE WHEN recovery_score IS NOT NULL OR nullif(strain,'NaN'::numeric) IS NOT NULL
                          THEN jsonb_build_object('recoveryScore',recovery_score,'strain',nullif(strain,'NaN'::numeric)) END AS badge,
                     count(*) OVER (PARTITION BY date_trunc('milliseconds',start_time)) > 1 AS tied
                FROM whoop_cycles
               WHERE user_id=$1 AND local_date=((a.start_time AT TIME ZONE 'UTC') AT TIME ZONE $9)::date
               ORDER BY recovery_score IS NULL AND nullif(strain,'NaN'::numeric) IS NULL,start_time DESC LIMIT 1
          ) w ON true"#
    )
    .bind(&user.id).bind(from).bind(to).bind(source).bind(sport)
    .bind((!q.is_empty()).then(||format!("%{q}%")))
    .bind(limit).bind((page-1)*limit).bind(zone)
    .persistent(*PREPARE).fetch_one(&pool).await.map_err(failed)?;
    if !DIRECT && defer {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let pages = (total + limit - 1) / limit;
    Ok(Json(json!({"items":items,"lastSyncedAt":sync,"pagination":{
        "page":page,"limit":limit,"totalCount":total.to_string(),"totalPages":pages,"hasMore":page<pages
    }})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_and_paused_weeks_preserve_streaks_beyond_the_chart() {
        let now = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        let counts = (1..=17).map(|i| (now - Days::new(i * 7), 2)).collect();
        let paused = BTreeSet::from([now - Days::new(7)]);
        let settings = json!({"targets":[
            {"from":now,"target":3},
            {"from":"2026-01-05","target":2},
            {"from":now,"target":8}
        ]});
        let result = goal(&settings, Some(5), now, &paused, &counts);
        assert_eq!(result["weeks"].as_array().unwrap().len(), 12);
        assert_eq!(result["weeks"][11]["state"], "open");
        assert_eq!(result["weeks"][10]["state"], "paused");
        assert_eq!(result["streak"], 16);
    }

    #[test]
    fn first_task_target_applies_retroactively_and_first_short_week_is_not_missed() {
        let now = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        let counts = Counts::from([(now - Days::new(14), 1)]);
        let settings = json!({"off":true,"targets":[
            {"from":"2026-02-30","target":1},
            {"from":now,"target":2}
        ]});
        let result = goal(&settings, None, now, &BTreeSet::new(), &counts);
        assert_eq!(result["on"], false);
        assert_eq!(result["weeks"][9]["target"], 2);
        assert_eq!(result["weeks"][9]["state"], "none");
        assert_eq!(result["weeks"][10]["state"], "missed");
        assert_eq!(result["weeks"][11]["count"], 0);
    }

    #[test]
    fn fitness_end_day_is_inclusive_and_timestamp_is_truncated_to_milliseconds() {
        assert_eq!(
            boundary(Some("2026-01-01"), true),
            boundary(Some("2026-01-01T23:59:59.999999Z"), true)
        );
        assert!(boundary(Some("2026-02-30"), false).is_err());
    }
}
