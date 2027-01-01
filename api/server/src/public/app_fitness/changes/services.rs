use super::*;
use crate::{
    database::PREPARE,
    mobile_settings::direct_connections,
    not_found,
    public::{app_connections::provider_headers, integrations::provider_job},
};

pub(super) async fn connection(
    reader: &PgPool,
    writer: &PgPool,
    user: &str,
    slug: &str,
    op: Change,
    fields: Value,
) -> Response {
    if !matches!(slug, "hevy" | "strava" | "whoop") {
        return not_found("There is no such connection.");
    }
    if op == Disconnect {
        // Mobile DELETE is idempotent, including when the connection was already removed.
        let done = if slug == "hevy" {
            sqlx::query_scalar::<_, Value>(
                "SELECT public.kamille_api_disconnect_provider($1,$2,$3)",
            )
            .bind(user)
            .bind(Uuid::new_v4())
            .bind(slug)
            .persistent(*PREPARE)
            .fetch_one(writer)
            .await
            .is_ok_and(|v| v["disconnected"].is_boolean())
        } else {
            provider_job(writer, user, slug, "unlink", None)
                .await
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
    let result = provider_job(writer, user, slug, "link", Some(json!({"code":key}))).await;
    match result.as_ref().ok().and_then(|v| v["result"].as_str()) {
        Some("invalid") => invalid(
            true,
            "apiKey",
            "Hevy didn't accept that API key. Check it and try again.",
        ),
        Some("ok") => {
            match direct_connections(reader, user, provider_headers(), Some(writer), &[slug]).await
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
    let Ok(connections) = direct_connections(
        &reader,
        &user.id,
        provider_headers(),
        Some(&writer),
        &["strava"],
    )
    .await
    else {
        return unavailable();
    };
    let state = connections.first().and_then(|v| v["state"].as_str());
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
