//! Exercise catalogue for both clients and the mobile record/history contract.
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    ApiError, User,
    fitness::{LoggedSet, Record, page_value, strength_sets, summarize},
    mobile::not_found,
    nutrition::js_trim,
    pagination::{invalid, is_timestamp, param},
    parse_uuid,
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/fitness/exercises", get(web_list::<false>))
        .route("/api/fitness/exercises/search", get(web_search::<false>))
        .route("/api/v1/fitness/exercises", get(mobile_list))
        .route("/api/v1/fitness/exercises/{id}", get(detail))
        .route("/api/v1/fitness/exercise-history", get(history))
}

/// Installed only by the public app router when the native consumer owns linking.
#[derive(Clone)]
pub(crate) struct NativeFitness(#[allow(dead_code)] pub(crate) PgPool);

pub(crate) async fn defer_link(
    pool: &PgPool,
    user: &str,
    native: Option<&Extension<NativeFitness>>,
) -> Result<bool, ApiError> {
    if !needs_linking(pool, user).await.map_err(ApiError::mobile)? {
        return Ok(false);
    }
    let Some(Extension(NativeFitness(_db))) = native else {
        return Ok(true);
    };
    #[cfg(feature = "native-auth")]
    crate::public::app_fitness::repair(_db, user).await;
    Ok(false)
}

const MISSING: &str = "Exercise not found.";
const LONG: &str = "Exercise search must be at most 120 characters";
const MUSCLES: &[&str] = &[
    "abdominals",
    "shoulders",
    "biceps",
    "triceps",
    "forearms",
    "quadriceps",
    "hamstrings",
    "calves",
    "glutes",
    "abductors",
    "adductors",
    "lats",
    "upper_back",
    "traps",
    "lower_back",
    "chest",
    "cardio",
    "neck",
    "full_body",
    "other",
];
const EQUIPMENT: &[&str] = &[
    "none",
    "barbell",
    "dumbbell",
    "kettlebell",
    "machine",
    "plate",
    "resistance_band",
    "suspension",
    "cable",
    "other",
];
type Params = Vec<(String, String)>;

// The existing GET may repair exercise links. Defer even if Hevy might still
// be syncing so only Bun decides whether it is safe to touch those links.
pub(crate) async fn needs_linking(pool: &PgPool, user: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM activity_sets s JOIN activities a ON a.id = s.activity_id
             WHERE a.user_id = $1 AND s.exercise_id IS NULL
            UNION ALL
            SELECT 1 FROM fitness_routine_items i JOIN fitness_routines r ON r.id = i.routine_id
             WHERE r.user_id = $1 AND i.exercise_id IS NULL
        )",
    )
    .bind(user)
    .persistent(*crate::database::PREPARE)
    .fetch_one(pool)
    .await
}

pub(crate) fn kilograms(value: f64) -> f64 {
    // Record and session metrics are nonnegative.
    (value * 100.0).round() / 100.0
}

fn record(hit: Option<Record<'_>>) -> Option<Value> {
    hit.map(|r| {
        json!({
            "valueKg": kilograms(r.value_kg), "weightKg": kilograms(r.weight_kg),
            "reps": r.reps, "workoutId": r.activity_id, "performedAt": r.performed_at,
        })
    })
}

fn with_history(mut item: Value, sets: &[LoggedSet]) -> Json<Value> {
    let summary = summarize(sets);
    item["lastPerformedAt"] = json!(summary.sessions.last().map(|s| s.performed_at));
    item["records"] = json!({
        "estimatedOneRepMax": record(summary.estimated),
        "heaviestWeight": record(summary.heaviest),
        "bestSetVolume": record(summary.best_volume)
    });
    item["history"] = Value::Array(
        summary
            .sessions
            .iter()
            .rev()
            .map(|s| {
                json!({
                    "workoutId": s.activity_id, "title": s.title, "performedAt": s.performed_at,
                    "setCount": s.set_count, "volumeKg": kilograms(s.volume_kg),
                    "heaviestWeightKg": s.heaviest_weight_kg.map(kilograms),
                    "estimatedOneRepMaxKg": s.estimated_one_rep_max_kg.map(kilograms),
                })
            })
            .collect(),
    );
    Json(item)
}

pub(crate) async fn history(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let name = param(&params, "name").unwrap_or_default();
    if js_trim(name).is_empty() || name.contains('\0') || name.encode_utf16().count() > 200 {
        return Ok(invalid(vec![
            json!({"path":"name","message":"name must be 1 to 200 characters"}),
        ]));
    }
    let sets = strength_sets(&pool, &user.id, Some(name), None)
        .await
        .map_err(ApiError::mobile)?;
    if sets.is_empty() {
        return Ok(not_found(MISSING));
    }
    Ok(with_history(json!({"name":name}), &sets).into_response())
}

