use super::*;
use crate::{database::PREPARE, not_found, public::features::CONNECTIONS};
use kamille_platform::connections::{self, ConnectedService};

pub(super) async fn connection(
    reader: &PgPool,
    writer: &PgPool,
    user: &str,
    slug: &str,
    op: Change,
    fields: Value,
) -> Response {
    let service = match slug {
        "hevy" => ConnectedService::Hevy,
        "strava" => ConnectedService::Strava,
        "whoop" => ConnectedService::Whoop,
        _ => return not_found("There is no such connection."),
    };
    if op == Disconnect {
        // Mobile DELETE is idempotent, including when the connection was already removed.
        let done = if slug == "hevy" {
            connections::disconnect(writer, user, service).await.is_ok()
        } else {
            connections::job(writer, user, service, "unlink", None)
                .await
                .map_err(crate::ApiError::from)
                .is_ok_and(|v| matches!(v["result"].as_str(), Some("ok" | "missing")))
        };
        return if done {
            StatusCode::NO_CONTENT.into_response()
        } else {
            unavailable()
        };
    }
    let Some(key) = fields["apiKey"]
        .as_str()
        .map(js_trim)
        .filter(|s| !s.is_empty() && s.encode_utf16().count() <= 200)
    else {
        return invalid(
            true,
            "apiKey",
            "Enter an API key of at most 200 characters.",
        );
    };
    if slug != "hevy" {
        return problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "This service is connected on the website.",
        );
    }
    let result = connections::job(writer, user, service, "link", Some(json!({"code":key})))
        .await
        .map_err(crate::ApiError::from);
    match result.as_ref().ok().and_then(|v| v["result"].as_str()) {
        Some("invalid") => invalid(
            true,
            "apiKey",
            "Hevy didn't accept that API key. Check it and try again.",
        ),
        Some("ok") => {
            match kamille_connections::connections(reader, writer, user, &[slug], &CONNECTIONS)
                .await
            {
                Ok(mut rows) if rows.len() == 1 => Json(rows.remove(0)).into_response(),
                _ => unavailable(),
            }
        }
        _ => problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
            "Couldn't reach Hevy to check the key. Try again shortly.",
        ),
    }
}

pub(super) async fn refresh(
    reader: PgPool,
    writer: PgPool,
    user: User,
    raw: &str,
    uri: Uri,
) -> Response {
    use crate::public::fitness::{details, effects};
    let Some(id) = parse_uuid(raw) else {
        return Refresh.missing();
    };
    let target=sqlx::query_scalar::<_,bool>("SELECT provider_slug IS NOT DISTINCT FROM 'strava' FROM activities WHERE id=$1 AND user_id=$2 AND deleted_at IS NULL AND status='active'")
        .bind(id).bind(&user.id).persistent(*PREPARE).fetch_optional(&reader).await;
    match target {
        Ok(None) => return Refresh.missing(),
        Ok(Some(false)) => {
            return invalid(true, "workout", "Only Strava workouts can be refreshed");
        }
        Err(_) => return unavailable(),
        _ => {}
    }
    let connection = connections::connections(&reader, &user.id, &["strava"]).await;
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
        let Ok(mut db) = writer.acquire().await else {
            return unavailable();
        };
        let Ok(job) = effects::job(&mut db, &user.id, Some(id), "strava").await else {
            return unavailable();
        };
        job
    };
    // The job is durable. A client deadline only ends polling.
    let result = match effects::outcome(&writer, &user.id, Some(id), pending, 7).await {
        Ok(v) => v,
        Err(crate::ApiError::Web(StatusCode::GATEWAY_TIMEOUT, _)) => Value::Null,
        Err(_) => return unavailable(),
    };
    match result["status"].as_str() {
        Some("missing") => return Refresh.missing(),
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
        State(reader),
        Extension(Writer(Some(writer))),
        Extension(user),
        Path(raw.to_owned()),
        uri,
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
