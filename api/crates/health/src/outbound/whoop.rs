//! The WHOOP days in the database.
use kamille_platform::database::{Error, scalar};
use serde_json::Value;
use sqlx::PgPool;

/// What an assistant asks with its token, of which `hash` is the digest.
pub(crate) async fn ask(writer: &PgPool, hash: &str, sent: &Value) -> Result<Value, Error> {
    let days = scalar("SELECT public.kamille_api_connector_whoop($1,$2)");
    Ok(days.bind(hash).bind(sent).fetch_one(writer).await?)
}
