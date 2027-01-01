//! Machine callers never inherit a browser identity.
use super::{Bucket, Contract, Limits, Repeat, Writer};
use crate::{ApiError, User, database::PREPARE};
use axum::{
    Extension, Json, Router,
    body::to_bytes,
    extract::{Query, Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use kamille_platform::settings;
use ring::hmac;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::{
    net::IpAddr,
    sync::Arc,
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use uuid::Uuid;
pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/internal/summary-emails", post(schedule))
        .route(
            "/api/integrations/strava/webhook/callback",
            get(challenge).post(event),
        )
        .route("/api/integrations/todoist/webhook", post(todoist))
        .route(
            "/api/notifications/fixture",
            get(|| async { Contract::Web.error(StatusCode::NOT_FOUND) }),
        )
}
fn unavailable() -> ApiError {
    ApiError::Web(StatusCode::SERVICE_UNAVAILABLE, "Temporarily unavailable.")
}
fn bad() -> ApiError {
    ApiError::Web(StatusCode::BAD_REQUEST, "Invalid payload")
}
fn disabled() -> Json<Value> {
    Json(json!({"status":"disabled"}))
}
fn received() -> Json<Value> {
    Json(json!({"status":"received"}))
}
fn db(error: sqlx::Error) -> ApiError {
    ApiError::database(error, "Try again")
}
/// The first step asks for the mail. After that it is sent, and a repeat would
/// ask for another one.
fn unsent(error: sqlx::Error, asked: bool) -> ApiError {
    db(error).repeat(if asked {
        Repeat::CheckFirst
    } else {
        Repeat::Safe
    })
}
async fn body(req: Request) -> Result<axum::body::Bytes, ApiError> {
    to_bytes(req.into_body(), 262144)
        .await
        .map_err(|_| ApiError::Web(StatusCode::PAYLOAD_TOO_LARGE, "Request too large"))
}

async fn challenge(Query(query): Query<Vec<(String, String)>>) -> Result<Json<Value>, ApiError> {
    let Some(token) = settings::read("STRAVA_WEBHOOK_VERIFY_TOKEN") else {
        return Ok(disabled());
    };
    let value = |key: &str| {
        crate::pagination::param(&query, key)
            .filter(|v| !v.is_empty())
            .ok_or_else(bad)
    };
    if value("hub.mode")? != "subscribe"
        || !bool::from(
            value("hub.verify_token")?
                .as_bytes()
                .ct_eq(token.as_bytes()),
        )
    {
        return Err(ApiError::Web(StatusCode::FORBIDDEN, "Invalid request"));
    }
    Ok(Json(json!({"hub.challenge":value("hub.challenge")?})))
}
async fn event(
    Extension(writer): Extension<Writer>,
    Extension(peer): Extension<IpAddr>,
    Extension(limits): Extension<Arc<Limits>>,
    req: Request,
) -> Result<Response, ApiError> {
    let subscription = settings::read("STRAVA_WEBHOOK_SUBSCRIPTION_ID")
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|v| *v > 0);
    let (Some(id), Some(_)) = (subscription, settings::read("STRAVA_WEBHOOK_VERIFY_TOKEN")) else {
        return Ok(disabled().into_response());
    };
    if let Some(wait) = limits.hit(Bucket::Hook(peer)) {
        return Ok(Contract::Web.limited(wait));
    }
    let data: Value = serde_json::from_slice(&body(req).await?).map_err(|_| bad())?;
    if !matches!(data["object_type"].as_str(), Some("activity" | "athlete"))
        || !matches!(
            data["aspect_type"].as_str(),
            Some("create" | "update" | "delete")
        )
        || ["subscription_id", "event_time", "object_id", "owner_id"]
            .iter()
            .any(|k| !data[k].is_i64())
        || data.get("updates").is_some_and(|v| !v.is_object())
    {
        return Err(bad());
    }
    let flag = &data["updates"]["authorized"];
    if data["subscription_id"] == id
        && data["object_type"] == "athlete"
        && data["aspect_type"] == "update"
        && (flag == false || flag == "false")
        && data["owner_id"].is_u64()
    {
        sqlx::query("SELECT public.kamille_api_strava_report($1)")
            .bind(data["owner_id"].to_string())
            .persistent(*PREPARE)
            .execute(writer.0.as_ref().ok_or_else(unavailable)?)
            .await
            .map_err(db)?;
    }
    Ok(received().into_response())
}

async fn todoist(
    State(pool): State<PgPool>,
    Extension(writer): Extension<Writer>,
    req: Request,
) -> Result<Json<Value>, ApiError> {
    let secret = settings::read("TODOIST_CLIENT_SECRET").ok_or(ApiError::Web(
        StatusCode::SERVICE_UNAVAILABLE,
        "Todoist is not configured",
    ))?;
    let invalid = || ApiError::Web(StatusCode::UNAUTHORIZED, "Invalid signature");
    let mut headers = req.headers().get_all("x-todoist-hmac-sha256").iter();
    let sig = headers
        .next()
        .and_then(|v| v.to_str().ok())
        .filter(|_| headers.next().is_none())
        .and_then(|s| STANDARD.decode(s.trim()).ok())
        .ok_or_else(invalid)?;
    let bytes = body(req).await?;
    hmac::verify(
        &hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes()),
        &bytes,
        &sig,
    )
    .map_err(|_| invalid())?;
    let data: Value = serde_json::from_slice(&bytes).map_err(|_| bad())?;
    if data["event_name"].as_str().is_none_or(str::is_empty) {
        return Err(bad());
    }
    let id = match &data["user_id"] {
        Value::String(v) if !v.is_empty() => v.clone(),
        v if v.is_i64() => v.to_string(),
        _ => return Err(bad()),
    };
    let user = sqlx::query_scalar::<_, String>(
        "SELECT user_id FROM public.kamille_api_todoist_webhook WHERE external_digest=$1 LIMIT 1",
    )
    .bind(format!("{:x}", Sha256::digest(id)))
    .persistent(*PREPARE)
    .fetch_optional(&pool)
    .await
    .map_err(db)?;
    if let Some(id) = user {
        sqlx::query("SELECT public.kamille_api_enqueue($1,$2,'todoist-hook')")
            .bind(id)
            .bind(Uuid::new_v4())
            .persistent(*PREPARE)
            .execute(writer.0.as_ref().ok_or_else(unavailable)?)
            .await
            .map_err(db)?;
    }
    Ok(received())
}

