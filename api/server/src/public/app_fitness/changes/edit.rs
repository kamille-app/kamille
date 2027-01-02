//! Compare against the locked original, including values that cannot be
//! re-entered on today's form. Never replace untouched sets with a projection.
use super::*;
use crate::database::PREPARE;
use sqlx::PgConnection;

fn bad() -> Response {
    invalid(true, "", "Invalid workout data")
}

fn amounts(list: &Value) -> Option<Value> {
    let mut out = Vec::new();
    for ex in list.as_array()? {
        for set in ex["sets"].as_array()? {
            out.push(json!([
                ex.get("exerciseId")?,
                set.get("kind")?,
                set.get("weightKg")?,
                set.get("reps")?,
                set.get("durationSeconds")?,
                set.get("distanceMeters")?
            ]));
        }
    }
    Some(Value::Array(out))
}

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same(x, y))
        }
        _ => a == b,
    }
}

/// The change, or what of it is refused: what stays as it was is not looked at.
pub(super) fn prepare(id: Uuid, fields: &Value, before: &Value) -> Result<Value, Value> {
    let mut input = fields.clone();
    let mut complete = true;
    let mut kept = Vec::new();
    let strength = input["sport"] == "strength";
    let switched = input["sport"] != before["sport"];
    for (key, placeholder) in [
        ("title", json!("Workout")),
        ("notes", Value::Null),
        ("startedAt", json!("1970-01-01T00:00:00.000Z")),
        ("durationSeconds", json!(1)),
        ("averageHeartRateBpm", Value::Null),
        ("distanceMeters", Value::Null),
        ("exercises", json!([])),
    ] {
        let sent = fields.get(key);
        let amounts = sent.filter(|_| key == "exercises").map(amounts);
        let (Some(raw), None | Some(Some(_))) = (sent, &amounts) else {
            complete = false;
            continue;
        };
        let value = amounts.flatten().unwrap_or_else(|| raw.clone());
        if switched
            && ((strength
                && matches!(key, "averageHeartRateBpm" | "distanceMeters")
                && !value.is_null())
                || (!strength && key == "exercises" && raw != &json!([])))
        {
            complete = false;
        } else if before.get(key).is_some_and(|old| same(&value, old)) {
            kept.push(key);
            input[key] = placeholder;
        } else if let ("title" | "notes", Some(text)) = (key, drafts::text(raw))
            && (key == "notes" || !text.is_null())
        {
            input[key] = text;
        }
    }
    let change = || {
        let (workout, extras) = drafts::workout(Edit, &input, &json!({"id":id}))?;
        let workout = workout.to_string();
        let (_, draft) = crate::workout_log::draft("update", Some(id), workout.as_bytes())?;
        Some(json!({"draft":draft,"kept":kept,"extras":extras}))
    };
    complete.then(change).flatten().ok_or(input)
}

impl Command<'_> {
    async fn edit_step(
        &self,
        db: &mut PgConnection,
        id: Uuid,
        payload: Option<Value>,
        fields: &Value,
    ) -> Result<Value, Response> {
        let reply: Value =
            sqlx::query_scalar("SELECT public.kamille_api_app_edit($1,$2,$3,$4,$5,$6)")
                .bind(&self.user.id)
                .bind(Uuid::new_v4())
                .bind(id)
                .bind(self.key)
                .bind(self.hash)
                .bind(payload)
                .persistent(*PREPARE)
                .fetch_one(db)
                .await
                .map_err(write_error)?;
        Err(match reply["code"].as_str() {
            None => return Ok(reply),
            Some("not_found") => Edit.missing(),
            Some("imported") => problem(
                StatusCode::FORBIDDEN,
                "forbidden",
                "Imported workouts can't be changed.",
            ),
            Some("hidden_by_admin") => problem(
                StatusCode::CONFLICT,
                "hidden_by_admin",
                "This workout cannot be shared.",
            ),
            Some("future") => invalid(true, "startedAt", "must not be in the future"),
            Some("exercises") => invalid(true, "exercises", "Add at least one exercise."),
            Some("invalid") => self.exercises_refused(fields, Some(id)).await,
            _ => bad(),
        })
    }
    pub(super) async fn edit(&self, fields: &Value, params: &Value) -> Result<Receipt, Response> {
        let id = params["id"]
            .as_str()
            .and_then(parse_uuid)
            .ok_or_else(|| Edit.missing())?;
        let mut tx = self.pool.begin().await.map_err(lost)?;
        let before = self.edit_step(&mut tx, id, None, fields).await?;
        let receipt = if before["replayed"] == true {
            before
        } else {
            // A start that stays as it was is not looked at again.
            let fields = if fields["startedAt"] == before["startedAt"] {
                fields
            } else {
                &refusal::dated(fields, refusal::clock(&mut *tx).await?)?
            };
            let d = prepare(id, fields, &before)
                .map_err(|sent| fields::refused(Edit, &sent, "Invalid workout data"))?;
            self.edit_step(&mut tx, id, Some(d), fields).await?
        };
        tx.commit().await.map_err(lost)?;
        Receipt::read(&receipt).ok_or_else(failed)
    }
}

