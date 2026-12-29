//! The web dashboard and mobile week share a local seven-day window.
//! Bun retains the web-only private counter and all dashboard mutations.
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{Datelike, Days, NaiveDate, NaiveDateTime};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    ApiError, User,
    database::PREPARE,
    nutrition::js_trim,
    pagination::{invalid, param},
    water::calendar_date,
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/training-week", get(web))
        .route("/api/v1/training-week", get(mobile::<false>))
}

type Params = Vec<(String, String)>;

pub(crate) async fn app_zone(
    pool: &PgPool,
    user: &str,
    params: &Params,
) -> Result<String, Response> {
    let err = |e| ApiError::mobile(e).into_response();
    if let Some(zone) = param(params, "timeZone") {
        if zone_shape(zone) && let Some(name)=sqlx::query_scalar::<_,String>("SELECT name FROM pg_timezone_names WHERE lower(name)=lower($1) AND name NOT LIKE 'posix/%' AND name NOT LIKE 'right/%' LIMIT 1").bind(zone).persistent(*PREPARE).fetch_optional(pool).await.map_err(err)?{
            return Ok(name);
        }
        return Err(invalid(vec![
            json!({"path":"timeZone","message":"timeZone must be a name such as Europe/Oslo"}),
        ]));
    }
    let stored = sqlx::query_scalar::<_, Option<String>>(
        "SELECT preferences->>'timezone' FROM user_preferences WHERE user_id=$1",
    )
    .bind(user)
    .persistent(*PREPARE)
    .fetch_optional(pool)
    .await
    .map_err(err)?
    .flatten();
    Ok(
        crate::weekly_goals::viewer_zone(pool, None, stored.as_deref())
            .await
            .map_err(err)?
            .unwrap_or_else(|| "UTC".into()),
    )
}

pub(crate) fn zone_shape(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_+-/".contains(&b))
}

pub(crate) fn web_date(raw: &str) -> Result<NaiveDate, &'static str> {
    if raw.len() != 10
        || !raw.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        })
    {
        return Err("Week must be YYYY-MM-DD");
    }
    raw.parse::<NaiveDate>()
        .ok()
        .filter(|d| d.year() >= 100)
        .ok_or("Week must be a real calendar date")
}

async fn web(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let requested = param(&params, "week")
        .filter(|s| !s.is_empty())
        .map(web_date)
        .transpose();
    let date = match requested {
        Err(details) => {
            return Ok((
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "error":"Invalid request data", "details":details
                })),
            )
                .into_response());
        }
        // The reference's calendar arithmetic drops leading year zeroes.
        Ok(Some(d)) if d.year() <= 1000 => return Ok(StatusCode::NO_CONTENT.into_response()),
        Ok(date) => date,
    };
    let zone = param(&params, "timeZone")
        .map(js_trim)
        .filter(|z| zone_shape(z));
    load::<false>(&pool, &user.id, date, zone, false)
        .await
        .map(week_response)
        .map_err(|e| ApiError::database(e, "Failed to load training week"))
}

pub(crate) async fn mobile<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let date = calendar_date(&params).filter(|d| (1900..=2100).contains(&d.year()));
    let zone = param(&params, "timeZone");
    if DIRECT {
        return Ok(match direct_week(&pool, &user.id, &params, true).await {
            Ok((_, week)) => Json(week).into_response(),
            Err(r) => r,
        });
    }
    // Leave combined validation errors to Bun for the precise issue list.
    if date.is_none() && param(&params, "date").is_some() {
        if zone.is_some_and(|z| !z.eq_ignore_ascii_case("UTC")) {
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        return Ok(invalid(vec![
            json!({"path":"date","message":"date must be a day such as 2026-12-01, from 1900-01-01 to 2100-12-31"}),
        ]));
    }
    mobile_week(&pool, &user.id, date, zone)
        .await
        .map(week_response)
        .map_err(ApiError::mobile)
}

fn week_response(week: Option<(NaiveDate, Value)>) -> Response {
    match week {
        Some((_, body)) => Json(body).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    }
}