pub(crate) async fn detail(
    native: Option<Extension<crate::exercise_reads::NativeFitness>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Response, ApiError> {
    let Some(id) = parse_uuid(&raw) else {
        return Ok(not_found(MISSING));
    };
    if crate::exercise_reads::defer_link(&pool, &user.id, native.as_ref()).await? {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let row = sqlx::query_as::<_, (String, Value)>(
        "SELECT name, jsonb_build_object(
            'id', id, 'name', name, 'source', source, 'trackingType', tracking_type,
            'equipment', equipment, 'primaryMuscles', primary_muscles, 'secondaryMuscles', secondary_muscles,
            'instructions', instructions, 'archived', deleted_at IS NOT NULL)
         FROM exercises WHERE id = $1 AND (user_id IS NULL OR user_id = $2)"
    )
    .bind(id)
    .bind(&user.id)
    .persistent(*crate::database::PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(ApiError::mobile)?;
    let Some((name, item)) = row else {
        return Ok(not_found(MISSING));
    };
    let sets = strength_sets(&pool, &user.id, Some(&name), Some(id))
        .await
        .map_err(ApiError::mobile)?;
    Ok(with_history(item, &sets).into_response())
}

fn web_error(form: &[&str], fields: Value) -> Response {
    let body = json!({
        "error": "Invalid request payload",
        "details": {"formErrors": form, "fieldErrors": fields}
    });
    (StatusCode::BAD_REQUEST, Json(body)).into_response()
}

pub(crate) async fn web_list<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let failed = |err| ApiError::database(err, "Failed to list exercises");
    if !DIRECT && needs_linking(&pool, &user.id).await.map_err(failed)? {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let text = param(&params, "q").unwrap_or_default().replace('\0', "");
    let q = js_trim(&text);
    if q.encode_utf16().count() > 120 {
        return Ok(web_error(&[LONG], json!({})));
    }
    let needle = q.to_lowercase();
    let sets = strength_sets(&pool, &user.id, None, None)
        .await
        .map_err(failed)?;
    let mut groups = std::collections::HashMap::<String, Vec<LoggedSet>>::new();
    for set in sets {
        if !set.exercise_name.is_empty() && set.exercise_name.to_lowercase().contains(&needle) {
            groups
                .entry(set.exercise_name.clone())
                .or_default()
                .push(set);
        }
    }
    let mut items = Vec::new();
    for (name, group) in groups {
        let summary = summarize(&group);
        let last = summary
            .sessions
            .last()
            .expect("nonempty group")
            .performed_at
            .to_owned();
        let volumes: Vec<_> = summary
            .sessions
            .iter()
            .skip(summary.sessions.len().saturating_sub(12))
            .map(|s| json!({"performedAt":s.performed_at,"volumeKg":s.volume_kg}))
            .collect();
        let item = json!({
            "name": name,
            "estimatedOneRepMaxKg": summary.estimated.map(|r|r.value_kg),
            "heaviestWeightKg": summary.heaviest.map(|r|r.value_kg),
            "bestSetVolumeKg": summary.best_volume.map(|r|r.value_kg),
            "lastPerformedAt":last,"recentVolumes":volumes
        });
        items.push((last, name.to_ascii_lowercase(), item));
    }
    items.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    // Bun's localeCompare tie-breaker has locale-specific punctuation,
    // accent and case rules. Defer those ties rather than misorder them.
    let simple = |name: &str| name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b' ');
    if !DIRECT
        && items.windows(2).any(|pair| {
            let [a, b] = pair else { unreachable!() };
            a.0 == b.0 && (!simple(&a.1) || !simple(&b.1) || a.1 == b.1)
        })
    {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let exercises: Vec<_> = items.into_iter().map(|(_, _, item)| item).collect();
    Ok(Json(json!({"exercises":exercises})).into_response())
}

#[derive(Default)]
struct Position {
    used: Option<String>,
    name: Option<String>,
    id: Option<Uuid>,
}

fn cursor(used: Option<&str>, name: &str, id: &str) -> String {
    URL_SAFE_NO_PAD.encode(json!(["exercises", used, name, id]).to_string())
}

fn decode(raw: &str) -> Option<Position> {
    let bytes = URL_SAFE_NO_PAD.decode(raw).ok()?;
    let (list, used, name, id): (String, Option<String>, String, String) =
        serde_json::from_slice(&bytes).ok()?;
    if list != "exercises"
        || used.as_deref().is_some_and(|s| !is_timestamp(s))
        || name.contains('\0')
        || cursor(used.as_deref(), &name, &id) != raw
    {
        return None;
    }
    Some(Position {
        used,
        name: Some(name),
        id: Some(parse_uuid(&id)?),
    })
}

#[derive(FromRow)]
struct Entry {
    id: Uuid,
    name: String,
    used: Option<String>,
    item: Value,
}

struct Search<'a> {
    text: &'a str,
    muscle: Option<&'a str>,
    equipment: Option<&'a str>,
    after: Position,
    limit: i64,
    offset: i64,
}

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}')
        .filter(|word| !word.is_empty())
        .map(|word| {
            format!(
                "%{}%",
                word.replace('\\', "\\\\")
                    .replace('%', "\\%")
                    .replace('_', "\\_")
            )
        })
        .collect()
}

