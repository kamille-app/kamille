//! Deleting a workout, starting one, and making a routine from a workout or another routine
//! are one function of the database.
use super::*;
use crate::database::PREPARE;
use chrono::NaiveDateTime;

pub(super) struct Action {
    pub(super) name: &'static str,
    /// What is new, or what is to go.
    pub(super) target: Uuid,
    /// What it is made from.
    pub(super) source: Option<Uuid>,
    pub(super) started: Option<NaiveDateTime>,
}

/// `told` is the answer to a code of the database that belongs to this change.
pub(super) async fn run<const BODY: bool>(
    asked: &Asked<true, BODY>,
    action: Action,
    told: impl FnOnce(&str) -> Option<Response>,
) -> Result<Receipt, Response> {
    let (key, hash) = asked.key()?;
    let mut tx = asked.writer.begin().await.map_err(lost)?;
    let reply: Value =
        sqlx::query_scalar("SELECT public.kamille_api_app_workout_action($1,$2,$3,$4,$5,$6,$7,$8)")
            .bind(&asked.user.id)
            .bind(Uuid::new_v4())
            .bind(action.name)
            .bind(action.target)
            .bind(action.source)
            .bind(action.started)
            .bind(key)
            .bind(hash)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await
            .map_err(write_error)?;
    if let Some(code) = reply["code"].as_str() {
        return Err(told(code).unwrap_or_else(|| match code {
            "id_taken" => problem(StatusCode::CONFLICT, code, "That id is already in use."),
            _ => bad(),
        }));
    }
    tx.commit().await.map_err(lost)?;
    Receipt::read(&reply).ok_or_else(failed)
}

pub(super) fn bad() -> Response {
    invalid(true, "", "Invalid workout data")
}

/// A routine of this size cannot be made.
pub(super) fn too_large() -> Response {
    invalid(
        true,
        "exercises",
        "Use at most 40 exercises and 30 sets on each.",
    )
}

pub(super) fn write_error(err: sqlx::Error) -> Response {
    match err.as_database_error().and_then(|e| e.code()).as_deref() {
        Some("K0002") => key_reused(),
        Some("22023") => bad(),
        _ => crate::ApiError::mobile(err).into_response(),
    }
}
