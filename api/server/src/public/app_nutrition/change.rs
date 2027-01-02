//! A change that the app sends: what it may say, and the answer of the SQL function that
//! saves it. Never replay a dispatched mutation on a different implementation unless
//! PostgreSQL has explicitly confirmed that no change was made.
use super::*;
use crate::write_auth::VerifiedWrite;
use axum::{
    body::{Bytes, to_bytes},
    extract::{FromRef, FromRequest, FromRequestParts, Request},
    http::HeaderValue,
};

pub(super) type Params = HashMap<String, String>;
pub(super) type Fields = serde_json::Map<String, Value>;
pub(super) const ENTRY: &str = "Entry not found.";
pub(super) const FOOD: &str = "Food not found.";
pub(super) const RECIPE: &str = "Recipe not found.";

pub(super) struct Change<const KEY: bool, const BODY: bool> {
    pub(super) reader: PgPool,
    pub(super) writer: Writer,
    pub(super) user: User,
    pub(super) path: MatchedPath,
    pub(super) params: Params,
    pub(super) uri: Uri,
    pub(super) input: AppInput<KEY, BODY>,
}

impl<S, const KEY: bool, const BODY: bool> FromRequest<S> for Change<KEY, BODY>
where
    S: Send + Sync,
    PgPool: FromRef<S>,
{
    type Rejection = Response;

    async fn from_request(request: Request, state: &S) -> Result<Self, Response> {
        let (mut head, body) = request.into_parts();
        let Extension(writer) = Extension::from_request_parts(&mut head, state)
            .await
            .map_err(IntoResponse::into_response)?;
        let Extension(user) = Extension::from_request_parts(&mut head, state)
            .await
            .map_err(IntoResponse::into_response)?;
        let path = MatchedPath::from_request_parts(&mut head, state)
            .await
            .map_err(IntoResponse::into_response)?;
        let Path(params) = Path::from_request_parts(&mut head, state)
            .await
            .map_err(IntoResponse::into_response)?;
        let uri = head.uri.clone();
        let input = AppInput::from_request(Request::from_parts(head, body), state).await?;
        Ok(Self {
            reader: PgPool::from_ref(state),
            writer,
            user,
            path,
            params,
            uri,
            input,
        })
    }
}

impl<const KEY: bool, const BODY: bool> Change<KEY, BODY> {
    pub(super) fn pool(&self) -> Result<PgPool, Response> {
        self.writer.0.clone().ok_or_else(paused)
    }

    pub(super) fn id(&self) -> Option<&str> {
        self.params.get("id").map(String::as_str)
    }

    /// What the SQL function gets, with the key of the request.
    pub(super) fn envelope(&self, data: Option<Value>) -> Option<Value> {
        if let Some(id) = self.id() {
            parse_uuid(id)?;
        }
        if let Some(date) = self.params.get("date") {
            diary::date(date)?;
        }
        let (key, hash) = self.input.receipt.as_ref()?;
        Some(json!({"data":data?,"key":key,"hash":hash}))
    }

    /// The body for the function that saves it, or why there is none.
    pub(super) fn body(
        &self,
        envelope: Option<Value>,
        refused: impl FnOnce() -> Response,
    ) -> Result<Bytes, Response> {
        if !self.uri.path().contains('%')
            && let Some(data) = envelope
        {
            return Ok(Bytes::from(data.to_string()));
        }
        if self.id().is_some_and(|id| parse_uuid(id).is_none()) {
            return Err(crate::not_found("Item not found."));
        }
        Err(refused())
    }

    pub(super) fn verified(&self) -> Extension<VerifiedWrite> {
        Extension(VerifiedWrite {
            user_id: self.user.id.clone(),
            operation_id: Uuid::new_v4(),
        })
    }
}

/// Every change here has an `Idempotency-Key`, and the two routes without one
/// save nothing. So a busy database always means: send it again.
pub(super) fn answer(reply: Reply) -> Response {
    Contract::App.repeat(reply.unwrap_or_else(|r| r), Repeat::Safe)
}

pub(super) fn refused() -> Response {
    invalid(true, "", "Invalid nutrition request.")
}

/// Whether PostgreSQL said that nothing was changed.
pub(super) fn unexecuted(reply: &Response) -> bool {
    reply.status() == StatusCode::NO_CONTENT
        && reply
            .headers()
            .get("x-kamille-write")
            .is_some_and(|v| v == "unexecuted")
}

pub(super) fn number(v: &Value, min: f64, max: f64) -> Option<f64> {
    v.as_f64().filter(|n| (min..=max).contains(n))
}

pub(super) fn text(v: &Value, max: usize) -> Option<&str> {
    Some(js_trim(v.as_str()?)).filter(|s| s.encode_utf16().count() <= max)
}

pub(super) fn optional(v: &Value, max: usize) -> Option<Option<&str>> {
    if v.is_null() {
        return Some(None);
    }
    let s = text(v, max)?;
    Some((!s.is_empty()).then_some(s))
}

