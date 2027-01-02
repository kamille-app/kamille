//! How Hardcover is doing for an account.
use kamille_platform::{
    connections::{self, Connection},
    database::Error,
};
use sqlx::PgPool;

/// Nothing if Hardcover is not among the services of this server.
pub(crate) async fn hardcover(pool: &PgPool, user: &str) -> Result<Option<Connection>, Error> {
    let found = connections::connections(pool, user, &["hardcover"]).await?;
    Ok(found.into_iter().next())
}