// Home uses the same local day for overdue tasks, even across midnight.
pub(crate) async fn mobile_week(
    pool: &PgPool,
    owner: &str,
    date: Option<NaiveDate>,
    zone: Option<&str>,
) -> Result<Option<(NaiveDate, Value)>, sqlx::Error> {
    // Intl validates the original, untrimmed zone. Defer uncertain names.
    if zone.is_some_and(|z| !zone_shape(z)) {
        return Ok(None);
    }
    load::<false>(pool, owner, date, zone, true).await
}

pub(crate) async fn direct_week(
    pool: &PgPool,
    owner: &str,
    params: &Params,
    dated: bool,
) -> Result<(NaiveDate, Value), Response> {
    let date = dated
        .then(|| calendar_date(params))
        .flatten()
        .filter(|d| (1900..=2100).contains(&d.year()));
    let mut issues = Vec::new();
    if dated && date.is_none() && param(params, "date").is_some() {
        issues.push(json!({"path":"date","message":"date must be a day such as 2026-12-01, from 1900-01-01 to 2100-12-31"}));
    }
    let zone = param(params, "timeZone");
    let db_error = |e| ApiError::mobile(e).into_response();
    if let Some(z)=zone
        && (!zone_shape(z) || !sqlx::query_scalar::<_,bool>(
            "SELECT EXISTS(SELECT FROM pg_timezone_names WHERE lower(name)=lower($1) AND name NOT LIKE 'posix/%' AND name NOT LIKE 'right/%')")
            .bind(z).persistent(*PREPARE).fetch_one(pool).await.map_err(db_error)?) {
        issues.push(json!({"path":"timeZone","message":"timeZone must be a name such as Europe/Oslo"}));
    }
    if !issues.is_empty() {
        return Err(invalid(issues));
    }
    load::<true>(pool, owner, date, zone, true)
        .await
        .map_err(db_error)?
        .ok_or_else(|| ApiError::Mobile.into_response())
}

struct Window {
    start: NaiveDate,
    previous: NaiveDate,
    next: Option<NaiveDate>,
}

fn window(today: NaiveDate, requested: Option<NaiveDate>) -> Window {
    let monday = |d: NaiveDate| d - Days::new(d.weekday().num_days_from_monday().into());
    let current = monday(today);
    let week = requested.map(monday).unwrap_or(current).min(current);
    // Monday through Wednesday, show enough of the preceding week to
    // put today in column four. Navigation still targets calendar Mondays.
    Window {
        start: if week == current {
            current.min(today - Days::new(3))
        } else {
            week
        },
        previous: week - Days::new(7),
        next: (week < current).then(|| week + Days::new(7)),
    }
}

#[derive(FromRow)]
struct Viewer {
    zone: String,
    today: NaiveDate,
    strava: bool,
    hevy: bool,
    whoop: bool,
    configured: bool,
    target_kcal: Option<i32>,
    target_protein: Option<f64>,
    goal_ml: f64,
}

async fn viewer<const DIRECT: bool>(
    pool: &PgPool,
    owner: &str,
    requested: Option<&str>,
) -> Result<Option<Viewer>, sqlx::Error> {
    // Preserve the supplied spelling in the response. For aliases, offsets
    // and unknown zones let Intl choose between rejection and web fallback.
    let server = std::env::var("TZ").ok().filter(|z| !z.is_empty());
    sqlx::query_as(
        "WITH prefs AS (
            SELECT preferences->>'timezone' AS stored,
                   preferences #> '{nutrition,fluidGoalMl}' AS goal
              FROM user_preferences WHERE user_id=$1
        ), choice AS (
            SELECT coalesce($2::text, nullif((SELECT stored FROM prefs),''), $3::text, 'UTC') AS zone
        ), valid AS MATERIALIZED (
            SELECT zone FROM choice WHERE NOT $4 AND (upper(zone)='UTC'
               OR (zone ~* '^(Africa|America|Antarctica|Arctic|Asia|Atlantic|Australia|Europe|Indian|Pacific|Etc)/[a-z0-9_+/-]+$'
                   AND EXISTS (SELECT FROM pg_timezone_names WHERE lower(name)=lower(zone))))
            UNION ALL
            SELECT coalesce((SELECT choice.zone FROM pg_timezone_names WHERE lower(name)=lower(choice.zone)
               AND name NOT LIKE 'posix/%' AND name NOT LIKE 'right/%' LIMIT 1),'UTC') FROM choice WHERE $4
        ), connected AS (
            SELECT provider_slug FROM public.kamille_api_training_connections WHERE user_id=$1
        )
        SELECT zone, (now() AT TIME ZONE zone)::date AS today,
               EXISTS(SELECT FROM connected WHERE provider_slug='strava') AS strava,
               EXISTS(SELECT FROM connected WHERE provider_slug='hevy') AS hevy,
               EXISTS(SELECT FROM connected WHERE provider_slug='whoop') AS whoop,
               EXISTS(SELECT FROM nutrition_profiles WHERE user_id=$1) AS configured,
               p.target_calories_kcal AS target_kcal, p.target_protein_g::float8 AS target_protein,
               CASE WHEN jsonb_typeof(goal)='number' AND goal BETWEEN '500'::jsonb AND '8000'::jsonb
                    THEN goal::float8 ELSE 2500 END AS goal_ml
          FROM valid LEFT JOIN prefs ON true
          LEFT JOIN nutrition_programs p ON p.user_id=$1 AND p.is_active
         LIMIT 1"
    ).bind(owner).bind(requested).bind(server).bind(DIRECT)
        .persistent(*PREPARE).fetch_optional(pool).await
}

