//! The app discards the live workout.
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    database::PREPARE,
    fitness_receipt::{Receipt, Refused, save},
    routine_mutations::removed,
    write_auth::VerifiedWrite,
};

pub(crate) async fn discard(
    pool: &PgPool,
    write: VerifiedWrite,
    id: Uuid,
    key: Uuid,
    hash: &str,
) -> Result<Receipt, Refused> {
    // A saved workout can have one of these, but never a live one.
    if id.is_nil() || id.is_max() {
        return Err(Refused::Invalid);
    }
    let change =
        sqlx::query_scalar("SELECT public.kamille_api_delete_workout($1,$2,'live',$3,$4,$5)")
            .bind(write.user_id)
            .bind(write.operation_id)
            .bind(id)
            .bind(key)
            .bind(hash)
            .persistent(*PREPARE);
    save(pool, change, |value| removed(&value).map(Ok)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_id_that_nobody_can_have_never_reaches_the_database() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let id = crate::parse_uuid("7b99e94a-e9fd-5412-a882-9719e66841ce").unwrap();
        for (id, reason) in [
            (Uuid::nil(), Refused::Invalid),
            (Uuid::max(), Refused::Invalid),
            (id, Refused::Failed),
        ] {
            let write = VerifiedWrite {
                user_id: "fixture".into(),
                operation_id: id,
            };
            let result = discard(&pool, write, id, id, &"a9".repeat(32)).await;
            assert_eq!(result, Err(reason));
        }
    }
}
