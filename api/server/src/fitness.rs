//! Web reads and shared record calculations for the signed-in owner.
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    routing::get,
};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{ApiError, User, nutrition::js_trim};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/fitness/routines", get(routines))
        .route("/api/fitness/exercises/{name}", get(exercise))
        .route("/api/fitness/page-data/exercise", get(exercise_page))
}

// URLSearchParams.get takes the first value. parsePage uses parseInt(raw, 10),
// including a leading plus and trailing non-digits, before applying its cap.
pub(crate) fn page_value(params: &[(String, String)], key: &str, fallback: i64, max: i64) -> i64 {
    let Some((_, raw)) = params.iter().find(|(k, _)| k == key) else {
        return fallback;
    };
    let raw = js_trim(raw);
    let mut value = 0;
    for digit in raw
        .strip_prefix('+')
        .unwrap_or(raw)
        .bytes()
        .take_while(u8::is_ascii_digit)
    {
        value = value * 10 + i64::from(digit - b'0');
        if value >= max {
            return max;
        }
    }
    if value == 0 { fallback } else { value }
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Routine {
    id: Uuid,
    user_id: String,
    provider_slug: Option<String>,
    external_id: Option<String>,
    name: Option<String>,
    notes: Option<String>,
    folder_external_id: Option<String>,
    provider_data: Value,
    created_at: String,
    updated_at: String,
    folder_title: Option<String>,
    item_count: String,
    exercises: Value,
}

#[derive(Serialize)]
struct RoutinePage {
    items: Vec<Routine>,
    pagination: Value,
}

async fn routines(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Json<RoutinePage>, ApiError> {
    let page = page_value(&params, "page", 1, 1_000_000);
    let limit = page_value(&params, "limit", 20, 100);
    let failed = |error| ApiError::database(error, "Failed to get fitness routines");

    // Page before expanding items. postgres.js returns uncast counts (int8)
    // and the decimal weights and custom metrics as strings.
    let items = sqlx::query_as::<_, Routine>(
        r#"WITH page AS (
             SELECT id, user_id, provider_slug, external_id, name, notes,
                    folder_external_id, provider_data, created_at, updated_at
               FROM fitness_routines
              WHERE user_id = $1 AND deleted_at IS NULL
              ORDER BY updated_at DESC, id DESC LIMIT $2 OFFSET $3
           )
           SELECT r.id, r.user_id, r.provider_slug, r.external_id, r.name, r.notes,
                  r.folder_external_id, r.provider_data, f.title AS folder_title,
                  to_char(r.created_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS created_at,
                  to_char(r.updated_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS updated_at,
                  items.item_count, items.exercises
             FROM page r
             LEFT JOIN fitness_routine_folders f
               ON f.user_id = r.user_id AND f.external_id = nullif(r.folder_external_id, '')
              AND f.provider_slug = 'hevy' AND f.deleted_at IS NULL
             CROSS JOIN LATERAL (
               SELECT count(*)::text AS item_count,
                      coalesce(jsonb_agg(jsonb_build_object(
                        'id', i.id, 'name', i.exercise_name, 'notes', i.notes,
                        'restSeconds', i.rest_seconds, 'orderIndex', i.order_index,
                        'supersetId', i.superset_id,
                        'sets', coalesce((
                          SELECT jsonb_agg(jsonb_build_object(
                            'id', s.id, 'orderIndex', s.order_index, 'setType', s.set_type,
                            'reps', s.reps, 'repRangeStart', s.rep_range_start,
                            'repRangeEnd', s.rep_range_end, 'weightKg', s.weight_kg::text,
                            'distanceM', s.distance_m, 'durationSec', s.duration_sec,
                            'customMetric', s.custom_metric::text
                          ) ORDER BY s.order_index)
                          FROM fitness_routine_sets s WHERE s.item_id = i.id
                        ), '[]'::jsonb)
                      ) ORDER BY i.order_index, i.created_at), '[]'::jsonb) AS exercises
                 FROM fitness_routine_items i WHERE i.routine_id = r.id
             ) items
            ORDER BY r.updated_at DESC, r.id DESC"#,
    )
    .bind(&user.id)
    .bind(limit)
    .bind((page - 1) * limit)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(failed)?;
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fitness_routines WHERE user_id = $1 AND deleted_at IS NULL",
    )
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_one(&pool)
    .await
    .map_err(failed)?;
    let pages = (total + limit - 1) / limit;
    Ok(Json(RoutinePage {
        items,
        pagination: json!({
            "page": page, "limit": limit, "totalCount": total.to_string(),
            "totalPages": pages, "hasMore": page < pages
        }),
    }))
}

#[derive(FromRow)]
pub(crate) struct LoggedSet {
    pub(crate) exercise_name: String,
    activity_id: Uuid,
    title: Option<String>,
    performed_at: String,
    warmup: bool,
    weight_kg: Option<f64>,
    reps: Option<i32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Record<'a> {
    pub(crate) value_kg: f64,
    pub(crate) weight_kg: f64,
    pub(crate) reps: Option<i32>,
    pub(crate) activity_id: Uuid,
    pub(crate) performed_at: &'a str,
}

fn prefer<'a>(record: &mut Option<Record<'a>>, set: &'a LoggedSet, weight: f64, value: f64) {
    // Keep the first set on ties in one session. Across sessions the most
    // recent date wins a tie, including the tolerance in exercise-records.ts.
    const TIE_KG: f64 = 0.000_001;
    if record.as_ref().is_none_or(|best| {
        value > best.value_kg + TIE_KG
            || (best.value_kg <= value + TIE_KG && set.performed_at.as_str() > best.performed_at)
    }) {
        *record = Some(Record {
            value_kg: value,
            weight_kg: weight,
            reps: set.reps,
            activity_id: set.activity_id,
            performed_at: &set.performed_at,
        });
    }
}

// The same Hevy rep-to-percentage table as exercise-records.ts. More than
// 30 reps still counts as 50% of the estimated one-rep maximum.
pub(crate) const PERCENT: [u8; 30] = [
    100, 97, 94, 92, 89, 86, 83, 81, 78, 75, 73, 71, 70, 68, 67, 65, 64, 63, 61, 60, 59, 58, 57,
    56, 55, 54, 53, 52, 51, 50,
];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Session<'a> {
    pub(crate) activity_id: Uuid,
    pub(crate) title: Option<&'a str>,
    pub(crate) performed_at: &'a str,
    pub(crate) volume_kg: f64,
    pub(crate) heaviest_weight_kg: Option<f64>,
    pub(crate) estimated_one_rep_max_kg: Option<f64>,
    #[serde(skip)]
    pub(crate) set_count: usize,
}

