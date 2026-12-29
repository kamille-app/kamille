//! Live reads never start, reconcile, save or finish a workout. Older documents
//! needing Bun's recovery logic return a private 204 so the gateway reads locally.
use std::collections::{HashMap, HashSet};

use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    ApiError, User, fitness::PERCENT, fitness_details::set_kind, nutrition::js_trim, parse_uuid,
};

pub fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/fitness/live", get(current::<false>))
        .route("/api/fitness/live/{id}", get(detail::<false>))
        .route("/api/v1/fitness/live-workout", get(mobile))
}

#[derive(Deserialize, FromRow)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Workout {
    id: Uuid,
    activity_id: Uuid,
    routine_id: Option<Uuid>,
    version: i32,
    title: String,
    notes: Option<String>,
    started_at: String,
    document: Value,
}

#[derive(Default, Deserialize, Serialize, FromRow, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Amounts {
    weight_kg: Option<String>,
    reps: Option<i32>,
    duration_sec: Option<i32>,
    distance_m: Option<i32>,
}

impl Amounts {
    fn weight(&self) -> Option<f64> {
        self.weight_kg
            .as_ref()?
            .parse()
            .ok()
            .filter(|v: &f64| v.is_finite())
    }

    fn normalize(&mut self) -> Option<()> {
        if let Some(raw) = &self.weight_kg {
            if raw.is_empty() {
                self.weight_kg = None;
            } else {
                let (whole, fraction) = raw.split_once('.').unwrap_or((raw, "0"));
                if whole.is_empty()
                    || !(1..=2).contains(&fraction.len())
                    || !whole
                        .bytes()
                        .chain(fraction.bytes())
                        .all(|c| c.is_ascii_digit())
                {
                    return None;
                }
                let weight = self.weight()?;
                if weight > 1000.0 {
                    return None;
                }
                self.weight_kg = Some(format!("{weight:.2}"));
            }
        }
        ((0..=1000).contains(&self.reps.unwrap_or(0))
            && (0..=86400).contains(&self.duration_sec.unwrap_or(0))
            && (0..=200000).contains(&self.distance_m.unwrap_or(0)))
        .then_some(())
    }

