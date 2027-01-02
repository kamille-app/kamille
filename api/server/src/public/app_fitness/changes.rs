//! What the changes of fitness in the app have in common. Each area has a file of its own,
//! with its routes, what it checks, and what it answers.
use super::super::fitness::decimal;
use super::*;
use crate::{
    fitness_receipt::{Receipt, Refused},
    js_trim,
};
use axum::extract::{FromRequest, FromRequestParts, Request};

mod action;
#[cfg(test)]
mod busy;
mod checkins;
mod connections;
mod drafts;
mod exercises;
mod fields;
mod live;
mod preferences;
mod refusal;
mod routines;
mod workouts;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .merge(checkins::routes())
        .merge(connections::routes())
        .merge(preferences::routes())
        .merge(exercises::routes())
        .merge(routines::routes())
        .merge(workouts::routes())
        .merge(live::routes())
}

/// A change as it was asked for. `KEY` and `BODY` say what its route needs, as in `AppInput`.
struct Asked<const KEY: bool, const BODY: bool> {
    reader: PgPool,
    writer: PgPool,
    user: User,
    uri: Uri,
    params: HashMap<String, String>,
    /// It also holds the turn of its key, so it has to stay until the answer is there.
    input: AppInput<KEY, BODY>,
}

impl<const KEY: bool, const BODY: bool> FromRequest<PgPool> for Asked<KEY, BODY> {
    type Rejection = Response;

    async fn from_request(request: Request, reader: &PgPool) -> Result<Self, Response> {
        let (mut parts, body) = request.into_parts();
        let Extension(Writer(writer)) = Extension::from_request_parts(&mut parts, reader)
            .await
            .map_err(IntoResponse::into_response)?;
        let Extension(user) = Extension::from_request_parts(&mut parts, reader)
            .await
            .map_err(IntoResponse::into_response)?;
        let Path(params) = Path::from_request_parts(&mut parts, reader)
            .await
            .map_err(IntoResponse::into_response)?;
        let uri = parts.uri.clone();
        let input = AppInput::from_request(Request::from_parts(parts, body), reader).await?;
        Ok(Self {
            reader: reader.clone(),
            writer: writer.ok_or_else(unavailable)?,
            user,
            uri,
            params,
            input,
        })
    }
}

impl<const KEY: bool, const BODY: bool> Asked<KEY, BODY> {
    fn id(&self) -> Option<Uuid> {
        self.params.get("id").and_then(|id| parse_uuid(id))
    }
    /// The id, if the path has no escaped character.
    fn plain_id(&self) -> Option<Uuid> {
        self.id().filter(|_| !self.uri.path().contains('%'))
    }
    fn fields(&self) -> Value {
        json!(self.input.fields)
    }
    fn key(&self) -> Result<(Uuid, &str), Response> {
        let (key, hash) = self.input.receipt.as_ref().ok_or_else(unavailable)?;
        Ok((*key, hash))
    }
    fn write(&self) -> VerifiedWrite {
        VerifiedWrite {
            user_id: self.user.id.clone(),
            operation_id: Uuid::new_v4(),
        }
    }
}

/// A change has an `Idempotency-Key`, and connecting twice is the same as once. So a busy
/// database means: send it again. Only a refresh and a sync do not come through here. They
/// say it themselves, because a repeat asks for another one.
fn again(reply: Response) -> Response {
    Contract::App.repeat(reply, Repeat::Safe)
}

/// The answer after a change. `shown` is how the app reads what was saved.
fn saved(receipt: &Receipt, mut shown: Response) -> Response {
    if shown.status().is_success() {
        let Ok(status) = StatusCode::from_u16(receipt.status) else {
            return failed();
        };
        *shown.status_mut() = status;
        if receipt.replayed {
            mark_replayed(&mut shown);
        }
    }
    shown
}

fn mark_replayed(reply: &mut Response) {
    reply
        .headers_mut()
        .insert("idempotency-replayed", HeaderValue::from_static("true"));
}

/// The answer when the database says why it changed nothing.
fn because(reason: Refused, missing: fn() -> Response) -> Response {
    let conflict = |code, message| problem(StatusCode::CONFLICT, code, message);
    match reason {
        Refused::KeyReused => key_reused(),
        Refused::IdTaken => conflict("id_taken", "That id is already in use."),
        Refused::NameTaken => {
            conflict("name_taken", "You already have an exercise with that name.")
        }
        Refused::HevyLocked => routines::locked(),
        Refused::ReadOnly => problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Only the account's own exercises can be changed.",
        ),
        Refused::NotFound => missing(),
        Refused::Invalid => bad(),
        Refused::Busy => Contract::App.busy(Repeat::Safe),
        Refused::Unexplained | Refused::Repeated | Refused::Failed => failed(),
    }
}

fn key_reused() -> Response {
    problem(
        StatusCode::CONFLICT,
        "idempotency_key_reused",
        "This Idempotency-Key belongs to another request.",
    )
}

/// The answer to a body that no field of is named for.
fn bad() -> Response {
    invalid(true, "", "Invalid fitness data")
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::header::RETRY_AFTER;

    #[test]
    fn a_busy_change_can_be_sent_again() {
        for repeat in [Repeat::CheckFirst, Repeat::Safe] {
            let told = again(Contract::App.busy(repeat));
            assert_eq!(told.status(), StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(told.headers()[RETRY_AFTER], "5");
        }
        assert!(!again(unavailable()).headers().contains_key(RETRY_AFTER));
    }

    #[test]
    fn a_change_answers_with_the_status_of_its_receipt() {
        let receipt = |status, replayed| Receipt {
            status,
            id: None,
            replayed,
            export: false,
        };
        for (status, again) in [(200, false), (201, true), (204, true)] {
            let reply = saved(&receipt(status, again), StatusCode::OK.into_response());
            assert_eq!(reply.status(), status);
            assert_eq!(reply.headers().contains_key("idempotency-replayed"), again);
        }
        // What was saved cannot be shown.
        let reply = saved(&receipt(201, true), failed());
        assert_eq!(reply.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert!(!reply.headers().contains_key("idempotency-replayed"));
    }
}