pub(super) fn clock(v: &Value) -> Option<(u8, u8)> {
    let bytes = v.as_str()?.as_bytes();
    if bytes.len() != 5
        || bytes[2] != b':'
        || !bytes[..2].iter().chain(&bytes[3..]).all(u8::is_ascii_digit)
    {
        return None;
    }
    let hour = (bytes[0] - b'0') * 10 + bytes[1] - b'0';
    let minute = (bytes[3] - b'0') * 10 + bytes[4] - b'0';
    (hour < 24 && minute < 60).then_some((hour, minute))
}

pub(super) fn fresh(v: &Value) -> Option<Uuid> {
    parse_uuid(v.as_str()?).filter(|id| id.get_version_num() == 4)
}

pub(super) fn timed(data: &mut Value, fields: &Fields, required: bool) -> Option<()> {
    if required || fields.contains_key("date") {
        data["localDate"] = json!(diary::date(fields.get("date")?.as_str()?)?)
    }
    if required || fields.contains_key("time") {
        let (h, m) = clock(fields.get("time")?)?;
        data["loggedHour"] = json!(h);
        data["loggedMinute"] = json!(m);
    }
    Some(())
}

pub(super) const MACROS: [(&str, &str); 5] = [
    ("caloriesKcal", "caloriesKcal"),
    ("proteinGrams", "proteinG"),
    ("carbsGrams", "carbsG"),
    ("fatGrams", "fatG"),
    ("fiberGrams", "fiberG"),
];

/// What the SQL function answered.
pub(super) struct Saved {
    status: StatusCode,
    replayed: bool,
    pub(super) result: Value,
}
impl Saved {
    pub(super) fn id(&self) -> Result<Uuid, Response> {
        self.result["id"]
            .as_str()
            .and_then(parse_uuid)
            .ok_or_else(failed)
    }

    /// The answer, if there is nothing to show.
    pub(super) fn empty(&self) -> Option<Response> {
        (self.status == StatusCode::NO_CONTENT).then(|| self.show(self.status.into_response()))
    }

    pub(super) fn show(&self, mut response: Response) -> Response {
        if response.status().is_success() {
            *response.status_mut() = self.status;
            if self.replayed {
                response
                    .headers_mut()
                    .insert("idempotency-replayed", HeaderValue::from_static("true"));
            }
        }
        response
    }
}

pub(super) async fn saved(
    reply: Response,
    missing: impl FnOnce() -> Response,
) -> Result<Saved, Response> {
    let mut result = outcome(reply, missing).await?;
    let status = StatusCode::from_u16(
        result["status"]
            .as_u64()
            .and_then(|n| n.try_into().ok())
            .ok_or_else(failed)?,
    )
    .map_err(|_| failed())?;
    if !matches!(
        status,
        StatusCode::OK | StatusCode::CREATED | StatusCode::NO_CONTENT
    ) {
        return Err(failed());
    }
    let replayed = result["replayed"].as_bool().ok_or_else(failed)?;
    Ok(Saved {
        status,
        replayed,
        result: result["result"].take(),
    })
}

async fn outcome(reply: Response, missing: impl FnOnce() -> Response) -> Result<Value, Response> {
    let status = reply.status();
    let bytes = to_bytes(reply.into_body(), 65536)
        .await
        .map_err(|_| failed())?;
    let payload: Value = serde_json::from_slice(&bytes).map_err(|_| failed())?;
    if status == StatusCode::OK {
        return Ok(payload);
    }
    let conflict = |code: &str, message: &str| {
        (
            StatusCode::CONFLICT,
            Json(json!({"error":{"code":code,"message":message}})),
        )
            .into_response()
    };
    Err(match payload["code"].as_str() {
        Some("idempotency_key_reused") => conflict(
            "idempotency_key_reused",
            "This Idempotency-Key belongs to another request.",
        ),
        Some("version_conflict") => conflict(
            "version_conflict",
            "This recipe has changed. Reload it and try again.",
        ),
        Some("id_taken") => conflict("id_taken", "That id is already in use."),
        Some("not_found") => missing(),
        Some(crate::database::BUSY) => Contract::App.busy(Repeat::Safe),
        Some("bad_request" | "invalid") => invalid(true, "", "Invalid nutrition request"),
        _ => failed(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn error_does_not_publish_private_proof() {
        let e = outcome(
            (
                StatusCode::CONFLICT,
                Json(json!({"code":"idempotency_key_reused","key":"private"})),
            )
                .into_response(),
            || crate::not_found(ENTRY),
        )
        .await
        .unwrap_err();
        assert_eq!(e.status(), StatusCode::CONFLICT);
        let data: Value =
            serde_json::from_slice(&to_bytes(e.into_body(), 512).await.unwrap()).unwrap();
        assert_eq!(data["error"]["code"], "idempotency_key_reused");
        assert!(data["error"].get("key").is_none());
    }
}