#[derive(FromRow)]
struct Workout {
    id: Uuid,
    day: NaiveDate,
    started: NaiveDateTime,
    title: Option<String>,
    sport: String,
    lifting: bool,
    duration_sec: Option<i32>,
    distance_m: Option<i32>,
    sets: i64,
    exercises: i64,
    volume: f64,
}

async fn workouts(
    pool: &PgPool,
    owner: &str,
    start: NaiveDate,
    zone: &str,
) -> Result<Vec<Workout>, sqlx::Error> {
    // One aggregate per activity, without joining any other one-to-many
    // relation. A warm-up contributes to exercise names only.
    sqlx::query_as(
        "SELECT a.id, ((a.start_time AT TIME ZONE 'UTC') AT TIME ZONE $3)::date AS day,
                date_trunc('second',a.start_time) AS started, a.title, a.sport,
                CASE a.provider_slug WHEN 'hevy' THEN true WHEN 'strava' THEN false
                     ELSE a.sport='strength' END AS lifting,
                a.duration_sec, a.distance_m,
                count(s.activity_id) FILTER (WHERE s.set_type IS DISTINCT FROM 'warmup') AS sets,
                count(DISTINCT s.exercise_name) AS exercises,
                coalesce(sum(s.weight_kg*s.reps) FILTER (WHERE s.set_type IS DISTINCT FROM 'warmup'),0)::float8 AS volume
           FROM activities a LEFT JOIN activity_sets s ON s.activity_id=a.id
          WHERE a.user_id=$1 AND a.status='active' AND a.deleted_at IS NULL
            AND a.start_time >= $2::date-2 AND a.start_time < $2::date+9
            AND (a.provider_slug IN ('hevy','strava') OR a.sport IN ('run','ride','walk','hike','strength'))
          GROUP BY a.id ORDER BY started, lifting, a.start_time, a.id"
    ).bind(owner).bind(start).bind(zone).persistent(*PREPARE).fetch_all(pool).await
}

#[derive(FromRow)]
struct Day {
    day: NaiveDate,
    completed: i64,
    open: i64,
    status: String,
    calories: f64,
    protein: f64,
    water: f64,
    drinks: f64,
    total: f64,
    recovery_score: Option<i32>,
    strain: Option<f64>,
    step_count: Option<i32>,
    performance: Option<f64>,
    in_bed_milli: Option<i32>,
    awake_milli: Option<i32>,
    kilojoule: Option<f64>,
    tied: bool,
}

