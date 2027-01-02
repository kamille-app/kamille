//! Reads a workout from Strava once more. A repeat would ask Strava again, so this says
//! itself when that is safe.
use super::*;
use crate::{
    database::PREPARE,
    public::fitness::{details, effects},
};
use kamille_platform::connections;

pub(super) async fn refresh(asked: Asked<false, false>) -> Response {
    let Some(id) = asked.id() else {
        return missing();
    };
    let target=sqlx::query_scalar::<_,bool>("SELECT provider_slug IS NOT DISTINCT FROM 'strava' FROM activities WHERE id=$1 AND user_id=$2 AND deleted_at IS NULL AND status='active'")
        .bind(id).bind(&asked.user.id).persistent(*PREPARE).fetch_optional(&asked.reader).await;
    match target {
        Ok(None) => return missing(),
        Ok(Some(false)) => {
            return invalid(true, "workout", "Only Strava workouts can be refreshed");
        }
        Err(_) => return unavailable(),
        _ => {}
    }
    let connection = connections::connections(&asked.reader, &asked.user.id, &["strava"]).await;
    let Ok(connection) = connection.map_err(crate::ApiError::mobile) else {
        return unavailable();
    };
    let state = connection.first().map(|strava| strava.state.as_str());
    let refusal = |code: &str, message: &str| {
        (
            StatusCode::CONFLICT,
            Json(json!({"error":{"code":code,"message":message,"service":"strava"}})),
        )
            .into_response()
    };
    match state {
        Some("needs_reconnect") => {
            return refusal("needs_reconnect", "Strava needs to be reconnected.");
        }
        Some("not_connected" | "unavailable") | None => {
            return refusal("not_connected", "Strava is not connected.");
        }
        _ => {}
    }
    let pending = {
        let Ok(mut db) = asked.writer.acquire().await else {
            return unavailable();
        };
        let Ok(job) = effects::job(&mut db, &asked.user.id, Some(id), "strava").await else {
            return unavailable();
        };
        job
    };
    // The job is durable. A client deadline only ends polling.
    let result = match effects::outcome(&asked.writer, &asked.user.id, Some(id), pending, 7).await {
        Ok(v) => v,
        Err(crate::ApiError::Web(StatusCode::GATEWAY_TIMEOUT, _)) => Value::Null,
        Err(_) => return unavailable(),
    };
    match result["status"].as_str() {
        Some("missing") => return missing(),
        Some("limited") => return Contract::App.limited(result["retry"].as_u64().unwrap_or(900)),
        Some("busy") => {
            return problem(
                StatusCode::CONFLICT,
                "in_progress",
                "Kamille is loading this workout from Strava already.",
            );
        }
        Some("done") => {}
        _ if result.is_null() => {}
        _ => {
            return problem(
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
                "Strava did not answer. Try again later.",
            );
        }
    }
    let reply = details::mobile(
        State(asked.reader.clone()),
        Extension(Writer(Some(asked.writer.clone()))),
        Extension(asked.user.clone()),
        Path(asked.params["id"].clone()),
        asked.uri.clone(),
        axum::extract::Query(vec![]),
    )
    .await;
    if reply.status() != StatusCode::OK {
        // The refresh goes on, and a repeat would ask for another one.
        return Contract::App.repeat(reply, Repeat::CheckFirst);
    }
    let Ok(bytes) = to_bytes(reply.into_body(), 16 * 1024 * 1024).await else {
        return failed();
    };
    let Ok(mut item) = serde_json::from_slice::<Value>(&bytes) else {
        return failed();
    };
    item["refresh"] = json!({"isDone":!result.is_null(),"failedPhotoCount":result["photosFailed"].as_u64().unwrap_or(0)});
    Json(item).into_response()
}