async fn search(
    pool: &PgPool,
    user: &str,
    query: Search<'_>,
    web: bool,
) -> Result<(i64, Vec<Entry>), sqlx::Error> {
    // Use the same database collation for both sides of the cursor comparison.
    // The count must be available even when the web offset skips the entire page.
    let patterns = words(query.text);
    const FILTER: &str = r#" FROM exercises e
        WHERE e.deleted_at IS NULL AND (e.user_id = $1 OR (
            e.user_id IS NULL AND e.source = 'catalog' AND NOT EXISTS (
                SELECT 1 FROM exercises mine WHERE mine.user_id = $1
                AND mine.deleted_at IS NULL AND mine.canonical_exercise_id = e.id
            )))
          AND ($2::text IS NULL OR $2 = ANY(e.primary_muscles) OR $2 = ANY(e.secondary_muscles))
          AND ($3::text IS NULL OR $3 = e.equipment)
          AND NOT EXISTS (
             SELECT 1 FROM unnest($4::text[]) word
              WHERE e.name NOT ILIKE word
                AND NOT EXISTS (SELECT 1 FROM unnest(e.aliases) alias WHERE alias ILIKE word)
          )"#;
    let total = if web {
        sqlx::query_scalar(&format!("SELECT count(*) {FILTER}"))
            .bind(user)
            .bind(query.muscle)
            .bind(query.equipment)
            .bind(&patterns)
            .persistent(*crate::database::PREPARE)
            .fetch_one(pool)
            .await?
    } else {
        0
    };
    let statement = format!(
        r#"
        WITH visible AS (SELECT e.id,e.name,e.source,e.tracking_type,e.equipment,
                           e.primary_muscles,e.secondary_muscles,e.instructions {FILTER})
        SELECT e.id,e.name,to_char(last_used,'YYYY-MM-DD HH24:MI:SS.US') AS used,
            jsonb_build_object(
                'id',e.id,'name',e.name,'source',e.source,'trackingType',e.tracking_type,
                'equipment',e.equipment,'primaryMuscles',e.primary_muscles,'secondaryMuscles',e.secondary_muscles
            ) || CASE WHEN $5 THEN jsonb_build_object(
                'instructions',e.instructions,'lastUsedAt',to_char(last_used,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'))
            ELSE jsonb_build_object('lastPerformedAt',to_char(last_used,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"')) END AS item
        FROM visible e
        LEFT JOIN LATERAL (
            SELECT max(a.start_time) AS last_used FROM activity_sets s JOIN activities a ON a.id=s.activity_id
            WHERE a.user_id=$1 AND a.deleted_at IS NULL AND s.exercise_id=e.id
        ) recent ON true
        WHERE $6::uuid IS NULL OR (
            ($7::text IS NOT NULL AND (last_used IS NULL OR last_used < $7::text::timestamp))
            OR (last_used IS NOT DISTINCT FROM $7::text::timestamp AND (e.name,e.id) > ($8::text,$6))
        )
        ORDER BY last_used DESC NULLS LAST,e.name,e.id LIMIT $9 OFFSET $10"#
    );
    let rows = sqlx::query_as::<_, Entry>(&statement)
        .bind(user)
        .bind(query.muscle)
        .bind(query.equipment)
        .bind(&patterns)
        .bind(web)
        .bind(query.after.id)
        .bind(query.after.used)
        .bind(query.after.name)
        .bind(query.limit)
        .bind(query.offset)
        .persistent(*crate::database::PREPARE)
        .fetch_all(pool)
        .await?;
    Ok((total, rows))
}

pub(crate) async fn web_search<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let text = param(&params, "q").unwrap_or_default().replace('\0', "");
    let text = js_trim(&text);
    let muscle = param(&params, "muscle").filter(|s| !s.is_empty());
    let equipment = param(&params, "equipment").filter(|s| !s.is_empty());
    let mut errors = json!({});
    if text.encode_utf16().count() > 120 {
        errors["text"] = json!([LONG]);
    }
    if muscle.is_some_and(|s| !MUSCLES.contains(&s)) {
        errors["muscle"] = json!(["Invalid muscle"]);
    }
    if equipment.is_some_and(|s| !EQUIPMENT.contains(&s)) {
        errors["equipment"] = json!(["Invalid equipment"]);
    }
    if errors != json!({}) {
        return Ok(web_error(&[], errors));
    }
    let failed = |err| ApiError::database(err, "Failed to search exercises");
    if !DIRECT && needs_linking(&pool, &user.id).await.map_err(failed)? {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let query = Search {
        text,
        muscle,
        equipment,
        after: Position::default(),
        limit: page_value(&params, "limit", 40, 100),
        offset: page_value(&params, "offset", 0, 10_000),
    };
    let (total, rows) = search(&pool, &user.id, query, true).await.map_err(failed)?;
    let exercises: Vec<_> = rows.into_iter().map(|row| row.item).collect();
    Ok((
        [(
            axum::http::header::CONTENT_TYPE,
            "application/json;charset=utf-8",
        )],
        Json(json!({"total":total,"exercises":exercises})),
    )
        .into_response())
}

pub(crate) async fn mobile_list(
    native: Option<Extension<crate::exercise_reads::NativeFitness>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Query(params): Query<Params>,
) -> Result<Response, ApiError> {
    let mut issues = Vec::new();
    let raw = param(&params, "limit").unwrap_or("20");
    let limit = raw.parse::<usize>().ok().filter(|n| {
        raw.len() <= 3 && raw.bytes().all(|b| b.is_ascii_digit()) && (1..=100).contains(n)
    });
    if limit.is_none() {
        issues.push(json!({"path": "limit", "message": "limit must be from 1 to 100"}));
    }
    let raw = param(&params, "cursor");
    let after = raw.and_then(decode);
    if raw.is_some() && after.is_none() {
        issues
            .push(json!({"path":"cursor","message":"cursor must be a nextCursor from this list"}));
    }
    let text = js_trim(param(&params, "q").unwrap_or_default());
    if text.encode_utf16().count() > 120 || text.contains('\0') {
        issues.push(json!({"path":"q","message":"q must be at most 120 characters"}));
    }
    let muscle = param(&params, "muscle");
    let equipment = param(&params, "equipment");
    for (key, value, choices) in [
        ("muscle", muscle, MUSCLES),
        ("equipment", equipment, EQUIPMENT),
    ] {
        if value.is_some_and(|v| !choices.contains(&v)) {
            issues.push(json!({"path":key,"message":format!("{key} must be one of {}", choices.join(", "))}));
        }
    }
    let Some(limit) = limit.filter(|_| issues.is_empty()) else {
        return Ok(invalid(issues));
    };
    if crate::exercise_reads::defer_link(&pool, &user.id, native.as_ref()).await? {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let query = Search {
        text,
        muscle,
        equipment,
        after: after.unwrap_or_default(),
        limit: limit as i64 + 1,
        offset: 0,
    };
    let (_, mut rows) = search(&pool, &user.id, query, false)
        .await
        .map_err(ApiError::mobile)?;
    let next_cursor = (rows.len() > limit).then(|| {
        let last = &rows[limit - 1];
        cursor(last.used.as_deref(), &last.name, &last.id.to_string())
    });
    rows.truncate(limit);
    let items: Vec<_> = rows.into_iter().map(|row| row.item).collect();
    Ok(Json(json!({"items":items,"nextCursor":next_cursor})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_escape_patterns_after_js_whitespace_split() {
        assert_eq!(words(" a\u{feff}b  %_\\ "), ["%a%", "%b%", r"%\%\_\\%"]);
    }

    #[test]
    fn cursor_preserves_null_and_microseconds() {
        let id = "AA123456-1234-4234-8234-123456789ABC";
        for used in [None, Some("2026-12-04 12:34:56.987654")] {
            let raw = cursor(used, "Test", id);
            let after = decode(&raw).unwrap();
            assert_eq!(after.used.as_deref(), used);
            assert_eq!(after.id, parse_uuid(id));
            assert!(decode(&(raw + "=")).is_none());
        }
        assert!(decode(&cursor(Some("invalid"), "Test", id)).is_none());
        assert!(decode(&cursor(None, "Test\0", id)).is_none());
    }
}
