//! Owner-only routine pages and daily weight trends for token clients.
use std::collections::BTreeMap;

use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{NaiveDate, NaiveDateTime};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    ApiError, User,
    nutrition::js_trim,
    pagination::{decode_cursor, encode_cursor, invalid, param},
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/fitness/routines", get(routines))
        .route("/api/v1/fitness/body-weight", get(body_weight))
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Routine {
    id: Uuid,
    name: Option<String>,
    notes: Option<String>,
    source: String,
    folder_name: Option<String>,
    updated_at: String,
    exercise_count: i64,
    #[serde(skip)]
    updated_at_text: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RoutinePage {
    items: Vec<Routine>,
    next_cursor: Option<String>,
}

async fn routines(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let mut issues = Vec::new();
    let raw = param(&params, "limit").unwrap_or("20");
    let limit = raw.parse::<usize>().ok().filter(|n| {
        raw.len() <= 3 && raw.bytes().all(|b| b.is_ascii_digit()) && (1..=100).contains(n)
    });
    if limit.is_none() {
        issues.push(json!({"path": "limit", "message": "limit must be from 1 to 100"}));
    }
    let cursor = param(&params, "cursor");
    let after = cursor.and_then(|raw| decode_cursor("routines", raw));
    if cursor.is_some() && after.is_none() {
        issues.push(
            json!({"path": "cursor", "message": "cursor must be a nextCursor from this list"}),
        );
    }
    let Some(limit) = limit.filter(|_| issues.is_empty()) else {
        return Ok(invalid(issues));
    };
    let (timestamp, id) = after.unzip();
    // Display milliseconds, but seek with the original PostgreSQL microseconds.
    // Each item belongs to exactly one routine and Hevy folder keys are unique
    // within an account. Neither lookup can multiply the rows being paged.
    let mut items = sqlx::query_as::<_, Routine>(
        r#"SELECT r.id, r.name, r.notes, coalesce(r.provider_slug, 'manual') AS source,
                  f.title AS folder_name,
                  to_char(r.updated_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS updated_at,
                  to_char(r.updated_at, 'YYYY-MM-DD HH24:MI:SS.US') AS updated_at_text,
                  (SELECT count(*) FROM fitness_routine_items i
                    WHERE i.routine_id = r.id) AS exercise_count
             FROM fitness_routines r
             LEFT JOIN fitness_routine_folders f
               ON f.user_id = r.user_id AND f.provider_slug = 'hevy'
              AND f.external_id = coalesce(r.folder_external_id, '') AND f.deleted_at IS NULL
            WHERE r.user_id = $1 AND r.deleted_at IS NULL
              AND ($2::text IS NULL OR (r.updated_at, r.id) < ($2::text::timestamp, $3::uuid))
            ORDER BY r.updated_at DESC, r.id DESC
            LIMIT $4"#,
    )
    .bind(&user.id)
    .bind(timestamp)
    .bind(id)
    .bind(limit as i64 + 1)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(ApiError::mobile)?;
    let next_cursor = (items.len() > limit).then(|| {
        let last = &items[limit - 1];
        encode_cursor("routines", &last.updated_at_text, &last.id.to_string())
    });
    items.truncate(limit);
    Ok(Json(RoutinePage { items, next_cursor }).into_response())
}

fn day(params: &[(String, String)], name: &str, issues: &mut Vec<Value>) -> Option<NaiveDate> {
    let raw = param(params, name)?;
    let parsed = raw
        .parse::<NaiveDate>()
        .ok()
        .filter(|date| ("1900-01-01"..="2100-12-31").contains(&raw) && date.to_string() == raw);
    if parsed.is_none() {
        issues.push(json!({
            "path": name,
            "message": format!("{name} must be a day such as 2026-12-01, from 1900-01-01 to 2100-12-31")
        }));
    }
    parsed
}

#[derive(FromRow)]
struct Weight {
    recorded_at: NaiveDateTime,
    created_at: NaiveDateTime,
    from_provider: bool,
    name: String,
    kg: f64,
}

impl Weight {
    // A correction entered by the person wins over an import. Among imports
    // use the latest measurement, among corrections the latest creation.
    fn rank(&self) -> (bool, i64) {
        let at = if self.from_provider {
            self.recorded_at
        } else {
            self.created_at
        };
        (!self.from_provider, at.and_utc().timestamp_millis())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Point {
    date: NaiveDate,
    weight_kg: f64,
    trend_kg: f64,
}

fn trend_points(
    weights: Vec<Weight>,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> Vec<Point> {
    let mut daily = BTreeMap::<NaiveDate, Weight>::new();
    for weight in weights {
        if !weight.kg.is_finite()
            || weight.kg <= 0.0
            || !js_trim(&weight.name).eq_ignore_ascii_case("weight")
        {
            continue;
        }
        let date = weight.recorded_at.date();
        if daily
            .get(&date)
            .is_none_or(|current| weight.rank() >= current.rank())
        {
            daily.insert(date, weight);
        }
    }

    // trendWeightSeries uses a 10-day time constant. Keep the unrounded trend
    // across the full history, even when the requested chart starts later.
    let mut points = Vec::new();
    let mut previous: Option<NaiveDate> = None;
    let mut trend = 0.0;
    for (date, weight) in daily {
        if to.is_some_and(|end| date > end) {
            break;
        }
        trend = match previous {
            None => weight.kg,
            Some(last) => {
                let elapsed = (date - last).num_days() as f64;
                let alpha = 1.0 - (-elapsed / 10.0).exp();
                alpha * weight.kg + (1.0 - alpha) * trend
            }
        };
        previous = Some(date);
        if from.is_none_or(|start| date >= start) {
            points.push(Point {
                date,
                weight_kg: (weight.kg * 100.0).round() / 100.0,
                trend_kg: (trend * 100.0).round() / 100.0,
            });
        }
    }
    points
}

#[derive(Serialize)]
struct BodyWeight {
    points: Vec<Point>,
}

async fn body_weight(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let mut issues = Vec::new();
    let from = day(&params, "from", &mut issues);
    let to = day(&params, "to", &mut issues);
    if !issues.is_empty() {
        return Ok(invalid(issues));
    }
    // The first Kamille weight still cuts off later imports after deletion.
    // JS Date comparisons use milliseconds, and legacy null origins affect
    // same-day ranking but never trigger the import cutoff.
    let weights = sqlx::query_as::<_, Weight>(
        "WITH cutoff AS (
             SELECT date_trunc('milliseconds', min(e.recorded_at)) AS first_at
               FROM fitness_progress_entries e
               JOIN fitness_progress_measurements m ON m.entry_id = e.id
              WHERE e.user_id = $1 AND e.origin = 'kamille' AND m.kind = 'weight'
         )
         SELECT e.recorded_at, e.created_at, m.name, m.value::float8 AS kg,
                coalesce(e.origin <> 'kamille', e.provider_slug IS NOT NULL) AS from_provider
           FROM fitness_progress_entries e
           JOIN fitness_progress_measurements m ON m.entry_id = e.id
           CROSS JOIN cutoff
          WHERE e.user_id = $1 AND e.deleted_at IS NULL AND m.kind = 'weight'
            AND (cutoff.first_at IS NULL OR e.origin IS NULL OR e.origin NOT IN ('whoop', 'hevy')
                 OR date_trunc('milliseconds', e.recorded_at) <= cutoff.first_at)",
    )
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_all(&pool)
    .await
    .map_err(ApiError::mobile)?;
    Ok(Json(BodyWeight {
        points: trend_points(weights, from, to),
    })
    .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routine_cursor_matches_bun_and_preserves_microseconds() {
        let id = "b5e4f902-7c3d-4d8e-8f10-2b3c4d5e6f70";
        let timestamp = "2026-12-02 08:00:00.123456";
        let cursor = "WyJyb3V0aW5lcyIsIjIwMjYtMTItMDIgMDg6MDA6MDAuMTIzNDU2IiwiYjVlNGY5MDItN2MzZC00ZDhlLThmMTAtMmIzYzRkNWU2ZjcwIl0";
        assert_eq!(encode_cursor("routines", timestamp, id), cursor);
        assert_eq!(
            decode_cursor("routines", cursor),
            Some((timestamp.into(), crate::parse_uuid(id).unwrap()))
        );
        assert!(decode_cursor("routines", &format!("{cursor}=")).is_none());
        assert!(
            decode_cursor(
                "routines",
                &encode_cursor("routines", "2024-02-29T23:59:59+03:00", &id.to_uppercase())
            )
            .is_some()
        );
        for invalid in [
            "2026-02-29 12:00:00",
            "0000-01-01 12:00:00",
            "2026-01-01 24:00:00",
            "2026-01-01 12:00:60",
            "2026-12-02 08:00:00.1234567",
        ] {
            assert!(decode_cursor("routines", &encode_cursor("routines", invalid, id)).is_none());
        }
    }

    #[test]
    fn trend_uses_prior_days_before_filtering_and_prefers_corrections() {
        let weight = |date: &str, kg: f64, from_provider: bool| {
            let at = date
                .parse::<NaiveDate>()
                .unwrap()
                .and_hms_opt(12, 0, 0)
                .unwrap();
            Weight {
                recorded_at: at,
                created_at: at,
                from_provider,
                name: " Weight ".into(),
                kg,
            }
        };
        let points = trend_points(
            vec![
                weight("2026-12-06", 78.1, false),
                weight("2026-11-30", 78.9, true),
                weight("2026-12-04", 78.4, false),
                weight("2026-12-04", 90.0, true),
                weight("2026-12-05", 0.0, false),
                weight("2026-12-07", 79.0, false),
            ],
            Some("2026-12-04".parse().unwrap()),
            Some("2026-12-06".parse().unwrap()),
        );
        assert_eq!(
            json!(points),
            json!([
                {"date": "2026-12-04", "weightKg": 78.4, "trendKg": 78.74},
                {"date": "2026-12-06", "weightKg": 78.1, "trendKg": 78.62}
            ])
        );
    }
}
