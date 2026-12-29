//! Owner-only workouts. Direct mode resolves WHOOP day boundaries here.
//! Detail enrichment and signing live in public/fitness/details.rs.
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::{StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{NaiveDateTime, Timelike};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    ApiError, User,
    mobile::not_found,
    nutrition::js_trim,
    pagination::{invalid, is_timestamp, param},
    parse_uuid,
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/fitness/workouts/{id}", get(detail::<false>))
        .route("/api/v1/fitness/workouts", get(list::<false>))
        .route("/api/v1/fitness/workouts/{id}", get(detail::<false>))
}

type Params = Vec<(String, String)>;

// Preserve the feed cursor's JSON field order, original case and full
// PostgreSQL timestamp precision. SQL compares wall times, not instants.
#[derive(Deserialize, Serialize)]
struct Position {
    s: Option<String>,
    c: String,
    i: String,
}
impl Position {
    fn encode(&self) -> String {
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(self).unwrap())
    }
    fn decode(raw: &str) -> Option<Self> {
        let value: Self = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(raw).ok()?).ok()?;
        let id = parse_uuid(&value.i)?;
        (value.encode() == raw
            && !id.is_nil()
            && !id.is_max()
            && is_timestamp(&value.c)
            && value.s.as_deref().is_none_or(is_timestamp))
        .then_some(value)
    }
}

pub(crate) fn time_filter(raw: &str) -> Option<NaiveDateTime> {
    if !raw.contains('T') || !raw.ends_with('Z') || !is_timestamp(raw) {
        return None;
    }
    let time = NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S%.fZ").ok()?;
    // Date in the client contract truncates microseconds to milliseconds.
    time.with_nanosecond(time.nanosecond() / 1_000_000 * 1_000_000)
}

fn search_pattern(query: &str) -> Option<String> {
    if query.is_empty() {
        return None;
    }
    let mut out = String::from("%");
    for c in query.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    Some(out)
}

// The mobile contract validates zones with Intl. Leave non-UTC names,
// offsets and invalid forms to that validator rather than accepting aliases
// that differ between Postgres and Intl.
fn check_in_bun(params: &Params) -> bool {
    param(params, "timeZone").is_some_and(|zone| !zone.eq_ignore_ascii_case("UTC"))
}

#[derive(FromRow)]
struct PageRow {
    id: Uuid,
    started: Option<String>,
    created: String,
    item: Value,
    has_whoop: bool,
}

