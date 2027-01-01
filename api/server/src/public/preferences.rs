use super::{
    Contract, Repeat, Writer,
    input::{Input, invalid},
};
use crate::{
    User,
    preference_mutations::{self, Command},
    settings::Fitness,
    write_auth::VerifiedWrite,
};
use axum::{
    Extension, Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use uuid::Uuid;

fn verified(user: &User) -> VerifiedWrite {
    VerifiedWrite {
        user_id: user.id.clone(),
        operation_id: Uuid::new_v4(),
    }
}

fn failure(app: bool, code: &Value) -> Response {
    if app && code["code"] == "idempotency_key_reused" {
        return (
            StatusCode::CONFLICT,
            Json(json!({"error":{"code":"idempotency_key_reused",
            "message":"This Idempotency-Key belongs to another request."}})),
        )
            .into_response();
    }
    let contract = if app { Contract::App } else { Contract::Web };
    if code["code"] == crate::database::BUSY {
        // It sets the same switches again.
        return contract.busy(Repeat::Safe);
    }
    contract.error(StatusCode::INTERNAL_SERVER_ERROR)
}

pub(super) async fn fitness(
    Extension(Writer(writer)): Extension<Writer>,
    Extension(user): Extension<User>,
    Input { mut fields, .. }: Input<false>,
) -> Response {
    fields.retain(|k, _| {
        matches!(
            k.as_str(),
            "fitnessWeightUnit"
                | "fitnessDistanceUnit"
                | "fitnessElevationUnit"
                | "fitnessRestSeconds"
        )
    });
    if let Some(v) = fields.get_mut("fitnessRestSeconds")
        && let Some(n) = v.as_f64()
        && n.fract() == 0.0
    {
        *v = json!(n as i64);
    }
    for (k, v) in &fields {
        if !preference_mutations::fitness_field(k, v) {
            return invalid(false, k, "Invalid fitness preference");
        }
    }
    let Some(writer) = writer else {
        return Contract::Web.error(StatusCode::SERVICE_UNAVAILABLE);
    };
    let cmd = Command {
        data: Value::Object(fields),
        key: None,
        hash: None,
    };
    match preference_mutations::save_fitness::<false>(&writer, verified(&user), cmd).await {
        Ok(Json(v)) => Json(
            Fitness {
                fitness_weight_unit: v["fitnessWeightUnit"].as_str().map(String::from),
                fitness_distance_unit: v["fitnessDistanceUnit"].as_str().map(String::from),
                fitness_elevation_unit: v["fitnessElevationUnit"].as_str().map(String::from),
                fitness_rest_seconds: v["fitnessRestSeconds"].as_i64().map(|n| n as i32),
            }
            .response(),
        )
        .into_response(),
        Err((_, Json(v))) => failure(false, &v),
    }
}

const EMAIL: &[&str] = &["likes", "comments", "syncFailures", "checkInReady"];
const BELL: &[&str] = &["reconnectNeeded", "importFinished"];
const PERIODS: &[&str] = &["daily", "weekly", "monthly"];

// Map only public switches. Never pass the request body to a writer as a
// command. Ignore undeclared fields as the client schemas do.
fn patch(fields: &Map<String, Value>, app: bool) -> Result<Value, String> {
    let mut patch = Map::new();
    let group = |name: &str| -> Result<_, String> {
        match fields.get(name) {
            Some(Value::Object(m)) => Ok(Some(m)),
            Some(_) => Err(name.into()),
            None => Ok(None),
        }
    };
    if let Some(email) = if app { group("email")? } else { Some(fields) } {
        for (key, v) in email {
            let stored = match (app, key.as_str()) {
                (true, "friends") | (false, "follows") => "follows",
                (_, k) if EMAIL.contains(&k) => k,
                _ => continue,
            };
            if !v.is_boolean() {
                return Err(if app {
                    format!("email.{key}")
                } else {
                    key.clone()
                });
            }
            patch.insert(stored.into(), v.clone());
        }
    }
    if let Some(bell) = group("inApp")? {
        let mut switches = Map::new();
        for (key, v) in bell {
            let k = match (app, key.as_str()) {
                (true, "friendAccepted") | (false, "follows") => "follows",
                (true, "friendRequests") | (false, "followRequests") => "followRequests",
                (_, k) if EMAIL.contains(&k) || BELL.contains(&k) => k,
                _ => continue,
            };
            if !v.is_boolean() {
                return Err(format!("inApp.{key}"));
            }
            switches.insert(k.into(), v.clone());
        }
        patch.insert("inApp".into(), Value::Object(switches));
    }
    let name = if app { "summaryEmails" } else { "summaries" };
    if let Some(values) = group(name)? {
        let mut flags = Map::new();
        for (key, v) in values {
            if PERIODS.contains(&key.as_str()) {
                if !v.is_boolean() {
                    return Err(format!("{name}.{key}"));
                }
                flags.insert(key.clone(), v.clone());
            }
        }
        if !flags.is_empty() {
            patch.insert("summaries".into(), Value::Object(flags));
        }
    }
    if !app && let Some(cadence) = fields.get("summary") {
        patch.insert("summary".into(), cadence.clone());
    }
    for (k, v) in &patch {
        if !preference_mutations::notification_field(k, v, app) {
            return Err(k.clone());
        }
    }
    Ok(Value::Object(patch))
}

pub(super) async fn notifications<const APP: bool>(
    State(reader): State<PgPool>,
    Extension(Writer(writer)): Extension<Writer>,
    Extension(user): Extension<User>,
    Input {
        fields,
        receipt,
        turn: _turn,
    }: Input<APP>,
) -> Response {
    let data = match patch(&fields, APP) {
        Ok(v) => v,
        Err(path) => return invalid(APP, &path, "Invalid notification preference"),
    };
    let (key, hash) = receipt.unzip();
    let Some(writer) = writer else {
        return (if APP { Contract::App } else { Contract::Web })
            .error(StatusCode::SERVICE_UNAVAILABLE);
    };
    let result = preference_mutations::save_notifications::<APP>(
        &writer,
        verified(&user),
        Command { data, key, hash },
    )
    .await;
    match result {
        Err((_, Json(v))) => failure(APP, &v),
        Ok(saved) if !APP => saved.into_response(),
        Ok(_) => {
            // Mobile receipts do not contain private data. Re-read the current
            // preferences on a retry, even if a newer request has changed them.
            let row = sqlx::query_scalar::<_, Option<Value>>(
                "SELECT CASE WHEN jsonb_typeof(preferences->'notifications')='object'
                 THEN (preferences->'notifications')-'summaryTrouble' END
                 FROM public.user_preferences WHERE user_id=$1",
            )
            .bind(user.id)
            .persistent(*crate::database::PREPARE)
            .fetch_optional(&reader)
            .await;
            match row {
                Ok(saved) => {
                    Json(crate::mobile_settings::notifications(saved.flatten())).into_response()
                }
                Err(e) => crate::ApiError::mobile(e)
                    .repeat(Repeat::Safe)
                    .into_response(),
            }
        }
    }
}