async fn schedule(
    Extension(writer): Extension<Writer>,
    req: Request,
) -> Result<Response, ApiError> {
    let token = settings::read("SUMMARY_EMAIL_CRON_SECRET").ok_or(ApiError::Web(
        StatusCode::SERVICE_UNAVAILABLE,
        "Summary email cron is not configured",
    ))?;
    let mut values = req.headers().get_all(header::AUTHORIZATION).iter();
    if !values
        .next()
        .is_some_and(|v| bool::from(v.as_bytes().ct_eq(format!("Bearer {token}").as_bytes())))
        || values.next().is_some()
    {
        return Err(ApiError::Web(StatusCode::UNAUTHORIZED, "Unauthorized"));
    }
    mail(writer, None, None).await
}
pub(super) async fn summary(
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    req: Request,
) -> Result<Response, ApiError> {
    let raw = body(req).await?;
    let data = if raw.trim_ascii().is_empty() {
        json!({})
    } else {
        serde_json::from_slice::<Value>(&raw).map_err(|_| bad())?
    };
    if !data.is_object()
        || data
            .get("period")
            .is_some_and(|v| !matches!(v.as_str(), Some("daily" | "weekly" | "monthly")))
    {
        return Err(bad());
    }
    mail(writer, Some(&user.id), data["period"].as_str()).await
}
async fn mail(
    writer: Writer,
    user: Option<&str>,
    period: Option<&str>,
) -> Result<Response, ApiError> {
    let pool = writer.0.as_ref().ok_or_else(unavailable)?;
    let id = Uuid::new_v4();
    let until = Instant::now() + Duration::from_secs(38);
    let mut start = true;
    loop {
        let answer =
            sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_mail_job($1,$2,$3,$4)")
                .bind(user)
                .bind(id)
                .bind(period)
                .bind(start)
                .persistent(*PREPARE)
                .fetch_one(pool)
                .await
                .map_err(|e| unsent(e, !start))?;
        match answer["result"].as_str(){
  Some("pending") if Instant::now()<until=>{start=false;tokio::time::sleep(Duration::from_millis(500)).await;}
  Some("limited")=>return Ok(Contract::Web.limited(15)),
  Some("verify")=>return Ok((StatusCode::FORBIDDEN,Json(json!({"code":"EMAIL_NOT_VERIFIED","error":"Verify your email address before sending a summary."}))).into_response()),
  Some("missing")=>return Err(ApiError::Web(StatusCode::NOT_FOUND,"Account not found.")),
  None if user.is_some() && answer["sent"].is_boolean()=>return Ok(Json(json!({"sent":answer["sent"],"empty":answer["empty"],"period":answer["period"],"start":answer["start"],"end":answer["end"]})).into_response()),
  None if user.is_none() && answer["checked"].is_number()=>{
   let mut counts=json!({});
   for k in ["checked","sent","skippedEmpty","waitingForWhoop","stopped"]{if let Some(v)=answer.get(k){counts[k]=v.clone();}}
   return Ok(Json(counts).into_response())
  }
  _=>return Err(unavailable())
 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mail_that_was_asked_for_is_not_asked_for_again() {
        let busy = |asked| match unsent(sqlx::Error::PoolTimedOut, asked) {
            ApiError::Busy(Contract::Web, repeat) => repeat,
            _ => panic!("not busy"),
        };
        assert!(busy(false) == Repeat::Safe);
        assert!(busy(true) == Repeat::CheckFirst);
        let fault = unsent(sqlx::Error::RowNotFound, false);
        assert!(matches!(
            fault,
            ApiError::Web(StatusCode::INTERNAL_SERVER_ERROR, _)
        ));
    }
}