pub(crate) struct Summary<'a> {
    pub(crate) estimated: Option<Record<'a>>,
    pub(crate) heaviest: Option<Record<'a>>,
    pub(crate) best_volume: Option<Record<'a>>,
    pub(crate) sessions: Vec<Session<'a>>,
}

pub(crate) fn summarize(sets: &[LoggedSet]) -> Summary<'_> {
    let mut estimated = None;
    let mut heaviest = None;
    let mut best_volume = None;
    let mut sessions = Vec::new();
    // The query groups sets by workout in record tie-breaking order. The
    // series itself uses performedAt (including the createdAt fallback).
    for group in sets.chunk_by(|a, b| a.activity_id == b.activity_id) {
        let first = &group[0];
        let mut volume = 0.0;
        let mut count = 0;
        let mut max_weight = None;
        let mut max_estimate = None;
        for set in group.iter().filter(|set| !set.warmup) {
            count += 1;
            let Some(weight) = set.weight_kg.filter(|w| w.is_finite()) else {
                continue;
            };
            let reps = set.reps.unwrap_or(0);
            let set_volume = weight * f64::from(reps);
            volume += set_volume.max(0.0);
            if weight <= 0.0 {
                continue;
            }
            max_weight = Some(weight.max(max_weight.unwrap_or(0.0)));
            prefer(&mut heaviest, set, weight, weight);
            if reps > 0 {
                let percent = PERCENT[(reps as usize).min(PERCENT.len()) - 1];
                let estimate = weight * 100.0 / f64::from(percent);
                max_estimate = Some(estimate.max(max_estimate.unwrap_or(0.0)));
                prefer(&mut estimated, set, weight, estimate);
                prefer(&mut best_volume, set, weight, set_volume);
            }
        }
        sessions.push(Session {
            activity_id: first.activity_id,
            title: first.title.as_deref(),
            performed_at: &first.performed_at,
            volume_kg: volume,
            heaviest_weight_kg: max_weight,
            estimated_one_rep_max_kg: max_estimate,
            set_count: count,
        });
    }
    sessions.sort_by_key(|s| (s.performed_at, s.activity_id));
    Summary {
        estimated,
        heaviest,
        best_volume,
        sessions,
    }
}

fn exercise_detail(name: &str, sets: &[LoggedSet]) -> Value {
    let Summary {
        estimated,
        heaviest,
        best_volume,
        sessions,
    } = summarize(sets);
    let workouts: Vec<_> = sessions
        .iter()
        .rev()
        .map(|s| {
            json!({
                "id": s.activity_id, "title": s.title, "performedAt": s.performed_at,
                "volumeKg": s.volume_kg, "setCount": s.set_count,
            })
        })
        .collect();
    json!({
        "name": name, "estimatedOneRepMax": estimated, "heaviestWeight": heaviest,
        "bestSetVolume": best_volume, "volumeSeries": sessions, "workouts": workouts,
    })
}

