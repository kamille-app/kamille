//! Why a workout or a routine was refused. The database functions only say that
//! nothing was changed, so the field is found here.
use super::*;
use crate::{database::PREPARE, workout_log::instant};
use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use sqlx::PgExecutor;

/// How far ahead the clock of a phone may be.
const AHEAD: TimeDelta = TimeDelta::minutes(5);

/// The database compares with its own clock, so that one decides here too.
pub(super) async fn clock(db: impl PgExecutor<'_>) -> Result<DateTime<Utc>, Response> {
    sqlx::query_scalar("SELECT clock_timestamp()")
        .persistent(*PREPARE)
        .fetch_one(db)
        .await
        .map_err(lost)
}

/// The time to store: a phone that is a little ahead gets the time it is now.
pub(super) fn past(
    field: &str,
    at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<DateTime<Utc>, Response> {
    if at - now > AHEAD {
        return Err(invalid(true, field, "must not be in the future"));
    }
    Ok(at.min(now))
}

/// The fields of a workout with the start to store. The draft refuses a start
/// that is no time.
pub(super) fn dated(fields: &Value, now: DateTime<Utc>) -> Result<Value, Response> {
    let mut fields = fields.clone();
    if let Some(sent) = fields["startedAt"].as_str().filter(|s| instant(s))
        && let Ok(at) = sent.parse()
    {
        let stored = past("startedAt", at, now)?;
        fields["startedAt"] = json!(stored.to_rfc3339_opts(SecondsFormat::Millis, true));
    }
    Ok(fields)
}

/// The first exercise of a body that cannot be picked. One that was removed can stay where
/// `target` has it. For a draft that has the right form and a start in the past, the database
/// refuses only this, or a workout in which no set has an amount that its exercise tracks.
pub(super) async fn unavailable_exercise<const BODY: bool>(
    asked: &Asked<true, BODY>,
    fields: &Value,
    target: Option<Uuid>,
) -> Option<Response> {
    let ids: Vec<Option<Uuid>> = fields["exercises"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| parse_uuid(e["exerciseId"].as_str()?))
        .collect();
    let known: Vec<Uuid> = match sqlx::query_scalar(
        "SELECT e.id FROM exercises e
         WHERE e.id = ANY($1) AND (e.user_id = $2 OR (e.user_id IS NULL AND e.source = 'catalog'))
           AND (e.deleted_at IS NULL
             OR EXISTS (SELECT FROM activity_sets s WHERE s.activity_id = $3 AND s.exercise_id = e.id)
             OR EXISTS (SELECT FROM fitness_routine_items i WHERE i.routine_id = $3 AND i.exercise_id = e.id))",
    )
    .bind(&ids)
    .bind(&asked.user.id)
    .bind(target)
    .persistent(*PREPARE)
    .fetch_all(&asked.reader)
    .await
    {
        Ok(known) => known,
        Err(e) => return Some(lost(e)),
    };
    let refused = ids
        .iter()
        .position(|id| id.is_none_or(|id| !known.contains(&id)))?;
    Some(invalid(
        true,
        &format!("exercises.{refused}.exerciseId"),
        "Choose an available exercise.",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_phone_may_be_five_minutes_ahead() {
        let now: DateTime<Utc> = "2026-03-01T10:00:00.250Z".parse().unwrap();
        let sent = |at: &str| dated(&json!({"title":"Walk","startedAt":at}), now);
        for (at, stored) in [
            ("2026-02-01T10:00:00.000Z", "2026-02-01T10:00:00.000Z"),
            ("2026-03-01T10:00:00.250Z", "2026-03-01T10:00:00.250Z"),
            ("2026-03-01T10:02:00.250Z", "2026-03-01T10:00:00.250Z"),
            ("2026-03-01T10:05:00.250Z", "2026-03-01T10:00:00.250Z"),
        ] {
            let fields = sent(at).unwrap();
            assert_eq!(fields, json!({"title":"Walk","startedAt":stored}), "{at}");
        }
        for at in ["2026-03-01T10:05:00.251Z", "2026-03-01T10:06:00.250Z"] {
            let refused = sent(at).unwrap_err();
            assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
            let body = to_bytes(refused.into_body(), 1024).await.unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap()["error"]["issues"],
                json!([{"path":"startedAt","message":"must not be in the future"}])
            );
        }
        // Not a time: the draft says so.
        for at in ["tomorrow", "2026-03-01", ""] {
            assert_eq!(sent(at).unwrap()["startedAt"], at);
        }
    }
}