impl Command<'_> {
    pub(super) async fn workout_action(
        &self,
        fields: &Value,
        params: &Value,
    ) -> Result<Receipt, Response> {
        let bad = || fields::refused(self.op, fields, "Invalid workout data");
        let path = || {
            params["id"]
                .as_str()
                .and_then(parse_uuid)
                .ok_or_else(|| self.op.missing())
        };
        let fresh = || drafts::new_id(fields).ok_or_else(bad);
        let (action, target, source, started) = match self.op {
            Delete => ("delete", path()?, None, None),
            Convert => ("convert", fresh()?, Some(path()?), None),
            Duplicate => ("duplicate", fresh()?, Some(path()?), None),
            Start => {
                let raw = fields["startedAt"]
                    .as_str()
                    .filter(|s| s.contains('T') && s.ends_with('Z'))
                    .ok_or_else(bad)?;
                let date = chrono::DateTime::parse_from_rfc3339(raw).map_err(|_| bad())?;
                let date =
                    refusal::past("startedAt", date.to_utc(), refusal::clock(self.pool).await?)?;
                let routine = match &fields["routineId"] {
                    Value::Null => None,
                    v => Some(v.as_str().and_then(parse_uuid).ok_or_else(bad)?),
                };
                (
                    "start",
                    fresh()?,
                    routine,
                    Some(
                        chrono::DateTime::from_timestamp_millis(date.timestamp_millis())
                            .ok_or_else(bad)?
                            .naive_utc(),
                    ),
                )
            }
            _ => return Err(failed()),
        };
        let mut tx = self.pool.begin().await.map_err(lost)?;
        let reply: Value = sqlx::query_scalar(
            "SELECT public.kamille_api_app_workout_action($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(&self.user.id)
        .bind(Uuid::new_v4())
        .bind(action)
        .bind(target)
        .bind(source)
        .bind(started)
        .bind(self.key)
        .bind(self.hash)
        .persistent(*PREPARE)
        .fetch_one(&mut *tx)
        .await
        .map_err(write_error)?;
        if let Some(code) = reply["code"].as_str() {
            return Err(match code {
                "not_found" | "workout_not_found" => self.op.missing(),
                "routine_not_found" => crate::not_found("Routine not found."),
                "already_in_progress" => problem(
                    StatusCode::CONFLICT,
                    code,
                    "Another workout is already in progress.",
                ),
                "id_taken" => problem(StatusCode::CONFLICT, code, "That id is already in use."),
                "imported" => problem(
                    StatusCode::FORBIDDEN,
                    "forbidden",
                    "Imported workouts can't be changed.",
                ),
                "time" => invalid(true, "startedAt", "must be within the last 48 hours"),
                "not_strength" => invalid(
                    true,
                    "workout",
                    "Only strength workouts can be saved as routines.",
                ),
                "too_large" if self.op == Start => problem(
                    StatusCode::CONFLICT,
                    "routine_over_limits",
                    "This routine is too long for a workout. It can have at most 40 exercises, 30 sets in each and 200 in all.",
                ),
                "too_large" => invalid(
                    true,
                    "exercises",
                    "Use at most 40 exercises and 30 sets on each.",
                ),
                _ => bad(),
            });
        }
        tx.commit().await.map_err(lost)?;
        Receipt::read(&reply).ok_or_else(failed)
    }
}

fn write_error(err: sqlx::Error) -> Response {
    match err.as_database_error().and_then(|e| e.code()).as_deref() {
        Some("K0002") => problem(
            StatusCode::CONFLICT,
            "idempotency_key_reused",
            "This Idempotency-Key belongs to another request.",
        ),
        Some("22023") => bad(),
        _ => crate::ApiError::mobile(err).into_response(),
    }
}
