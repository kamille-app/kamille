//! What the server attaches to a request. Handlers find each value by its type,
//! so there must be only one of each.
use sqlx::PgPool;

/// The connections for changes, if this server makes any.
#[derive(Clone)]
pub struct Writer(pub Option<PgPool>);

/// The session of a request to `/api/v1`.
#[derive(Clone)]
pub struct AppSession {
    pub id: String,
    pub signed_in_at: i64,
}

/// The session behind a request of the website.
#[derive(Clone)]
pub struct SignIn {
    pub id: String,
    /// Until when the sign-in counts as recent, in milliseconds.
    pub until: i64,
}
