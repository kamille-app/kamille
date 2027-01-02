//! What the phone sent from Apple Health, in the database.
use crate::core::phone::{Connection, Erased, Summary};
use chrono::{DateTime, Utc};
use kamille_platform::database::{Error, log, record, scalar, waited_for};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

type Row = (Uuid, DateTime<Utc>, Option<DateTime<Utc>>, i64, i64, Value);

/// The phone of an account, if it is connected.
pub(crate) async fn connection(pool: &PgPool, user: &str) -> Result<Option<Connection>, Error> {
    let row = record::<Row>(
        "SELECT public_id, connected_at, last_batch_at, sample_count, stored_bytes, types
           FROM public.kamille_api_apple_health WHERE user_id = $1",
    );
    let row = row.bind(user).fetch_optional(pool).await?;
    Ok(row.map(
        |(id, connected, last_batch, samples, bytes, types)| Connection {
            id,
            connected,
            last_batch,
            samples,
            bytes,
            types,
        },
    ))
}

/// The part of it for the website, which never needs the ID of the connection or the types.
pub(crate) async fn summary(pool: &PgPool, user: &str) -> Result<Option<Summary>, Error> {
    let row = record::<(Option<DateTime<Utc>>, i64)>(
        "SELECT last_batch_at, sample_count FROM public.kamille_api_apple_health WHERE user_id = $1",
    );
    let row = row.bind(user).fetch_optional(pool).await?;
    Ok(row.map(|(last_batch, samples)| Summary {
        last_batch,
        samples,
    }))
}

/// Connect the phone. One that is connected stays as it is.
pub(crate) async fn connect(writer: &PgPool, user: &str) -> Result<(), Error> {
    let sql = "SELECT public.kamille_api_connect_health($1,$2)";
    change(writer, user, sql, "connected").await
}

/// Disconnect the phone, if it is connected. A job erases what it sent.
pub(crate) async fn disconnect(writer: &PgPool, user: &str) -> Result<(), Error> {
    let sql = "SELECT public.kamille_api_disconnect_health($1,$2)";
    change(writer, user, sql, "disconnected").await
}

async fn change(writer: &PgPool, user: &str, sql: &str, done: &str) -> Result<(), Error> {
    let answer = scalar::<Value>(sql).bind(user).bind(Uuid::new_v4());
    let answer = answer.fetch_one(writer).await?;
    if answer == json!({done: true}) {
        Ok(())
    } else {
        Err(Error::Unusable)
    }
}

/// Store a batch, all of it or nothing. The answer counts what it changed, or has the code
/// of a refusal. There is none if the database ended the statement because it took too long.
/// Most likely that is the size of the batch, and then waiting does not help. A batch that
/// waited almost as long as it may for another one, and then had no time left, ends here too.
pub(crate) async fn store(
    writer: &PgPool,
    user: &str,
    connection: Uuid,
    data: Value,
) -> Result<Option<Value>, Error> {
    let stored = scalar("SELECT public.kamille_api_health_batch($1,$2,$3,$4)")
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(connection)
        .bind(data)
        .fetch_one(writer)
        .await;
    unless_too_long(stored)
}
fn unless_too_long(stored: sqlx::Result<Value>) -> Result<Option<Value>, Error> {
    match stored {
        Err(error) if waited_for(&error) == Some("statement") => {
            log(&error);
            Ok(None)
        }
        stored => Ok(Some(stored?)),
    }
}

/// Erase a part of what disconnected phones sent. Nothing is left if there is no answer.
pub(crate) async fn erase(worker: &PgPool) -> Result<Option<Erased>, Error> {
    let part = record::<(i32, i32, bool)>(
        "SELECT samples, connections, failed FROM public.kamille_worker_erase_health()",
    );
    let part = part.fetch_optional(worker).await?;
    Ok(part.map(|(samples, connections, failed)| Erased {
        samples,
        connections,
        failed,
    }))
}

#[cfg(test)]
mod database;
