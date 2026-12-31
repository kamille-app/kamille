//! "Download my data": one zip archive of what an account holds, built while it
//! is being sent. Nothing is stored, so nothing has to be deleted later.
//!
//! The page asks for a link first, which reports a limit where the person can
//! read it. The link works once, for two minutes, and only for that account.
mod archive;
mod build;
#[cfg(test)]
mod coverage;
#[cfg(all(test, feature = "queue-rehearsal"))]
mod rehearsal;
mod tables;

use super::{
    Contract, Limits, Writer,
    bootstrap::Account,
    input::Input,
    limits::{Bucket, EXPORTS_PER_DAY},
};
use crate::{ApiError, User};
use axum::{
    Extension, Json, Router,
    body::Body,
    extract::{Path, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use rand::{RngCore, rngs::OsRng};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio_stream::wrappers::ReceiverStream;

/// How many archives the server builds at the same time, for all accounts. Each
/// holds one photo and one page of rows in memory.
const AT_ONCE: usize = 2;
const LINK_LIFE: Duration = Duration::from_secs(120);
/// Photos beyond this do not fit. More than an account may store.
const MAX_PHOTO_BYTES: i64 = 5 * 1024 * 1024 * 1024;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/account/export", post(request))
        .route("/api/account/export/{link}", get(download))
        .layer(Extension(Arc::<Exports>::default()))
}

/// What a link stands for. The reader login cannot read names and addresses, so
/// they come from the signed-in session.
struct Ticket {
    user: String,
    account: Value,
    photos: bool,
    until: Instant,
}

struct Exports {
    /// By the digest of the link. An account has one link at a time.
    tickets: Mutex<HashMap<[u8; 32], Ticket>>,
    running: Mutex<HashSet<String>>,
    slots: Arc<Semaphore>,
}
impl Default for Exports {
    fn default() -> Self {
        Self {
            tickets: Mutex::default(),
            running: Mutex::default(),
            slots: Arc::new(Semaphore::new(AT_ONCE)),
        }
    }
}

#[derive(Debug, PartialEq)]
enum Refused {
    /// No such link for this account, or it is too old.
    Link,
    Running,
    Busy,
}
impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            Self::Link => (
                StatusCode::NOT_FOUND,
                "This download link has expired. Start again in Settings.",
            ),
            Self::Running => (
                StatusCode::CONFLICT,
                "Your data is already being downloaded. Wait until that is done.",
            ),
            Self::Busy => (
                StatusCode::SERVICE_UNAVAILABLE,
                "Too many people are downloading their data right now. Try again in a few minutes.",
            ),
        };
        ApiError::Web(status, message).into_response()
    }
}

/// Holds the account's turn and one of the slots until the archive is done.
struct Turn {
    exports: Arc<Exports>,
    user: String,
    _slot: OwnedSemaphorePermit,
}
impl Drop for Turn {
    fn drop(&mut self) {
        self.exports.running.lock().unwrap().remove(&self.user);
    }
}

impl Exports {
    fn free(&self, user: &str) -> Result<(), Refused> {
        if self.running.lock().unwrap().contains(user) {
            Err(Refused::Running)
        } else if self.slots.available_permits() == 0 {
            Err(Refused::Busy)
        } else {
            Ok(())
        }
    }

    fn issue(&self, user: &str, account: Value, photos: bool, now: Instant) -> String {
        let mut secret = [0; 32];
        OsRng.fill_bytes(&mut secret);
        let link = hex::encode(secret);
        let mut tickets = self.tickets.lock().unwrap();
        tickets.retain(|_, ticket| ticket.until > now && ticket.user != user);
        let ticket = Ticket {
            user: user.into(),
            account,
            photos,
            until: now + LINK_LIFE,
        };
        tickets.insert(Sha256::digest(&link).into(), ticket);
        link
    }

    /// Use up a link. One that is refused for another reason stays valid.
    fn redeem(
        self: &Arc<Self>,
        user: &str,
        link: &str,
        now: Instant,
    ) -> Result<(Ticket, Turn), Refused> {
        let digest: [u8; 32] = Sha256::digest(link).into();
        let mut tickets = self.tickets.lock().unwrap();
        if !tickets
            .get(&digest)
            .is_some_and(|ticket| ticket.user == user && ticket.until > now)
        {
            return Err(Refused::Link);
        }
        let mut running = self.running.lock().unwrap();
        if running.contains(user) {
            return Err(Refused::Running);
        }
        let slot = self
            .slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| Refused::Busy)?;
        running.insert(user.into());
        let turn = Turn {
            exports: self.clone(),
            user: user.into(),
            _slot: slot,
        };
        let ticket = tickets.remove(&digest).ok_or(Refused::Link)?;
        Ok((ticket, turn))
    }
}

