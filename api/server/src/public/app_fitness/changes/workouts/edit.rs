//! Compare against the locked original, including values that cannot be
//! re-entered on today's form. Never replace untouched sets with a projection.
use super::*;
use crate::database::PREPARE;
use action::{bad, write_error};
use sqlx::PgConnection;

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
        let (workout, extras) = draft(&input, Some(id))?;
        let workout = workout.to_string();
        let (_, draft) = crate::workout_log::draft("update", Some(id), workout.as_bytes())?;
        Some(json!({"draft":draft,"kept":kept,"extras":extras}))
    };
    complete.then(change).flatten().ok_or(input)
}

async fn step<const BODY: bool>(
    asked: &Asked<true, BODY>,
    db: &mut PgConnection,
    id: Uuid,
    payload: Option<Value>,
    fields: &Value,
) -> Result<Value, Response> {
    let (key, hash) = asked.key()?;
    let reply: Value = sqlx::query_scalar("SELECT public.kamille_api_app_edit($1,$2,$3,$4,$5,$6)")
        .bind(&asked.user.id)
        .bind(Uuid::new_v4())
        .bind(id)
        .bind(key)
        .bind(hash)
        .bind(payload)
        .persistent(*PREPARE)
        .fetch_one(db)
        .await
        .map_err(write_error)?;
    Err(match reply["code"].as_str() {
        None => return Ok(reply),
        Some("not_found") => missing(),
        Some("imported") => imported(),
        Some("hidden_by_admin") => problem(
            StatusCode::CONFLICT,
            "hidden_by_admin",
            "This workout cannot be shared.",
        ),
        Some("future") => invalid(true, "startedAt", "must not be in the future"),
        Some("exercises") => invalid(true, "exercises", "Add at least one exercise."),
        Some("invalid") => refusal::unavailable_exercise(asked, fields, Some(id))
            .await
            .unwrap_or_else(without_a_value),
        _ => bad(),
    })
}

pub(super) async fn edit<const BODY: bool>(asked: &Asked<true, BODY>) -> Result<Receipt, Response> {
    let id = asked.id().ok_or_else(missing)?;
    let fields = &asked.fields();
    let mut tx = asked.writer.begin().await.map_err(lost)?;
    let before = step(asked, &mut tx, id, None, fields).await?;
    let receipt = if before["replayed"] == true {
        before
    } else {
        // A start that stays as it was is not looked at again.
        let fields = if fields["startedAt"] == before["startedAt"] {
            fields
        } else {
            &refusal::dated(fields, refusal::clock(&mut *tx).await?)?
        };
        let d = prepare(id, fields, &before).map_err(|sent| {
            let found = look(false, &Part::whole_body(&sent));
            fields::refused(found, "Invalid workout data")
        })?;
        step(asked, &mut tx, id, Some(d), fields).await?
    };
    tx.commit().await.map_err(lost)?;
    Receipt::read(&receipt).ok_or_else(failed)
}