async fn days(
    pool: &PgPool,
    owner: &str,
    start: NaiveDate,
    v: &Viewer,
    mobile: bool,
) -> Result<Vec<Day>, sqlx::Error> {
    // Calendar dates are already local. Only timestamp-without-zone UTC
    // clocks need shifting, with padded index bounds across DST changes.
    sqlx::query_as(
        "WITH completed AS (
             SELECT ((c.completed_at AT TIME ZONE 'UTC') AT TIME ZONE $3)::date AS day, count(*) AS n
               FROM task_completions c JOIN tasks t ON t.id=c.task_id AND t.user_id=c.user_id
              WHERE c.user_id=$1 AND c.undone_at IS NULL AND c.parent_completion_id IS NULL
                AND t.deleted_at IS NULL AND c.completed_at >= $2::date-2 AND c.completed_at < $2::date+9
              GROUP BY 1
         ), due AS (
             SELECT t.due_date AS day, count(*) AS n
               FROM tasks t JOIN task_projects p ON p.id=t.project_id AND p.user_id=t.user_id
              WHERE t.user_id=$1 AND NOT t.checked AND t.deleted_at IS NULL
                AND p.archived_at IS NULL AND p.deleted_at IS NULL
                AND t.due_date BETWEEN $2::date AND $2::date+6 GROUP BY 1
         ), food AS (
             SELECT local_date AS day, sum(calories_kcal) AS kcal, sum(protein_g) AS protein,
                    sum(volume_ml) AS drinks
               FROM nutrition_log_entries
              WHERE $4 AND user_id=$1 AND deleted_at IS NULL
                AND local_date BETWEEN $2::date AND $2::date+6 GROUP BY 1
         ), water AS (
             SELECT local_date AS day, sum(volume_ml) AS ml FROM nutrition_water_logs
              WHERE $4 AND $5 AND user_id=$1 AND deleted_at IS NULL
                AND local_date BETWEEN $2::date AND $2::date+6 GROUP BY 1
         ), cycles AS (
             SELECT DISTINCT ON (local_date) local_date AS day, recovery_score,
                    strain::float8, step_count, performance::float8, in_bed_milli, awake_milli, kilojoule::float8,
                    count(*) OVER (PARTITION BY local_date,date_trunc('milliseconds', start_time)) > 1 AS tied
               FROM whoop_cycles
              WHERE $6 AND user_id=$1 AND local_date BETWEEN $2::date AND $2::date+6
              ORDER BY local_date,
                    coalesce(recovery_score,strain,hrv_rmssd,resting_hr,performance,step_count) IS NULL,
                    start_time DESC, id
         )
         SELECT d.day, coalesce(c.n,0) AS completed, coalesce(q.n,0) AS open,
                coalesce(n.status,'normal') AS status, coalesce(f.kcal,0)::float8 AS calories,
                coalesce(f.protein,0)::float8 AS protein, coalesce(w.ml,0)::float8 AS water,
                coalesce(f.drinks,0)::float8 AS drinks, (coalesce(w.ml,0)+coalesce(f.drinks,0))::float8 AS total,
                h.recovery_score,h.strain,h.step_count,h.performance,h.in_bed_milli,h.awake_milli,
                h.kilojoule,coalesce(h.tied,false) AS tied
           FROM (SELECT $2::date+i AS day FROM generate_series(0,6) AS i) d
           LEFT JOIN completed c USING(day) LEFT JOIN due q USING(day)
           LEFT JOIN food f USING(day) LEFT JOIN water w USING(day) LEFT JOIN cycles h USING(day)
           LEFT JOIN nutrition_days n ON $4 AND n.user_id=$1 AND n.local_date=d.day
          ORDER BY d.day"
    ).bind(owner).bind(start).bind(&v.zone).bind(v.configured).bind(mobile).bind(v.whoop)
        .persistent(*PREPARE).fetch_all(pool).await
}

fn connection(on: bool) -> &'static str {
    if on { "connected" } else { "disconnected" }
}

fn lane(on: bool, count: usize) -> Value {
    let kind = if !on {
        "disconnected"
    } else if count == 0 {
        "empty"
    } else {
        "sessions"
    };
    json!({"connection":connection(on),"count":count,"kind":kind})
}

