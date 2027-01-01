//! What the server attaches to a request. Handlers find each value by its type,
//! so there must be only one of each.
use sqlx::PgPool;

/// The connections for changes, if this server makes any.
#[derive(Clone)]
pub struct Writer(pub Option<PgPool>);

/// The session of a request to `/api/v1`.
#[derive(Clone)]
pub struct AppSession {
    id: String,
    signed_in_at: i64,
}
impl AppSession {
    /// Only the server's sign-in check may call this. `scripts/crate-layers.py`
    /// refuses it anywhere else.
    pub fn after_sign_in(id: String, signed_in_at: i64) -> Self {
        Self { id, signed_in_at }
    }

    /// A session that nobody signed in to, for a test of what comes after the
    /// sign-in check.
    #[cfg(feature = "test-sessions")]
    pub fn for_tests() -> Self {
        Self::after_sign_in("test-session".into(), 0)
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// In milliseconds.
    pub fn signed_in_at(&self) -> i64 {
        self.signed_in_at
    }
}

/// The session behind a request of the website.
#[derive(Clone)]
pub struct SignIn {
    id: String,
    until: i64,
}
impl SignIn {
    /// Only the server's sign-in check may call this, as with `AppSession`.
    pub fn after_sign_in(id: String, until: i64) -> Self {
        Self { id, until }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    /// Until when the sign-in counts as recent, in milliseconds.
    pub fn until(&self) -> i64 {
        self.until
    }
}