async fn request(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(Account(account)): Extension<Account>,
    Extension(limits): Extension<Arc<Limits>>,
    Extension(exports): Extension<Arc<Exports>>,
    input: Input<false>,
) -> Result<Response, ApiError> {
    let photos = match input.fields.get("photos") {
        None => true,
        Some(Value::Bool(photos)) => *photos,
        _ => {
            return Err(ApiError::Web(
                StatusCode::BAD_REQUEST,
                "Invalid request data",
            ));
        }
    };
    if let Err(refused) = exports.free(&user.id) {
        return Ok(refused.into_response());
    }
    if photos {
        let bytes = build::photo_bytes(&pool, &user.id)
            .await
            .map_err(|e| ApiError::database(e, "Could not prepare your data"))?;
        if bytes > MAX_PHOTO_BYTES {
            return Err(ApiError::Web(
                StatusCode::PAYLOAD_TOO_LARGE,
                "Your photos are too large for one archive. Download your data without photos.",
            ));
        }
    }
    if let Some(wait) = limits.hit(Bucket::Export(user.id.clone())) {
        let mut response = Contract::Web.limited(wait);
        let message = format!(
            "You can download your data {EXPORTS_PER_DAY} times a day. Try again tomorrow."
        );
        *response.body_mut() = Body::from(json!({"error": message}).to_string());
        response.headers_mut().remove(header::CONTENT_LENGTH);
        return Ok(response);
    }
    let link = exports.issue(&user.id, account, photos, Instant::now());
    Ok(Json(json!({
        "url": format!("/api/account/export/{link}"),
        "expiresInSeconds": LINK_LIFE.as_secs(),
    }))
    .into_response())
}

async fn download(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
    Extension(exports): Extension<Arc<Exports>>,
    Path(link): Path<String>,
) -> Response {
    let (ticket, turn) = match exports.redeem(&user.id, &link, Instant::now()) {
        Ok(granted) => granted,
        Err(refused) => return refused.into_response(),
    };
    let (out, chunks) = tokio::sync::mpsc::channel(2);
    tokio::spawn(async move {
        let _turn = turn;
        build::run(pool, writer, ticket, out).await;
    });
    let name = format!(
        "attachment; filename=\"kamille-export-{}.zip\"",
        chrono::Utc::now().format("%Y-%m-%d")
    );
    (
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/zip"),
            ),
            (
                header::CONTENT_DISPOSITION,
                HeaderValue::try_from(name).expect("a date is a valid header"),
            ),
        ],
        Body::from_stream(ReceiverStream::new(chunks)),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exports() -> Arc<Exports> {
        Arc::default()
    }

    #[test]
    fn a_link_works_once_for_its_account_and_for_two_minutes() {
        let (exports, now) = (exports(), Instant::now());
        let link = exports.issue("own", json!({"name":"Own"}), false, now);
        assert_eq!(link.len(), 64);
        // Neither a stranger nor a guess uses it up.
        for (user, link) in [("other", link.as_str()), ("own", ""), ("own", "guess")] {
            assert_eq!(
                exports.redeem(user, link, now).err(),
                Some(Refused::Link),
                "{user} {link}"
            );
        }
        let (ticket, turn) = exports.redeem("own", &link, now).unwrap();
        assert_eq!((ticket.user.as_str(), ticket.photos), ("own", false));
        assert_eq!(ticket.account["name"], "Own");
        drop(turn);
        assert_eq!(exports.redeem("own", &link, now).err(), Some(Refused::Link));

        let link = exports.issue("own", Value::Null, true, now);
        let late = now + LINK_LIFE;
        assert_eq!(
            exports.redeem("own", &link, late).err(),
            Some(Refused::Link)
        );
        // A second link replaces the first, and old ones do not pile up.
        let first = exports.issue("own", Value::Null, true, now);
        let second = exports.issue("own", Value::Null, true, now);
        assert_eq!(
            exports.redeem("own", &first, now).err(),
            Some(Refused::Link)
        );
        assert!(exports.redeem("own", &second, now).is_ok());
        exports.issue("another", Value::Null, true, now);
        exports.issue("own", Value::Null, true, late);
        assert_eq!(exports.tickets.lock().unwrap().len(), 1);
    }

    #[test]
    fn one_archive_per_account_and_a_few_in_total() {
        let (exports, now) = (exports(), Instant::now());
        let start = |user: &str| {
            let link = exports.issue(user, Value::Null, true, now);
            exports.redeem(user, &link, now).map(|(_, turn)| turn)
        };
        let own = start("own").unwrap();
        assert_eq!(exports.free("own"), Err(Refused::Running));
        assert_eq!(start("own").err(), Some(Refused::Running));
        let other = start("other").unwrap();
        assert_eq!(exports.free("third"), Err(Refused::Busy));
        // A refused start keeps its link for the next try.
        let link = exports.issue("third", Value::Null, true, now);
        assert_eq!(
            exports.redeem("third", &link, now).err(),
            Some(Refused::Busy)
        );
        drop(own);
        let third = exports.redeem("third", &link, now).unwrap();
        assert_eq!(exports.free("own"), Err(Refused::Busy));
        drop((other, third));
        assert_eq!(exports.free("own"), Ok(()));
        assert!(exports.running.lock().unwrap().is_empty());
    }
}