    fn mobile(&self) -> Value {
        json!({"weightKg": self.weight(), "reps": self.reps,
               "durationSeconds": self.duration_sec, "distanceMeters": self.distance_m})
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Set {
    key: String,
    set_type: Option<String>,
    #[serde(flatten)]
    amounts: Amounts,
    #[serde(default)]
    completed: bool,
    completed_at: Option<String>,
    #[serde(default)]
    plan: Amounts,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Exercise {
    key: String,
    exercise_id: String,
    name: String,
    tracking_type: String,
    rest_seconds: Option<i32>,
    sets: Vec<Set>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Rest {
    ends_at: String,
    duration_sec: i32,
    exercise_key: Option<String>,
    started_at: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Document {
    exercises: Vec<Exercise>,
    rest: Option<Rest>,
    notice: Option<String>,
    default_rest_sec: Option<i32>,
}

pub(crate) fn exercise_id(raw: &str) -> Option<Uuid> {
    parse_uuid(raw).filter(|id| !id.is_nil() && !id.is_max())
}

fn key(value: &mut String) -> Option<()> {
    if !(1..=80).contains(&value.encode_utf16().count()) || value == "__proto__" {
        return None;
    }
    // A UUID key is case-insensitive even for older UUID versions.
    if value.len() == 36 && Uuid::parse_str(value).is_ok() {
        value.make_ascii_lowercase();
    }
    Some(())
}

fn instant(value: &str) -> Option<String> {
    let time = DateTime::parse_from_rfc3339(value).ok()?;
    if time.timestamp_subsec_nanos() >= 1_000_000_000 {
        return None;
    }
    Some(
        time.with_timezone(&Utc)
            .to_rfc3339_opts(SecondsFormat::Millis, true),
    )
}

fn optional_instant(value: Option<String>) -> Option<Option<String>> {
    match value.as_deref() {
        None | Some("") => Some(None),
        Some(s) => instant(s).map(Some),
    }
}

// Accept the canonical stored shape and known older optional fields. Build a
// fresh typed document so unknown fields never escape. Repeated keys after
// normalization need the historical joinByKey / inParts merge in Bun.
fn document(raw: Value) -> Option<Document> {
    let mut doc: Document = serde_json::from_value(raw).ok()?;
    if doc.exercises.len() > 40
        || doc.exercises.iter().map(|e| e.sets.len()).sum::<usize>() > 200
        || doc
            .default_rest_sec
            .is_some_and(|n| !(15..=900).contains(&n))
    {
        return None;
    }
    if let Some(notice) = doc.notice.take().filter(|s| !s.is_empty()) {
        let text = js_trim(&notice);
        if text.encode_utf16().count() > 240 {
            return None;
        }
        doc.notice = Some(text.to_owned());
    }
    if let Some(rest) = &mut doc.rest {
        if !(0..=86400).contains(&rest.duration_sec) {
            return None;
        }
        rest.ends_at = instant(&rest.ends_at)?;
        rest.started_at = optional_instant(rest.started_at.take())?;
        rest.exercise_key = rest.exercise_key.take().filter(|s| !s.is_empty());
        if let Some(k) = &mut rest.exercise_key {
            key(k)?;
        }
    }
    let mut exercises = HashSet::new();
    for exercise in &mut doc.exercises {
        exercise_id(&exercise.exercise_id)?;
        key(&mut exercise.key)?;
        exercise.name = js_trim(&exercise.name).to_owned();
        if !exercises.insert(&exercise.key)
            || !(1..=160).contains(&exercise.name.encode_utf16().count())
            || !matches!(
                exercise.tracking_type.as_str(),
                "weight_reps"
                    | "reps_only"
                    | "bodyweight_reps"
                    | "bodyweight_assisted_reps"
                    | "duration"
                    | "weight_duration"
                    | "distance_duration"
                    | "short_distance_weight"
            )
            || !(0..=86400).contains(&exercise.rest_seconds.unwrap_or(0))
            || exercise.sets.len() > 30
        {
            return None;
        }
        let mut keys = HashSet::new();
        for set in &mut exercise.sets {
            key(&mut set.key)?;
            set.set_type = set.set_type.take().filter(|s| !s.is_empty());
            if !keys.insert(&set.key)
                || !matches!(
                    set.set_type.as_deref(),
                    None | Some("warmup" | "normal" | "dropset" | "failure")
                )
            {
                return None;
            }
            set.completed_at = if set.completed {
                optional_instant(set.completed_at.take())?
            } else {
                None
            };
            set.amounts.normalize()?;
            set.plan.normalize()?;
        }
    }
    Some(doc)
}

#[derive(Deserialize, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct Logged {
    #[serde(skip_serializing)]
    exercise_id: String,
    #[serde(skip_serializing)]
    latest: bool,
    set_type: Option<String>,
    #[sqlx(flatten)]
    #[serde(flatten)]
    amounts: Amounts,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Best {
    estimated_one_rep_max_kg: Option<f64>,
    heaviest_weight_kg: Option<f64>,
}

#[derive(Default)]
struct History {
    previous: Vec<Logged>,
    best: Best,
}

impl History {
    fn add(&mut self, set: Logged) {
        if set.set_type.as_deref() != Some("warmup")
            && let Some(weight) = set.amounts.weight().filter(|w| *w > 0.0)
        {
            let best = &mut self.best;
            best.heaviest_weight_kg = Some(weight.max(best.heaviest_weight_kg.unwrap_or(0.0)));
            if let Some(reps) = set.amounts.reps.filter(|n| *n > 0) {
                let percent = PERCENT[(reps as usize).min(PERCENT.len()) - 1];
                let estimate = weight * 100.0 / f64::from(percent);
                best.estimated_one_rep_max_kg =
                    Some(estimate.max(best.estimated_one_rep_max_kg.unwrap_or(0.0)));
            }
        }
        if set.latest {
            self.previous.push(set);
        }
    }
}

async fn history(
    pool: &PgPool,
    user: &str,
    doc: &Document,
) -> Result<HashMap<String, History>, sqlx::Error> {
    let mut map = HashMap::<String, History>::new();
    let ids: Vec<_> = doc
        .exercises
        .iter()
        .filter_map(|e| exercise_id(&e.exercise_id))
        .collect();
    if ids.is_empty() {
        return Ok(map);
    }
    // Previous sets come from one workout per exercise. Records look at all
    // active history, including sets without a start time or a sport filter.
    let sets = sqlx::query_as::<_, Logged>(
        "SELECT s.exercise_id::text AS exercise_id, s.set_type, s.weight_kg::text AS weight_kg,
                s.reps, s.duration_sec, s.distance_m,
                a.id = first_value(a.id) OVER (PARTITION BY s.exercise_id
                   ORDER BY a.start_time DESC NULLS LAST, a.created_at DESC) AS latest
           FROM activity_sets s JOIN activities a ON a.id = s.activity_id
          WHERE a.user_id = $1 AND a.status = 'active' AND a.deleted_at IS NULL
            AND s.exercise_id = ANY($2::uuid[])
          ORDER BY s.exercise_id, s.order_index",
    )
    .bind(user)
    .bind(ids)
    .persistent(*crate::database::PREPARE)
    .fetch_all(pool)
    .await?;
    for set in sets {
        map.entry(set.exercise_id.clone()).or_default().add(set);
    }
    Ok(map)
}

#[derive(FromRow)]
struct RoutineItem {
    exercise_id: String,
    notes: Option<String>,
    superset_id: Option<i32>,
    #[sqlx(json)]
    sets: Vec<Target>,
}

#[derive(Deserialize)]
struct Target {
    #[serde(flatten)]
    amounts: Amounts,
    min: Option<i32>,
    max: Option<i32>,
}

async fn routine_items(
    pool: &PgPool,
    user: &str,
    id: Uuid,
) -> Result<Vec<RoutineItem>, sqlx::Error> {
    sqlx::query_as::<_, RoutineItem>(
        "SELECT e.id::text AS exercise_id, i.notes, i.superset_id,
                coalesce((
                   SELECT jsonb_agg(jsonb_build_object(
                       'weightKg', s.weight_kg::text, 'reps', coalesce(s.reps, s.rep_range_start),
                       'durationSec', s.duration_sec, 'distanceM', s.distance_m,
                       'min', s.rep_range_start, 'max', s.rep_range_end
                   ) ORDER BY s.order_index)
                   FROM fitness_routine_sets s WHERE s.item_id = i.id
                ), '[]'::jsonb) AS sets
           FROM fitness_routines r
           JOIN fitness_routine_items i ON i.routine_id = r.id
           JOIN exercises e ON e.id = i.exercise_id AND (e.user_id IS NULL OR e.user_id = r.user_id)
          WHERE r.id = $1 AND r.user_id = $2 AND r.deleted_at IS NULL
          ORDER BY i.day_index, i.order_index",
    )
    .bind(id)
    .bind(user)
    .persistent(*crate::database::PREPARE)
    .fetch_all(pool)
    .await
}

// Each repeated exercise or plan can match just once, in its routine order.
fn take_match<T>(items: &mut Vec<T>, matches: impl Fn(&T) -> bool) -> Option<T> {
    let index = items.iter().position(matches)?;
    Some(items.remove(index))
}

fn mobile_exercise(exercise: &Exercise, history: &History, plans: &mut Vec<RoutineItem>) -> Value {
    let mut plan = take_match(plans, |item| item.exercise_id == exercise.exercise_id);
    let sets: Vec<_> = exercise
        .sets
        .iter()
        .map(|set| {
            let range = plan
                .as_mut()
                .and_then(|item| take_match(&mut item.sets, |target| target.amounts == set.plan))
                .and_then(|target| Some(json!({"min":target.min?, "max":target.max?})));
            let mut planned = set.plan.mobile();
            planned["repRange"] = json!(range);
            let mut data = set.amounts.mobile();
            data["key"] = json!(set.key);
            data["kind"] = json!(set_kind(set.set_type.as_deref()));
            data["completed"] = json!(set.completed);
            data["completedAt"] = json!(set.completed_at);
            data["planned"] = planned;
            data
        })
        .collect();
    let previous: Vec<_> = history
        .previous
        .iter()
        .map(|set| {
            let mut data = set.amounts.mobile();
            data["kind"] = json!(set_kind(set.set_type.as_deref()));
            data
        })
        .collect();
    let kg = |value: f64| (value * 100.0).round() / 100.0;
    json!({
        "key": exercise.key, "exerciseId": exercise.exercise_id, "name": exercise.name,
        "trackingType": exercise.tracking_type, "restSeconds": exercise.rest_seconds,
        "notes": plan.as_ref().and_then(|p| p.notes.as_ref()),
        "supersetGroup": plan.as_ref().and_then(|p| p.superset_id),
        "sets": sets, "previousSets": previous,
        "best": {
            "estimatedOneRepMaxKg": history.best.estimated_one_rep_max_kg.map(kg),
            "heaviestWeightKg": history.best.heaviest_weight_kg.map(kg)
        }
    })
}

fn web(status: StatusCode, body: Value) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, "application/json;charset=utf-8")],
        Json(body),
    )
        .into_response()
}

#[derive(Clone, Copy)]
enum Request {
    Current,
    Detail(Uuid),
    Mobile,
}

impl Request {
    fn missing(self) -> Response {
        match self {
            Self::Mobile => Json(json!({"workout": null})).into_response(),
            Self::Current => web(StatusCode::NOT_FOUND, json!({"error":"Workout not found"})),
            Self::Detail(_) => missing_detail(),
        }
    }
}

fn missing_detail() -> Response {
    web(
        StatusCode::NOT_FOUND,
        json!({"error":"Workout not found","code":"invalid"}),
    )
}

async fn read<const DIRECT: bool>(
    pool: &PgPool,
    user: &str,
    request: Request,
) -> Result<Response, ApiError> {
    let failed = |error| match request {
        Request::Mobile => ApiError::mobile(error),
        _ => ApiError::database(error, "Failed to load live workout"),
    };
    let id = if let Request::Detail(id) = request {
        Some(id)
    } else {
        None
    };
    let row = sqlx::query_as::<_, Workout>(
        r#"SELECT w.id, w.activity_id, w.version, w.title, w.notes, w.document, r.id AS routine_id,
                  to_char(w.started_at, 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') AS started_at
             FROM fitness_live_workouts w
             LEFT JOIN fitness_routines r ON r.id = w.routine_id AND r.user_id = w.user_id
            WHERE w.user_id = $1 AND ($2::uuid IS NULL OR w.id = $2)"#,
    )
    .bind(user)
    .bind(id)
    .persistent(*crate::database::PREPARE)
    .fetch_optional(pool)
    .await
    .map_err(failed)?;
    let Some(mut row) = row else {
        return Ok(request.missing());
    };
    // Saved notes are capped at write time. Legacy longer notes need the
    // grapheme-aware Intl.Segmenter used by cutText in Bun.
    if row
        .notes
        .as_ref()
        .is_some_and(|s| s.encode_utf16().count() > 4000)
    {
        if !DIRECT {
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        if let Some(notes) = &mut row.notes {
            let mut len = 0;
            notes.retain(|ch| {
                len += ch.len_utf16();
                len <= 4000
            });
        }
    }
    let Some(doc) = document(std::mem::take(&mut row.document)) else {
        if DIRECT && matches!(request, Request::Mobile) {
            return Ok((
                StatusCode::CONFLICT,
                Json(json!({"error":{"code":"conflict","message":"Could not load this workout."}})),
            )
                .into_response());
        }
        if DIRECT {
            return Err(ApiError::Web(
                StatusCode::CONFLICT,
                "Could not load this workout",
            ));
        }
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let history = history(pool, user, &doc).await.map_err(failed)?;
    let empty = History::default();
    let lookup = |exercise: &Exercise| history.get(&exercise.exercise_id).unwrap_or(&empty);
    if matches!(request, Request::Mobile) {
        let mut plans = match row.routine_id {
            Some(id) => routine_items(pool, user, id).await.map_err(failed)?,
            None => Vec::new(),
        };
        let exercises: Vec<_> = doc
            .exercises
            .iter()
            .map(|exercise| mobile_exercise(exercise, lookup(exercise), &mut plans))
            .collect();
        let rest = doc.rest.map(|rest| {
            json!({
                "startedAt":rest.started_at,"endsAt":rest.ends_at,
                "durationSeconds":rest.duration_sec,"exerciseKey":rest.exercise_key
            })
        });
        return Ok(Json(json!({"workout":{
            "id":row.id, "version":row.version, "workoutId":row.activity_id,
            "routineId":row.routine_id, "startedAt":row.started_at,
            "title":row.title, "notes":row.notes, "defaultRestSeconds":doc.default_rest_sec,
            "rest":rest, "notice":doc.notice, "exercises":exercises
        }}))
        .into_response());
    }

    Ok(web(StatusCode::OK, web_view(row, doc, history)))
}

// The writer has execute-only access. Its procedure returns just the locked
// snapshot and that owner's history, for the same view as the read route.
pub(crate) enum SavedView {
    Ready(Value),
    Legacy,
}

pub(crate) fn saved_view(row: Value, sets: Value) -> Option<SavedView> {
    let mut row: Workout = serde_json::from_value(row).ok()?;
    let mut history = HashMap::<String, History>::new();
    for set in serde_json::from_value::<Vec<Logged>>(sets).ok()? {
        history.entry(set.exercise_id.clone()).or_default().add(set);
    }
    if row
        .notes
        .as_ref()
        .is_some_and(|s| s.encode_utf16().count() > 4000)
        || !(1..=200).contains(&row.title.encode_utf16().count())
    {
        return Some(SavedView::Legacy);
    }
    let Some(doc) = document(std::mem::take(&mut row.document)) else {
        return Some(SavedView::Legacy);
    };
    Some(SavedView::Ready(web_view(row, doc, history)))
}

#[cfg(feature = "native-auth")]
pub(crate) fn web_document(raw: Value) -> Option<Value> {
    document(raw).map(|d| json!(d))
}

pub(crate) fn canonical_document(raw: &Value) -> bool {
    document(raw.clone()).is_some_and(|doc| json!(doc) == *raw)
}

fn web_view(row: Workout, doc: Document, history: HashMap<String, History>) -> Value {
    let empty = History::default();
    let mut previous = HashMap::new();
    let mut bests = HashMap::new();
    for exercise in &doc.exercises {
        let records = history.get(&exercise.exercise_id).unwrap_or(&empty);
        previous.insert(&exercise.key, &records.previous);
        bests.insert(&exercise.key, &records.best);
    }
    json!({
        "id":row.id, "activityId":row.activity_id, "version":row.version,
        "title":row.title, "notes":row.notes, "startedAt":row.started_at,
        "routineId":row.routine_id, "document":doc, "previous":previous, "bests":bests
    })
}

pub(crate) async fn current<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    read::<DIRECT>(&pool, &user.id, Request::Current).await
}

pub(crate) async fn detail<const DIRECT: bool>(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Result<Response, ApiError> {
    let Some(id) = exercise_id(&raw) else {
        return Ok(missing_detail());
    };
    read::<DIRECT>(&pool, &user.id, Request::Detail(id)).await
}

pub(crate) async fn mobile(
    native: Option<Extension<crate::exercise_reads::NativeFitness>>,
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Response, ApiError> {
    if native.is_some() {
        return read::<true>(&pool, &user.id, Request::Mobile).await;
    }
    read::<false>(&pool, &user.id, Request::Mobile).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonicalize_stored_values_and_defer_legacy_merges() {
        let key = "b5e4f902-7c3d-4d8e-8f10-2b3c4d5e6f70";
        let exercise = json!({
            "key":key, "exerciseId":key, "name":"  Press ", "trackingType":"weight_reps",
            "sets":[{"key":"a","weightKg":"25.5","completedAt":"discard"}]
        });
        let doc = document(json!({"exercises":[exercise]})).unwrap();
        let set = &doc.exercises[0].sets[0];
        assert_eq!(set.amounts.weight_kg.as_deref(), Some("25.50"));
        assert_eq!(doc.exercises[0].name, "Press");
        assert!(set.completed_at.is_none());
        let mut duplicate = exercise.clone();
        duplicate["key"] = json!(key.to_uppercase());
        assert!(document(json!({"exercises":[exercise, duplicate]})).is_none());
        assert!(document(json!({"exercises":[], "defaultRestSec":1})).is_none());
        assert!(
            document(json!({"exercises":[], "rest":{"endsAt":"tomorrow", "durationSec":60}}))
                .is_none()
        );
    }

    #[test]
    fn history_uses_older_records_but_only_the_latest_sets() {
        let logged = |latest: bool, weight: &str, reps: i32, kind: &str| Logged {
            exercise_id: "press".to_owned(),
            latest,
            set_type: Some(kind.to_owned()),
            amounts: Amounts {
                weight_kg: Some(weight.to_owned()),
                reps: Some(reps),
                ..Default::default()
            },
        };
        let mut history = History::default();
        history.add(logged(false, "80.00", 1, "normal"));
        history.add(logged(true, "99.00", 1, "warmup"));
        history.add(logged(true, "50.00", 32, "dropset"));
        assert_eq!(history.previous.len(), 2);
        assert_eq!(history.best.heaviest_weight_kg, Some(80.0));
        assert_eq!(history.best.estimated_one_rep_max_kg, Some(100.0));
        assert_eq!(
            json!(history.previous[0]),
            json!({
                "weightKg":"99.00", "reps":1, "durationSec":null,
                "distanceM":null, "setType":"warmup"
            })
        );
    }

    #[test]
    fn repeated_targets_pair_once_in_order_and_mobile_amounts_are_numbers() {
        let id = "b5e4f902-7c3d-4d8e-8f10-2b3c4d5e6f70";
        let doc = document(json!({"exercises":[{
            "key":"press", "exerciseId":id, "name":"Press", "trackingType":"weight_reps",
            "sets":(["a","b","c"].map(|key| json!({"key":key,"plan":{"weightKg":"20","reps":5}})))
        }]}))
        .unwrap();
        let mut items = vec![RoutineItem {
            exercise_id: id.into(),
            notes: Some("Stand".into()),
            superset_id: Some(2),
            sets: serde_json::from_value(json!([
                {"weightKg":"20.00","reps":5,"min":5,"max":8},
                {"weightKg":"20.00","reps":5,"min":5,"max":12}
            ]))
            .unwrap(),
        }];
        let exercise = &doc.exercises[0];
        let history = History::default();
        let first = mobile_exercise(exercise, &history, &mut items);
        assert_eq!(first["sets"][0]["planned"]["weightKg"], 20.0);
        assert_eq!(first["sets"][0]["planned"]["repRange"]["max"], 8);
        assert_eq!(first["sets"][1]["planned"]["repRange"]["max"], 12);
        assert!(first["sets"][2]["planned"]["repRange"].is_null());
        assert_eq!(first["notes"], "Stand");
        assert!(mobile_exercise(exercise, &history, &mut items)["notes"].is_null());
    }
}
