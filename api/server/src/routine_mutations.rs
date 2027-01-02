//! The app deletes a routine. One that comes from Hevy is left alone.
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    database::PREPARE,
    fitness_receipt::{Receipt, Refused, save},
    write_auth::VerifiedWrite,
};

/// What the database says about a routine or live workout that is to go.
pub(crate) fn removed(value: &Value) -> Option<Receipt> {
    let replayed = value["replayed"].as_bool()?;
    (*value == json!({"status":204,"result":null,"replayed":replayed}))
        .then(|| Receipt::read(value))?
}

fn read(value: Value) -> Option<Result<Receipt, Refused>> {
    if value == json!({"code":"unexecuted"}) {
        return Some(Err(Refused::Unexplained));
    }
    removed(&value).map(Ok)
}

pub(crate) async fn remove(
    pool: &PgPool,
    write: VerifiedWrite,
    id: Uuid,
    key: Uuid,
    hash: &str,
) -> Result<Receipt, Refused> {
    let change =
        sqlx::query_scalar("SELECT public.kamille_api_write_routine($1,$2,'delete',$3,NULL,$4,$5)")
            .bind(write.user_id)
            .bind(write.operation_id)
            .bind(id)
            .bind(key)
            .bind(hash)
            .persistent(*PREPARE);
    save(pool, change, read).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn success_requires_the_exact_receipt() {
        for replayed in [false, true] {
            let valid = json!({"status":204,"result":null,"replayed":replayed});
            let receipt = removed(&valid).unwrap();
            assert_eq!((receipt.status, receipt.replayed), (204, replayed));
            assert_eq!((receipt.id, receipt.export), (None, false));
            for field in valid.as_object().unwrap().keys() {
                let mut missing = valid.clone();
                missing.as_object_mut().unwrap().remove(field);
                assert!(removed(&missing).is_none());
            }
            for (field, bad) in [
                ("status", json!(200)),
                ("status", json!("204")),
                (
                    "result",
                    json!({"id":"7b99e94a-e9fd-5412-a882-9719e66841ce"}),
                ),
                ("replayed", json!(1)),
                ("extra", Value::Null),
                ("code", json!("unexecuted")),
            ] {
                let mut invalid = valid.clone();
                invalid[field] = bad;
                assert!(removed(&invalid).is_none());
            }
        }
    }

    #[test]
    fn only_the_exact_marker_says_that_nothing_was_changed() {
        assert_eq!(
            read(json!({"code":"unexecuted"})),
            Some(Err(Refused::Unexplained))
        );
        for bad in [
            Value::Null,
            json!({}),
            json!({"code":"unexecuted","extra":null}),
            json!({"code":"not_found"}),
            json!({"unexecuted":true}),
        ] {
            assert_eq!(read(bad), None);
        }
    }
}
