//! Imports that a request has left for the queue. Each has a lease, so that one which did not
//! get there is taken again later.
use kamille_platform::database::scalar;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

pub(super) struct Waiting {
    /// The same one again has the same id, also after a restart of the process.
    pub id: Uuid,
    pub job: String,
    pub data: Value,
    pub lease: Uuid,
}
fn field<'a>(ticket: &'a Value, name: &str) -> Result<&'a str, ()> {
    ticket[name].as_str().ok_or(())
}
async fn step(db: &PgPool, lease: Option<Uuid>) -> Result<Option<Value>, ()> {
    scalar("SELECT public.kamille_worker_import_dispatch($1,$2,$3)")
        .bind(true)
        .bind(true)
        .bind(lease)
        .fetch_one(db)
        .await
        .map_err(|_| ())
}
/// Takes the one that has waited the longest.
pub(super) async fn next(db: &PgPool) -> Result<Option<Waiting>, ()> {
    let Some(mut ticket) = step(db, None).await? else {
        return Ok(None);
    };
    let data = ticket["data"].take();
    let id = |name| field(&ticket, name)?.parse().map_err(|_| ());
    Ok(Some(Waiting {
        id: id("id")?,
        job: field(&ticket, "job")?.to_owned(),
        data,
        lease: id("lease")?,
    }))
}
/// It is in the queue.
pub(super) async fn handed_over(db: &PgPool, lease: Uuid) -> Result<(), ()> {
    step(db, Some(lease)).await.map(drop)
}