impl Day {
    fn signal(&self, mobile: bool) -> Value {
        // The dashboard uses whole minutes, including when only time in
        // bed was recorded. Mobile converts those rounded minutes to seconds.
        let minutes = self.in_bed_milli.and_then(|ms| {
            let bed = i64::from(ms);
            let asleep = self
                .awake_milli
                .map_or(bed, |a| (bed - i64::from(a)).max(0));
            (asleep >= -30_000).then_some((asleep + 30_000) / 60_000)
        });
        let kcal = self
            .kilojoule
            .filter(|n| n.is_finite())
            .map(|kj| kj / 4.184)
            .filter(|n| *n >= -0.5)
            .map(|n| n.max(0.0).round() as i64);
        let steps = self.step_count.filter(|n| *n >= 0);
        let performance = self.performance.filter(|n| n.is_finite() && *n >= 0.0);
        let strain = self.strain.filter(|n| n.is_finite());
        if self.recovery_score.is_none()
            && strain.is_none()
            && steps.is_none()
            && performance.is_none()
            && minutes.is_none()
            && kcal.is_none()
        {
            return Value::Null;
        }
        if mobile {
            json!({"recoveryPercent":self.recovery_score,"strain":strain,"stepCount":steps,
                "sleepPerformancePercent":performance,"sleepSeconds":minutes.map(|n| n*60),"burnedKcal":kcal})
        } else {
            json!({"recoveryScore":self.recovery_score,"strain":strain,"stepCount":steps,
                "sleepPerformance":performance,"timeAsleepMin":minutes,"caloriesBurnedKcal":kcal})
        }
    }
}

#[derive(Default)]
struct Summary {
    cardio: usize,
    lifting: usize,
    completed: i64,
    open: i64,
    calories: f64,
    logged: u32,
    recovery: f64,
    scores: u32,
}

impl Summary {
    fn nutrition(&mut self, day: &Day, viewer: &Viewer, mobile: bool) -> Value {
        if !viewer.configured {
            return Value::Null;
        }
        let logged = day.status != "normal" || day.calories > 0.0;
        if logged && day.status != "incomplete" {
            self.logged += 1;
            if day.status != "fasting" {
                self.calories += day.calories;
            }
        }
        if mobile {
            json!({"isLogged":logged,"status":day.status,"caloriesKcal":day.calories,"proteinGrams":day.protein,
                   "targetCaloriesKcal":viewer.target_kcal,"targetProteinGrams":viewer.target_protein,
                   "fluid":{"goalMl":viewer.goal_ml,"waterMl":day.water,"drinksMl":day.drinks,"totalMl":day.total}})
        } else {
            json!({"logged":logged,"status":day.status,"caloriesKcal":day.calories,"proteinG":day.protein})
        }
    }

    fn present(&self, v: &Viewer, mobile: bool) -> Value {
        let average = (self.scores > 0).then(|| self.recovery / f64::from(self.scores));
        let calories =
            (self.logged > 0).then(|| (self.calories / f64::from(self.logged)).round() as i64);
        let tasks = json!({"completed":self.completed,"open":self.open});
        if mobile {
            let nutrition = v.configured.then(|| {
                json!({"averageCaloriesKcal":calories,
                "targetCaloriesKcal":v.target_kcal,"targetProteinGrams":v.target_protein})
            });
            json!({"cardioCount":self.cardio,"liftingCount":self.lifting,
                "averageRecoveryPercent":average,"nutrition":nutrition,"tasks":tasks})
        } else {
            json!({"cardio":lane(v.strava,self.cardio),"lifting":lane(v.hevy,self.lifting),
                "recovery":{"connection":connection(v.whoop),"average":average},
                "nutrition":{"configured":v.configured,"averageCaloriesKcal":calories,
                    "targetCaloriesKcal":v.target_kcal,"targetProteinG":v.target_protein},"tasks":tasks})
        }
    }
}

