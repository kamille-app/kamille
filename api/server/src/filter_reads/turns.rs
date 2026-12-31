//! One filter view at a time per account, and a few finished ones that their
//! clients are still reading.
use axum::{
    Json,
    body::{Body, Bytes},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::json;
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    time::timeout,
};

/// How long a view waits for the account's others, in seconds.
const WAIT: u64 = 5;
/// The views of an account that are being made or read. More than one, so that
/// a large view on a slow connection does not hold up the next.
const UNREAD: usize = 3;

struct Lane {
    making: Arc<Semaphore>,
    unread: Arc<Semaphore>,
}

#[derive(Default)]
struct Turns(Mutex<HashMap<String, Arc<Lane>>>);

pub(super) struct Turn {
    _making: OwnedSemaphorePermit,
    unread: Unread,
}

/// Keeps the account's lane in the map for as long as something is in it.
struct Unread {
    _permit: OwnedSemaphorePermit,
    _lane: Arc<Lane>,
}

struct Reply {
    body: Vec<u8>,
    _unread: Unread,
}

impl AsRef<[u8]> for Reply {
    fn as_ref(&self) -> &[u8] {
        &self.body
    }
}

impl Turns {
    async fn take(&self, owner: &str, wait: Duration) -> Option<Turn> {
        let lane = {
            let mut lanes = self.0.lock().unwrap();
            // A lane that only this map knows has nobody in it or waiting.
            if lanes.len() >= 1024 && !lanes.contains_key(owner) {
                lanes.retain(|_, lane| Arc::strong_count(lane) > 1);
            }
            let lane = lanes.entry(owner.to_owned()).or_insert_with(|| {
                Arc::new(Lane {
                    making: Arc::new(Semaphore::new(1)),
                    unread: Arc::new(Semaphore::new(UNREAD)),
                })
            });
            lane.clone()
        };
        timeout(wait, async {
            Some(Turn {
                unread: Unread {
                    _permit: lane.unread.clone().acquire_owned().await.ok()?,
                    _lane: lane.clone(),
                },
                _making: lane.making.clone().acquire_owned().await.ok()?,
            })
        })
        .await
        .ok()?
    }
}

impl Turn {
    /// The next view can be made now. This one counts until its bytes have
    /// been written to the client, or the client has gone.
    pub(super) fn reply(self, body: Vec<u8>) -> Response {
        let bytes = Bytes::from_owner(Reply {
            body,
            _unread: self.unread,
        });
        (
            [(header::CONTENT_TYPE, "application/json")],
            Body::from(bytes),
        )
            .into_response()
    }
}

pub(super) async fn take(owner: &str) -> Option<Turn> {
    static TURNS: LazyLock<Turns> = LazyLock::new(Default::default);
    TURNS.take(owner, Duration::from_secs(WAIT)).await
}

pub(super) fn busy(mobile: bool) -> Response {
    let message = "Your other filters are still loading. Try again in a moment.";
    let error = if mobile {
        json!({"error":{"code":"rate_limited","message":message}})
    } else {
        json!({"error":message})
    };
    (
        StatusCode::TOO_MANY_REQUESTS,
        [(header::RETRY_AFTER, WAIT)],
        Json(error),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_secs(5);
    const SHORT: Duration = Duration::from_millis(20);

    #[tokio::test]
    async fn one_view_is_made_and_three_are_read_at_a_time() {
        let turns = Turns::default();
        let first = turns.take("a", LONG).await.unwrap();
        assert!(turns.take("a", SHORT).await.is_none());
        assert!(turns.take("b", SHORT).await.is_some());

        let mut replies = vec![first.reply(b"{}".to_vec())];
        for _ in 1..UNREAD {
            replies.push(turns.take("a", LONG).await.unwrap().reply(b"{}".to_vec()));
        }
        assert!(turns.take("a", SHORT).await.is_none());
        // Reading one makes room, and so does a client that goes away.
        let read = axum::body::to_bytes(replies.pop().unwrap().into_body(), 10).await;
        assert_eq!(read.unwrap(), "{}");
        let next = turns.take("a", LONG).await.unwrap();
        drop(next);
        drop(replies.pop());
        assert!(turns.take("a", LONG).await.is_some());
    }

    #[tokio::test]
    async fn empty_lanes_are_not_kept() {
        let turns = Turns::default();
        let unread = turns
            .take("busy", SHORT)
            .await
            .unwrap()
            .reply(b"{}".to_vec());
        for i in 0..1100 {
            drop(turns.take(&i.to_string(), SHORT).await.unwrap());
        }
        let lanes = turns.0.lock().unwrap();
        assert!(lanes.len() <= 1024 && lanes.contains_key("busy"));
        drop(unread);
    }
}
