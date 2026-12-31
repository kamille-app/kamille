use super::*;
use crate::public::input::invalid;

pub(super) fn command(action: &str) -> Option<&'static str> {
    Some(match action {
        "social.block" => "block",
        "social.unblock" => "unblock",
        "social.request" => "add",
        "social.accept" => "accept",
        "social.decline" => "decline",
        "social.cancel" => "cancel",
        "social.remove" => "remove",
        _ => return None,
    })
}
pub(super) async fn apply(
    writer: &PgPool,
    user: &str,
    cmd: &str,
    params: &Params,
    receipt: Option<(Uuid, String)>,
) -> Response {
    let missing = || not_found("Person not found.");
    let Some((key, digest)) = receipt else {
        return unavailable();
    };
    let Some(other) = params.get("userId").filter(|id| {
        (1..=128).contains(&id.len())
            && id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    }) else {
        return missing();
    };
    let delay = params
        .get("socialRetryAfter")
        .and_then(|s| s.parse::<i32>().ok());
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_app_relationship($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(user)
    .bind(Uuid::new_v4())
    .bind(other)
    .bind(cmd)
    .bind(key)
    .bind(digest)
    .bind(delay)
    .persistent(*PREPARE)
    .fetch_one(writer)
    .await;
    let mut value=match result{
 Ok(v)=>v,
 Err(e)=>return match e.as_database_error().and_then(|e|e.code()).as_deref(){
 Some("K0002")=>(StatusCode::CONFLICT,Json(json!({"error":{"code":"idempotency_key_reused","message":"This Idempotency-Key belongs to another request."}}))).into_response(),
 Some("K0004")=>missing(),
 _=>ApiError::mobile(e).into_response()
 }
 };
    match value["code"].as_str() {
        Some("self") => return invalid(true, "userId", "This is the account itself"),
        Some("not_found") => return missing(),
        Some("missing_request") => return not_found("Friend request not found."),
        Some("limit") => {
            return Contract::App.limited(value["seconds"].as_u64().unwrap_or(60).max(1));
        }
        Some(_) => return unavailable(),
        None => {}
    }
    let Some(replayed) = value["replayed"].as_bool() else {
        return unavailable();
    };
    let answer = value["answer"].take();
    if !(answer.get("isBlocked").is_some_and(Value::is_boolean)
        && answer == json!({"isBlocked":answer["isBlocked"]})
        || matches!(
            answer["relationship"].as_str(),
            Some("friends" | "request_sent" | "request_received" | "none")
        ) && answer == json!({"relationship":answer["relationship"]}))
    {
        return unavailable();
    }
    let mut res = Json(answer).into_response();
    if replayed {
        res.headers_mut().insert(
            "idempotency-replayed",
            header::HeaderValue::from_static("true"),
        );
    }
    res
}
