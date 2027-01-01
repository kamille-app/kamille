//! Move hidden pictures before removing deleted objects. The database owns
//! address selection and records destinations before any bytes leave the API.
use chrono::NaiveDateTime;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{future::Future, time::Duration};
use uuid::Uuid;

pub struct Copies {
    pub mime: &'static str,
    pub sizes: [i64; 3],
}
pub enum MoveFailure {
    Retry,
    Unreadable,
}
pub trait Store: Send + Sync + 'static {
    fn cover(&self, url: &str) -> impl Future<Output = Option<(Value, Vec<u8>)>> + Send;
    fn upload_cover(
        &self,
        key: &str,
        mime: &str,
        bytes: Vec<u8>,
    ) -> impl Future<Output = Option<Value>> + Send;
    fn bucket(&self) -> Option<String>;
    fn erase(&self, key: &str) -> impl Future<Output = bool> + Send;
    fn copy(
        &self,
        source: &str,
        next: &str,
    ) -> impl Future<Output = Result<Copies, MoveFailure>> + Send;
}

async fn finish_moves(
    db: &PgPool,
    store: &impl Store,
    bucket: &str,
) -> Result<(usize, usize), sqlx::Error> {
    let (mut moved, mut failed) = (0, 0);
    for _ in 0..50 {
        let Some((id, lease, source, next)) =
            sqlx::query_as::<_, (Uuid, NaiveDateTime, Option<String>, Option<String>)>(
                "SELECT * FROM public.kamille_worker_move_claim($1)",
            )
            .bind(bucket)
            .fetch_optional(db)
            .await?
        else {
            break;
        };
        let (Some(source), Some(next)) = (source, next) else {
            failed += 1;
            continue;
        };
        let result =
            tokio::time::timeout(Duration::from_secs(150), store.copy(&source, &next)).await;
        let info = match result {
            Ok(Ok(info)) => info,
            Ok(Err(MoveFailure::Unreadable)) => Copies {
                mime: "unreadable",
                sizes: [0; 3],
            },
            _ => {
                failed += 1;
                continue;
            }
        };
        let promoted = sqlx::query_scalar::<_, bool>(
            "SELECT public.kamille_worker_move_finish($1,$2,$3,$4,$5,$6,$7)",
        )
        .bind(id)
        .bind(lease)
        .bind(source)
        .bind(info.mime)
        .bind(info.sizes[0])
        .bind(info.sizes[1])
        .bind(info.sizes[2])
        .fetch_one(db)
        .await?;
        if promoted { moved += 1 } else { failed += 1 }
    }
    Ok((moved, failed))
}

/// The job without its queue, for the rehearsal of the website's photos.
#[cfg(feature = "queue-rehearsal")]
#[expect(clippy::result_unit_err, reason = "as every job")]
pub async fn rehearse(db: &PgPool, store: &impl Store) -> Result<Value, ()> {
    run(db, store).await
}
pub(super) async fn run(db: &PgPool, store: &impl Store) -> Result<Value, ()> {
    let bucket = store.bucket().filter(|b| !b.is_empty()).ok_or(())?;
    let (moved, not_moved) = finish_moves(db, store, &bucket).await.map_err(|_| ())?;
    let (mut erased, mut failed) = (0, 0);
    for _ in 0..200 {
        let Some((id, lease, objects)) =
            sqlx::query_as::<_, (Uuid, NaiveDateTime, Option<Vec<String>>)>(
                "SELECT * FROM public.kamille_worker_storage_claim($1)",
            )
            .bind(&bucket)
            .fetch_optional(db)
            .await
            .map_err(|_| ())?
        else {
            break;
        };
        let deleted = tokio::time::timeout(Duration::from_secs(240), async {
            let Some(keys) = objects else { return false };
            if keys.is_empty() {
                return false;
            }
            for key in keys {
                if !store.erase(&key).await {
                    return false;
                }
            }
            true
        })
        .await
        .unwrap_or(false);
        if sqlx::query_scalar::<_, bool>("SELECT public.kamille_worker_storage_finish($1,$2,$3)")
            .bind(id)
            .bind(lease)
            .bind(deleted)
            .fetch_one(db)
            .await
            .map_err(|_| ())?
        {
            erased += 1;
        } else {
            failed += 1
        }
    }
    let remaining =
        sqlx::query_scalar::<_, i64>("SELECT public.kamille_worker_storage_remaining()")
            .fetch_one(db)
            .await
            .map_err(|_| ())?;
    Ok(
        json!({"moved":moved,"notMoved":not_moved,"erased":erased,"failed":failed,"remaining":remaining}),
    )
}