fn present<const DIRECT: bool>(
    v: &Viewer,
    w: &Window,
    rows: Vec<Day>,
    workouts: Vec<Workout>,
    mobile: bool,
) -> Option<Value> {
    let mut summary = Summary::default();
    let mut days = Vec::with_capacity(7);
    for day in rows {
        if (!DIRECT && day.tied)
            || !day.calories.is_finite()
            || !day.protein.is_finite()
            || (mobile && !day.total.is_finite())
        {
            return None;
        }
        let mut cardio = Vec::new();
        let mut lifting = Vec::new();
        let mut last = None;
        for a in workouts.iter().filter(|a| a.day == day.day) {
            // Bun sorts by whole seconds and retains the database order on
            // ties. Avoid inventing an order within either lane.
            let key = (a.started, a.lifting);
            if !DIRECT && last == Some(key) {
                return None;
            }
            last = Some(key);
            let mut entry = if a.lifting {
                json!({"title":a.title,"setCount":a.sets,"exerciseCount":a.exercises,
                    "volumeKg":if a.volume.is_finite() {a.volume} else {0.0}})
            } else if mobile {
                json!({"title":a.title,"sport":a.sport,"durationSeconds":a.duration_sec,"distanceMeters":a.distance_m})
            } else {
                json!({"title":a.title,"sport":a.sport,"durationSec":a.duration_sec,"distanceM":a.distance_m})
            };
            entry[if mobile { "workoutId" } else { "id" }] = json!(a.id);
            if a.lifting {
                lifting.push(entry);
            } else {
                cardio.push(entry);
            }
        }
        summary.cardio += cardio.len();
        summary.lifting += lifting.len();
        summary.completed += day.completed;
        summary.open += day.open;
        if let Some(score) = day.recovery_score {
            summary.scores += 1;
            summary.recovery += f64::from(score);
        }
        let mut item = json!({"date":day.day,"isToday":day.day==v.today,
            "tasks":{"completed":day.completed,"open":day.open},
            "nutrition":summary.nutrition(&day,v,mobile)});
        let signal = day.signal(mobile);
        if mobile {
            item["cardio"] = Value::Array(cardio);
            item["lifting"] = Value::Array(lifting);
            item["whoop"] = signal;
        } else {
            item["cardio"] = json!({"connection":connection(v.strava),"activities":cardio});
            item["lifting"] = json!({"connection":connection(v.hevy),"workouts":lifting});
            item["whoop"] = json!({"connection":connection(v.whoop),"signal":signal});
        }
        days.push(item);
    }
    let end = w.start + Days::new(6);
    let mut result = if mobile {
        json!({"startDate":w.start,"endDate":end,"isCurrent":w.next.is_none(),
               "previousDate":w.previous,"nextDate":w.next,
               "connections":{"strava":v.strava,"hevy":v.hevy,"whoop":v.whoop}})
    } else {
        json!({"weekStart":w.start,"weekEnd":end,"isCurrentWeek":w.next.is_none(),
               "previousWeek":w.previous,"nextWeek":w.next,"canGoNext":w.next.is_some()})
    };
    result["timeZone"] = json!(v.zone);
    result["today"] = json!(v.today);
    result["summary"] = summary.present(v, mobile);
    result["days"] = Value::Array(days);
    Some(result)
}

pub(crate) async fn load<const DIRECT: bool>(
    pool: &PgPool,
    owner: &str,
    date: Option<NaiveDate>,
    zone: Option<&str>,
    mobile: bool,
) -> Result<Option<(NaiveDate, Value)>, sqlx::Error> {
    let Some(mut v) = viewer::<DIRECT>(pool, owner, zone).await? else {
        return Ok(None);
    };
    if !v.configured {
        v.target_kcal = None;
        v.target_protein = None;
    }
    let w = window(v.today, date);
    let sessions = workouts(pool, owner, w.start, &v.zone).await?;
    let rows = days(pool, owner, w.start, &v, mobile).await?;
    Ok(present::<DIRECT>(&v, &w, rows, sessions, mobile).map(|body| (v.today, body)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_window_slides_but_navigation_always_uses_mondays() {
        let monday = web_date("2024-03-11").unwrap();
        for i in 0..7 {
            let today = monday + Days::new(i);
            for requested in [None, Some(monday), Some(today + Days::new(30))] {
                let w = window(today, requested);
                assert_eq!(w.start, monday - Days::new(3_u64.saturating_sub(i)));
                assert_eq!(w.previous, monday - Days::new(7));
                assert_eq!(w.next, None);
            }
            let past = window(today, Some(monday - Days::new(1)));
            assert_eq!(past.start, monday - Days::new(7));
            assert_eq!(past.next, Some(monday));
        }
    }

    #[test]
    fn web_dates_and_disconnected_lanes() {
        assert_eq!(web_date("2024-2-29"), Err("Week must be YYYY-MM-DD"));
        assert_eq!(
            web_date("2025-02-29"),
            Err("Week must be a real calendar date")
        );
        assert!(web_date("0099-01-01").is_err());
        assert_eq!(
            lane(false, 2),
            json!({"kind":"disconnected","connection":"disconnected","count":2})
        );
        assert_eq!(lane(true, 0)["kind"], "empty");
    }
}
