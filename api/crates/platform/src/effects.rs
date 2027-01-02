//! Small work that a request leaves for the worker, for one account.
use crate::database::command;
use sqlx::PgExecutor;
use uuid::Uuid;

/// What the worker should do. `jobs/effects.rs` in the server does it.
#[derive(Clone, Copy, Debug)]
pub enum Effect {
    /// Send the number of unread notifications to the phones.
    Badge,
    /// Somebody has opened their tasks, so look what is new in Todoist.
    TodoistOpened,
    /// Todoist says that something has changed there.
    TodoistChanged,
}

impl Effect {
    /// Its name in the table `kamille_api_effects`, which takes no other.
    const fn name(self) -> &'static str {
        match self {
            Self::Badge => "badge",
            Self::TodoistOpened => "todoist-open",
            Self::TodoistChanged => "todoist-hook",
        }
    }
}

/// Leaves it in the transaction of a change, if `db` is one. If the same is still waiting for
/// this account, it stays one.
pub async fn queue(db: impl PgExecutor<'_>, user: &str, effect: Effect) -> sqlx::Result<()> {
    // It always answers that it is queued, or fails.
    command("SELECT public.kamille_api_enqueue($1,$2,$3)")
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(effect.name())
        .execute(db)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    mod database {
        use super::super::*;
        use std::env;

        #[tokio::test]
        #[ignore = "needs the database of api/parity/ci.sh"]
        async fn the_table_takes_every_effect() {
            let password = env::var("READER_PARITY_DB_PASSWORD").unwrap();
            let port = env::var("PARITY_DB_PORT").unwrap();
            let url = format!(
                "postgres://kamille_parity_reader:{password}@127.0.0.1:{port}/kamille_api_test"
            );
            let pool = sqlx::PgPool::connect(&url).await.unwrap();
            let allowed: String = sqlx::query_scalar(
                "SELECT pg_get_constraintdef(oid) FROM pg_constraint
                  WHERE conrelid='public.kamille_api_effects'::regclass AND contype='c'",
            )
            .fetch_one(&pool)
            .await
            .unwrap();
            for effect in [Effect::Badge, Effect::TodoistOpened, Effect::TodoistChanged] {
                let name = format!("'{}'", effect.name());
                assert!(allowed.contains(&name), "{effect:?}: {allowed}");
            }
        }
    }
}
