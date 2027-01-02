//! What the server asks of this crate besides its routes, and what this crate asks of it.
use crate::core::history::{describe, name};
use kamille_platform::database::Error;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::pin::Pin;

pub type Answer<T> = Pin<Box<dyn Future<Output = Result<T, Error>> + Send>>;

/// What only other features know. The server passes it in with the routes, and also where
/// its own code calls `connections`: after a sync by hand, and after the app connected Hevy.
/// Each function gets a pool and the account.
#[derive(Clone, Copy)]
pub struct Asked {
    /// What disconnecting Strava erases. It gets the login that reads.
    pub erased_with_strava: fn(PgPool, String) -> Answer<Erased>,
    /// When a sync of Spotify can be asked for again, or nothing in it for now. Nothing at
    /// all without a connection. It gets the login that writes.
    pub next_sync_of_spotify: fn(PgPool, String) -> Answer<Option<Option<String>>>,
}

pub struct Erased {
    pub workouts: i64,
    /// Those of them that the person or Strava deleted before.
    pub deleted: i64,
    pub photos: i64,
}
impl Erased {
    pub(crate) fn shown(&self) -> Value {
        json!({"workoutCount":self.workouts,"deletedWorkoutCount":self.deleted,"photoCount":self.photos})
    }
}

/// The name of a service, whether it is connected or not.
pub fn service_name(slug: &str) -> Option<&'static str> {
    name(slug)
}

/// What a sync could not do, in words. `summary` is what the worker wrote about it.
pub fn sync_problems(summary: &Value, slug: &str) -> Option<String> {
    let summary: Vec<_> = serde_json::from_value(summary.clone()).ok()?;
    describe(&summary, name(slug).unwrap_or_default())?.1
}