pub(crate) async fn list<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    if !DIRECT && check_in_bun(&params) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let mut issues = Vec::new();
    let raw = param(&params, "limit").unwrap_or("20");
    let limit = raw.parse::<usize>().ok().filter(|n| {
        raw.len() <= 3 && raw.bytes().all(|b| b.is_ascii_digit()) && (1..=100).contains(n)
    });
    if limit.is_none() {
        issues.push(json!({"path":"limit","message":"limit must be from 1 to 100"}));
    }
    let cursor = param(&params, "cursor");
    let pos = cursor.and_then(Position::decode);
    if cursor.is_some() && pos.is_none() {
        issues
            .push(json!({"path":"cursor","message":"cursor must be a nextCursor from this list"}));
    }
    let mut time = |name: &str| {
        let raw = param(&params, name)?;
        let at = time_filter(raw);
        if at.is_none() {
            issues.push(json!({"path":name,"message":format!("{name} must be a UTC time such as 2026-12-01T00:00:00.000Z")}));
        }
        at
    };
    let from = time("from");
    let to = time("to");
    let sport = param(&params, "sport");
    let source = param(&params, "source");
    for (key, value, choices) in [
        (
            "sport",
            sport,
            &["run", "ride", "walk", "hike", "strength", "other"][..],
        ),
        ("source", source, &["manual", "hevy", "strava"][..]),
    ] {
        if value.is_some_and(|v| !choices.contains(&v)) {
            issues.push(
                json!({"path":key,"message":format!("{key} must be one of {}",choices.join(", "))}),
            );
        }
    }
    let q = js_trim(param(&params, "q").unwrap_or_default());
    if q.encode_utf16().count() > 200 || q.contains('\0') {
        issues.push(json!({"path":"q","message":"q must be at most 200 characters"}));
    }
    let Some(limit) = limit.filter(|_| issues.is_empty()) else {
        return Ok(invalid(issues));
    };

    let zone = if DIRECT {
        match crate::training_week::app_zone(&pool, &user.id, &params).await {
            Ok(z) => Some(z),
            Err(r) => return Ok(r),
        }
    } else {
        None
    };
    // Page the activities first. The per-activity aggregate cannot multiply
    // rows, so each non-warm-up set contributes once even without a weight.
    let mut rows = sqlx::query_as::<_, PageRow>(
        r#"
      WITH page AS (
        SELECT id, title, notes, sport, provider_slug, start_time, created_at,
               duration_sec, distance_m, elevation_gain_m
          FROM activities
         WHERE user_id=$1 AND status='active' AND deleted_at IS NULL
           AND ($2::timestamp IS NULL OR start_time >= $2)
           AND ($3::timestamp IS NULL OR start_time <= $3)
           AND ($4::text IS NULL OR sport=$4)
           AND ($5::text IS NULL OR CASE WHEN $5='manual' THEN provider_slug IS NULL ELSE provider_slug=$5 END)
           AND ($6::text IS NULL OR title ILIKE $6 OR notes ILIKE $6)
           AND ($7::text IS NULL OR
             CASE WHEN $8::text IS NULL THEN
                start_time IS NOT NULL OR (created_at,id)<($9::text::timestamp,$7::text::uuid)
             ELSE (start_time,created_at,id)<($8::text::timestamp,$9::text::timestamp,$7::text::uuid) END)
         ORDER BY start_time DESC NULLS FIRST,created_at DESC,id DESC LIMIT $10
      )
      SELECT a.id,to_char(start_time,'YYYY-MM-DD HH24:MI:SS.US') AS started,
             to_char(created_at,'YYYY-MM-DD HH24:MI:SS.US') AS created,
             EXISTS(SELECT 1 FROM whoop_cycles WHERE user_id=$1) AS has_whoop,
             jsonb_build_object('id',a.id,'title',title,'notes',notes,'sport',sport,
                'source',coalesce(provider_slug,'manual'),
                'startedAt',to_char(start_time,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
                'durationSeconds',duration_sec,'distanceMeters',distance_m,'elevationGainMeters',elevation_gain_m,
                'volumeKg',totals.volume,'setCount',totals.n,'whoop',CASE WHEN $11::text IS NOT NULL THEN (
                     SELECT jsonb_build_object('recoveryPercent',recovery_score,'strain',nullif(strain,'NaN'::numeric))
                     FROM whoop_cycles WHERE user_id=$1 AND local_date=((a.start_time AT TIME ZONE 'UTC') AT TIME ZONE $11)::date
                     AND (recovery_score IS NOT NULL OR nullif(strain,'NaN'::numeric) IS NOT NULL)
                     ORDER BY start_time DESC LIMIT 1) END) AS item
        FROM page a
        CROSS JOIN LATERAL (
          SELECT count(*) AS n,nullif(coalesce(sum(weight_kg*reps),0),'NaN'::numeric) AS volume
            FROM activity_sets WHERE activity_id=a.id AND set_type IS DISTINCT FROM 'warmup'
        ) totals
        ORDER BY start_time DESC NULLS FIRST,created_at DESC,id DESC
    "#,
    )
    .bind(&user.id)
    .bind(from)
    .bind(to)
    .bind(sport)
    .bind(source)
    .bind(search_pattern(q))
    .bind(pos.as_ref().map(|p| &p.i))
    .bind(pos.as_ref().and_then(|p| p.s.as_ref()))
    .bind(pos.as_ref().map(|p| &p.c))
    .bind((limit+1) as i64)
    .bind(zone)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(ApiError::mobile)?;
    if !DIRECT
        && rows
            .iter()
            .take(limit)
            .any(|r| r.has_whoop && r.started.is_some())
    {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let next = (rows.len() > limit).then(|| {
        let last = &rows[limit - 1];
        Position {
            s: last.started.clone(),
            c: last.created.clone(),
            i: last.id.to_string(),
        }
        .encode()
    });
    rows.truncate(limit);
    let items: Vec<_> = rows.into_iter().map(|row| row.item).collect();
    Ok(Json(json!({"items":items,"nextCursor":next})).into_response())
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct StoredSet {
    exercise_name: String,
    exercise_id: Option<Uuid>,
    tracking_type: Option<String>,
    set_type: Option<String>,
    reps: Option<i32>,
    weight_kg: Option<String>,
    duration_sec: Option<i32>,
    distance_m: Option<i32>,
    notes: Option<String>,
    order_index: i32,
}

impl StoredSet {
    fn weight(&self) -> Option<f64> {
        self.weight_kg
            .as_deref()?
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
    }

    fn mobile(&self) -> Value {
        let kind = self
            .set_type
            .as_deref()
            .filter(|kind| matches!(*kind, "warmup" | "dropset" | "failure"))
            .unwrap_or("working");
        json!({"kind":kind,"weightKg":self.weight(),"reps":self.reps,"durationSeconds":self.duration_sec,
        "distanceMeters":self.distance_m,"notes":self.notes})
    }
}

fn exercises(sets: &[StoredSet]) -> Vec<Value> {
    sets.chunk_by(|a, b| a.exercise_id == b.exercise_id && a.exercise_name == b.exercise_name)
        .flat_map(|same| same.chunks(30))
        .map(|group| {
            let first = &group[0];
            let sets: Vec<_> = group.iter().map(StoredSet::mobile).collect();
            json!({"exerciseId":first.exercise_id,"name":first.exercise_name,
                "trackingType":first.tracking_type,"sets":sets})
        })
        .collect()
}

#[derive(FromRow)]
struct Workout {
    activity: Value,
    rpe: Option<i32>,
    defer: bool,
}
pub(crate) async fn detail<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
    uri: Uri,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let mobile = uri.path().starts_with("/api/v1/");
    let missing = || {
        if mobile {
            not_found("Workout not found.")
        } else {
            ApiError::not_found("Workout not found").into_response()
        }
    };
    let failed = |error| {
        if mobile {
            ApiError::mobile(error)
        } else {
            ApiError::database(error, "Failed to get workout detail")
        }
    };
    let Some(id) = parse_uuid(&raw) else {
        return Ok(missing());
    };
    if !DIRECT && mobile && check_in_bun(&params) {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let workout = sqlx::query_as::<_, Workout>(
        r#"
       SELECT rpe,
        (provider_slug IS NOT DISTINCT FROM 'strava'
          OR (start_time IS NOT NULL AND EXISTS (SELECT 1 FROM whoop_cycles WHERE user_id=$1))
          OR EXISTS (SELECT 1 FROM hevy_workout_exports WHERE user_id=$1 AND activity_id=$2)) AS defer,
        jsonb_build_object(
            'id',id,'userId',user_id,'source',source,'title',title,'notes',notes,
            'providerSlug',provider_slug,'sport',sport,'durationSec',duration_sec,
            'distanceM',distance_m,'elevationGainM',elevation_gain_m,'caloriesKcal',calories_kcal,
            'avgHr',avg_hr,'maxHr',max_hr,'visibility',visibility,
            'routePolyline',route_polyline,'routeMapPolyline',route_polyline,'elevationProfile',NULL,
            'startTime',to_char(start_time,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
            'endTime',to_char(end_time,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
            'createdAt',to_char(created_at,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
            'startTimeUtc',to_char(start_time,'YYYY-MM-DD"T"HH24:MI:SS"Z"')
        ) AS activity
        FROM activities WHERE id=$2 AND user_id=$1 AND status='active' AND deleted_at IS NULL
    "#,
    )
    .bind(&user.id)
    .bind(id)
    .persistent(*crate::database::PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(failed)?;
    let Some(Workout {
        activity: a,
        rpe,
        defer,
    }) = workout
    else {
        return Ok(missing());
    };
    if !DIRECT && defer {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let sets = sqlx::query_as::<_, StoredSet>(
        "SELECT s.exercise_name,e.id AS exercise_id,e.tracking_type,s.set_type,s.reps,
          s.weight_kg::text AS weight_kg,s.duration_sec,s.distance_m,s.notes,s.order_index
        FROM activity_sets s JOIN activities a ON a.id=s.activity_id
        LEFT JOIN exercises e ON e.id=s.exercise_id AND (e.user_id IS NULL OR e.user_id=a.user_id)
        WHERE a.id=$2 AND a.user_id=$1 AND a.status='active' AND a.deleted_at IS NULL
        ORDER BY s.order_index,s.id",
    )
    .bind(&user.id)
    .bind(id)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(failed)?;
    // The Bun query does not define the order for tied positions.
    if !DIRECT
        && sets
            .windows(2)
            .any(|pair| pair[0].order_index == pair[1].order_index)
    {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let working = sets
        .iter()
        .filter(|set| set.set_type.as_deref() != Some("warmup"));
    let count = working.clone().count();
    let volume: f64 = working
        .filter_map(|s| Some(s.weight()? * s.reps? as f64))
        .fold(0.0, |total, kg| total + kg);
    let body = if mobile {
        let route = a["routePolyline"].as_str().filter(|s| !s.is_empty());
        json!({
            "id":id,"title":a["title"],"notes":a["notes"],"sport":a["sport"],
            "source":a["providerSlug"].as_str().unwrap_or("manual"),
            "startedAt":a["startTime"],"durationSeconds":a["durationSec"],"distanceMeters":a["distanceM"],
            "elevationGainMeters":a["elevationGainM"],"volumeKg":(volume*100.0).round()/100.0,
            "setCount":count,"endedAt":a["endTime"],
            "visibility":if a["visibility"]=="followers"{"friends"}else{a["visibility"].as_str().unwrap_or("private")},
            "caloriesKcal":a["caloriesKcal"],"averageHeartRateBpm":a["avgHr"],"maxHeartRateBpm":a["maxHr"],
            "perceivedExertion":rpe,"exercises":exercises(&sets),"routePolyline":route,
            "elevationProfile":null,"photos":[],"whoop":null,"hevyExport":null
        })
    } else {
        json!({"activity":a,"sets":sets,"setsCount":count,"volumeKg":volume,"strava":null,"whoop":null,"hevy":null})
    };
    Ok(Json(body).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_preserves_nullable_start_and_submillisecond_order() {
        let pos = Position {
            s: None,
            c: "2026-11-12 04:30:00.123456".into(),
            i: "47770e05-86c6-4d1b-8db0-32d3ce67252e".into(),
        };
        let encoded = pos.encode();
        let decoded = Position::decode(&encoded).unwrap();
        assert_eq!(decoded.s, None);
        assert_eq!(decoded.c, pos.c);
        assert!(Position::decode(&(encoded + "=")).is_none());
        assert!(
            Position::decode(
                &Position {
                    c: "2026-02-30 00:00:00".into(),
                    ..pos
                }
                .encode()
            )
            .is_none()
        );
    }

    #[test]
    fn long_exercises_split_into_editable_groups() {
        let sets: Vec<_> = (0..31)
            .map(|order_index| StoredSet {
                exercise_name: "Press".into(),
                exercise_id: None,
                tracking_type: None,
                set_type: None,
                reps: Some(3),
                weight_kg: Some("4.25".into()),
                duration_sec: None,
                distance_m: None,
                notes: None,
                order_index,
            })
            .collect();
        let items = exercises(&sets);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["sets"].as_array().unwrap().len(), 30);
        assert_eq!(items[1]["sets"][0]["kind"], "working");
    }

    #[test]
    fn inclusive_filters_use_js_dates_and_literal_search() {
        assert_eq!(
            time_filter("2026-03-02T00:00:00.123456Z")
                .unwrap()
                .nanosecond(),
            123_000_000
        );
        assert!(time_filter("2026-03-02 00:00:00Z").is_none());
        assert_eq!(search_pattern(r"%a_b\").unwrap(), r"%\%a\_b\\%");
    }
}
