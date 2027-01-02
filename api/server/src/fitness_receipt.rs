//! How a change of the app in fitness ends. The database keeps the app's Idempotency-Key
//! with what the change did, and answers in JSON. It is read here, and is a type from then on.
use crate::database::{BUSY, state};
use serde_json::Value;
use sqlx::{PgPool, Postgres, postgres::PgArguments, query::QueryScalar};
use uuid::Uuid;

/// What was saved, now or by an earlier request with the same key.
#[derive(Debug, PartialEq)]
pub(crate) struct Receipt {
    /// The HTTP status of the first answer: 200, 201 or 204.
    pub(crate) status: u16,
    pub(crate) id: Option<Uuid>,
    pub(crate) replayed: bool,
    /// The workout still has to go to Hevy.
    pub(crate) export: bool,
}

impl Receipt {
    /// Nothing for an answer of another form.
    pub(crate) fn read(value: &Value) -> Option<Self> {
        Some(Self {
            status: value["status"]
                .as_u64()
                .and_then(|s| u16::try_from(s).ok())
                .filter(|s| matches!(s, 200 | 201 | 204))?,
            id: value["result"]["id"].as_str().and_then(crate::parse_uuid),
            replayed: value["replayed"].as_bool()?,
            export: value["hevyExport"] == true,
        })
    }
}

/// Why nothing was saved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Refused {
    /// The database does not say why. Whoever asked has to find out.
    Unexplained,
    NotFound,
    IdTaken,
    NameTaken,
    /// An exercise of the catalog or from Hevy.
    ReadOnly,
    /// A routine from Hevy.
    HevyLocked,
    /// The key belongs to another request.
    KeyReused,
    /// The operation was used before.
    Repeated,
    Invalid,
    /// The database had no time. Waiting may help.
    Busy,
    Failed,
}

impl Refused {
    /// By the SQLSTATE of the functions that save.
    fn of(state: Option<&str>) -> Self {
        match state {
            Some("K0001") => Self::Repeated,
            Some("K0002") => Self::KeyReused,
            Some("K0003") => Self::IdTaken,
            Some("K0004") => Self::NotFound,
            Some("K0008") => Self::NameTaken,
            Some("K0009") => Self::ReadOnly,
            Some("22023") => Self::Invalid,
            Some(BUSY) => Self::Busy,
            _ => {
                tracing::error!(
                    sql_state = state.unwrap_or("unavailable"),
                    "a fitness change failed"
                );
                Self::Failed
            }
        }
    }
}

impl From<sqlx::Error> for Refused {
    fn from(error: sqlx::Error) -> Self {
        Self::of(state(&error).as_deref())
    }
}

/// Makes one change in a transaction of its own. `read` says what the answer of the database
/// means, and nothing for one that it does not know. Then the change is taken back.
pub(crate) async fn save(
    pool: &PgPool,
    change: QueryScalar<'_, Postgres, Value, PgArguments>,
    read: impl FnOnce(Value) -> Option<Result<Receipt, Refused>>,
) -> Result<Receipt, Refused> {
    let mut tx = pool.begin().await?;
    let value = match change.fetch_one(&mut *tx).await {
        Ok(value) => value,
        Err(error) => {
            let state = state(&error);
            return Err(Refused::of(tx.rollback().await.ok().and(state).as_deref()));
        }
    };
    let Some(result) = read(value) else {
        let _ = tx.rollback().await;
        return Err(Refused::of(None));
    };
    // "Nothing was changed" is committed too, so that this operation is used up. It is
    // said only after the commit, because before nobody knows how that ends.
    tx.commit().await?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_receipt_has_a_known_status_and_says_if_it_is_a_repeat() {
        let id = "7b99e94a-e9fd-4412-a882-9719e66841ce";
        let done = json!({"status":201,"result":{"id":id},"replayed":false,"hevyExport":true});
        let read = Receipt::read(&done).unwrap();
        assert_eq!(
            (read.status, read.replayed, read.export),
            (201, false, true)
        );
        assert_eq!(read.id, crate::parse_uuid(id));
        let gone = json!({"status":204,"result":null,"replayed":true});
        let read = Receipt::read(&gone).unwrap();
        assert_eq!(
            (read.status, read.replayed, read.export),
            (204, true, false)
        );
        assert_eq!(read.id, None);
        for (field, bad) in [
            ("status", json!(202)),
            ("status", json!("201")),
            ("status", Value::Null),
            ("replayed", json!(1)),
            ("replayed", Value::Null),
        ] {
            let mut other = done.clone();
            other[field] = bad;
            assert_eq!(Receipt::read(&other), None, "{other}");
        }
        assert_eq!(Receipt::read(&json!({"code":"unexecuted"})), None);
    }

    #[test]
    fn only_known_sql_states_have_a_reason_of_their_own() {
        for (state, reason) in [
            (Some("K0001"), Refused::Repeated),
            (Some("K0002"), Refused::KeyReused),
            (Some("K0003"), Refused::IdTaken),
            (Some("K0004"), Refused::NotFound),
            (Some("K0008"), Refused::NameTaken),
            (Some("K0009"), Refused::ReadOnly),
            (Some("22023"), Refused::Invalid),
            (Some(BUSY), Refused::Busy),
            (Some("K0007"), Refused::Failed),
            (Some("23505"), Refused::Failed),
            (None, Refused::Failed),
        ] {
            assert_eq!(Refused::of(state), reason);
        }
    }

    #[tokio::test]
    async fn without_a_database_nothing_is_saved() {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/offline").unwrap();
        pool.close().await;
        let result = save(&pool, sqlx::query_scalar("SELECT 'null'::jsonb"), |_| {
            panic!("there is no answer to read")
        });
        assert_eq!(result.await, Err(Refused::Failed));
    }
}
