//! What is known about books, films and shows, whoever has them on a shelf. Requests to
//! Hardcover and TMDB write it, through a pool that may change only that.
use crate::database::{self, scalar};
use sqlx::PgPool;

/// The pool of the worker. A handler passes it on, and the SQL functions that it may call
/// belong to books and to watching.
#[derive(Clone)]
pub struct Catalogue(PgPool);

impl Catalogue {
    pub fn new(db: PgPool) -> Self {
        Self(db)
    }

    pub fn db(&self) -> &PgPool {
        &self.0
    }
}

#[derive(Debug)]
pub enum Error {
    Unavailable,
    /// The provider, or its limit.
    Busy,
    /// The database was busy. Only the catalogue is written here, so this can be
    /// asked again.
    Waited,
    Missing,
}
impl From<()> for Error {
    fn from(_: ()) -> Self {
        Self::Unavailable
    }
}
impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        match database::state(&error).as_deref() {
            Some(database::BUSY) => Self::Waited,
            _ => Self::Unavailable,
        }
    }
}

/// Whether the worker here takes the jobs for books, or for films and shows.
pub fn enabled(books: bool) -> bool {
    let on = |name| std::env::var(name).as_deref() == Ok("1");
    on("KAMILLE_RUST_JOBS")
        && on(if books {
            "KAMILLE_RUST_BOOK_IMPORTS"
        } else {
            "KAMILLE_RUST_LETTERBOXD"
        })
}

/// Whether an account has to connect Hardcover again before it can search there. Nothing
/// without a connection.
pub async fn needs_reconnect(pool: &PgPool, user: &str) -> sqlx::Result<Option<bool>> {
    scalar("SELECT needs_reconnect FROM public.kamille_api_book_connection WHERE user_id=$1")
        .bind(user)
        .fetch_optional(pool)
        .await
}

/// How many seconds to leave a provider of the catalogue alone after it refused a request
/// with this status and `Retry-After`.
pub fn cooldown(status: u16, retry: Option<&str>) -> i32 {
    let seconds = retry
        .and_then(|s| {
            s.parse::<u64>().ok().or_else(|| {
                let date = chrono::DateTime::parse_from_rfc2822(s).ok()?;
                u64::try_from(date.timestamp() - chrono::Utc::now().timestamp()).ok()
            })
        })
        .unwrap_or(0);
    let floor = match status {
        401 | 403 => 21600,
        429 => 1800,
        _ => 300,
    };
    seconds.clamp(floor, 2592000) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_provider_can_ask_for_more_time_but_not_for_less() {
        assert_eq!(cooldown(429, Some("2000")), 2000);
        assert_eq!(cooldown(429, Some("5")), 1800);
        assert_eq!(cooldown(403, None), 21600);
        assert_eq!(cooldown(500, Some("90000000")), 2592000);
    }
}