pub(crate) async fn strength_sets(
    pool: &PgPool,
    user_id: &str,
    name: Option<&str>,
    exercise_id: Option<Uuid>,
) -> Result<Vec<LoggedSet>, sqlx::Error> {
    sqlx::query_as::<_, LoggedSet>(
        r#"SELECT s.exercise_name, a.id AS activity_id, a.title,
                  to_char(coalesce(a.start_time, a.created_at), 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS performed_at,
                  s.set_type IS NOT DISTINCT FROM 'warmup' AS warmup,
                  s.weight_kg::float8 AS weight_kg, s.reps
             FROM activity_sets s
             JOIN activities a ON a.id = s.activity_id
            WHERE a.user_id = $1 AND a.sport = 'strength'
              AND a.status = 'active' AND a.deleted_at IS NULL
              AND (CASE WHEN $3::uuid IS NOT NULL THEN s.exercise_id = $3 OR
                   (s.exercise_id IS NULL AND s.exercise_name = $2)
                   ELSE $2::text IS NULL OR s.exercise_name = $2 END)
            ORDER BY a.start_time, a.id, s.order_index"#,
    )
    .bind(user_id)
    .bind(name)
    .bind(exercise_id)
    .persistent(*crate::database::PREPARE)
    .fetch_all(pool)
    .await
}

async fn exercise(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(name): Path<String>,
) -> Result<Json<Value>, ApiError> {
    load_exercise(&pool, &user.id, &name).await
}

async fn exercise_page(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Json<Value>, ApiError> {
    // Keep the name in the query: "search" is a valid exercise as well as a catalog route.
    let name = crate::pagination::param(&params, "name").unwrap_or_default();
    load_exercise(&pool, &user.id, name).await
}

async fn load_exercise(pool: &PgPool, user_id: &str, name: &str) -> Result<Json<Value>, ApiError> {
    let missing = || ApiError::not_found("Exercise not found");
    if name.contains('\0') || !(1..=160).contains(&name.encode_utf16().count()) {
        return Err(missing());
    }
    let sets = strength_sets(pool, user_id, Some(name), None)
        .await
        .map_err(|error| ApiError::database(error, "Failed to get exercise"))?;
    if sets.is_empty() {
        return Err(missing());
    }
    Ok(Json(exercise_detail(name, &sets)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn invalid_page_queries_return_web_errors_before_using_the_pool() {
        use axum::{
            Router,
            body::{Body, to_bytes},
            http::Request,
            routing::get,
        };
        use tower::ServiceExt;

        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let app = Router::new()
            .route("/api/fitness/page-data/exercise", get(exercise_page))
            .route(
                "/api/fitness/page-data/routine",
                get(crate::fitness_details::routine_page),
            )
            .with_state(pool)
            .layer(Extension(User {
                id: "fixture".into(),
            }));
        for (path, error) in [
            ("exercise", "Exercise not found"),
            ("exercise?name=&name=search", "Exercise not found"),
            ("exercise?name=bad%00input", "Exercise not found"),
            ("routine", "Routine not found"),
            (
                "routine?id=%zz&id=11111111-1111-4111-8111-111111111111",
                "Routine not found",
            ),
        ] {
            let request = Request::get(format!("/api/fitness/page-data/{path}"))
                .body(Body::empty())
                .unwrap();
            let response = app.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), 404);
            let bytes = to_bytes(response.into_body(), 1024).await.unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&bytes).unwrap(),
                json!({"error":error})
            );
        }
    }

    #[test]
    fn page_values_match_decimal_prefixes_defaults_and_caps() {
        let param = |raw: &str| ("limit".to_string(), raw.to_string());
        let limit = |params: &[_]| page_value(params, "limit", 20, 100);
        assert_eq!(limit(&[]), 20);
        assert_eq!(limit(&[param("\u{feff} +003.5"), param("1")]), 3);
        assert_eq!(limit(&[param("99999999999999999999")]), 100);
        for raw in ["", "-1", "0x10", "\u{85}1", "+", "bad"] {
            assert_eq!(limit(&[param(raw)]), 20);
        }
    }

    #[test]
    fn workout_order_warmups_and_record_ties() {
        let logged = |id, date: &str, warmup, weight, reps| LoggedSet {
            exercise_name: "Row".to_owned(),
            activity_id: Uuid::from_u128(id),
            title: None,
            performed_at: date.to_owned(),
            warmup,
            weight_kg: Some(weight),
            reps,
        };
        let result = exercise_detail(
            "Row",
            &[
                logged(1, "2025-02-01", false, 90.0, Some(1)),
                logged(1, "2025-02-01", false, 90.0, Some(2)),
                logged(2, "2025-02-02", false, 90.0, None),
                logged(2, "2025-02-02", false, 50.0, Some(31)),
                logged(3, "2025-01-01", true, 900.0, Some(10)),
            ],
        );
        assert_eq!(result["heaviestWeight"]["performedAt"], "2025-02-02");
        assert!(result["heaviestWeight"]["reps"].is_null());
        assert_eq!(result["estimatedOneRepMax"]["valueKg"], 100.0);
        assert_eq!(result["bestSetVolume"]["valueKg"], 1550.0);
        assert_eq!(result["workouts"][0]["setCount"], 2);
        assert_eq!(result["workouts"][2]["setCount"], 0);
        assert_eq!(result["volumeSeries"][0]["volumeKg"], 0.0);
        assert_eq!(result["volumeSeries"][1]["volumeKg"], 270.0);
        assert_eq!(
            result["volumeSeries"][1]["estimatedOneRepMaxKg"],
            9000.0 / 97.0
        );
    }
}
