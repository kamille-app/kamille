use super::client::{Error, Token};
use crate::database::PREPARE;
use kamille_api::todoist_stats::parse;
pub(super) use kamille_api::todoist_stats::{items, merge, monday, reached};
use kamille_platform::outside;
use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;
pub(super) async fn save(
    pool: &PgPool,
    user: &str,
    credential: Uuid,
    merge: impl FnOnce(&Value) -> Value,
) -> Result<Value, Error> {
    let mut tx = pool.begin().await?;
    let run = |value: Option<&Value>| {
        sqlx::query_scalar::<_, Option<Value>>(
            "SELECT public.kamille_api_todoist_stats($1,$2,$3,$4)",
        )
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(credential)
        .bind(value.cloned())
        .persistent(*PREPARE)
    };
    let before = run(None)
        .fetch_one(&mut *tx)
        .await?
        .ok_or(Error::Reconnect)?;
    let data = merge(&before);
    let saved = run(Some(&data))
        .fetch_one(&mut *tx)
        .await?
        .ok_or(Error::Reconnect)?;
    if saved["saved"] != true {
        return Err(Error::Unreachable);
    }
    tx.commit().await?;
    Ok(data)
}

pub(super) async fn refresh(pool: &PgPool, user: &str, mut token: Token) -> Result<Value, Error> {
    let raw = token
        .request(pool, user, |c| {
            c.get(outside::service(
                "https://api.todoist.com/api/v1/tasks/completed/stats",
            ))
        })
        .await?;
    let mut stats = parse(&raw).ok_or(Error::Unreachable)?;
    save(pool, user, token.id, |old| {
        stats["weekLog"] = merge(&old["weekLog"], &stats);
        stats
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn week_history_preserves_goals_and_maps_sunday_to_next_monday() {
        let raw = json!({"karma":100.5,"week_items":[
            {"from":"2026-12-27","to":"2027-01-02","total_completed":4,"items":[{"id":5,"completed":2}]},
            {"from":"2026-12-20","to":"2026-12-26","total_completed":7}
        ],"goals":{"weekly_goal":12,"max_weekly_streak":{"start":"2026-12-20","end":"2026-12-26","count":1}}});
        let stats = parse(&raw).unwrap();
        assert_eq!(stats["karma"], 101);
        assert_eq!(stats["weeks"][1]["byProject"][0]["remoteProjectId"], "5");
        let old = json!({"weeks":[{"week":"2026-12-21","goal":6,"completed":4}]});
        let log = merge(&old, &stats);
        assert_eq!(log["weeks"][0]["goal"], 6);
        assert_eq!(log["weeks"][1]["week"], "2026-12-28");
        assert_eq!(log["weeks"][1]["goal"], 12);
        assert!(reached(&stats, "2026-12-21".parse().unwrap()));
        assert!(!reached(&stats, "2026-12-28".parse().unwrap()));
        assert!(parse(&json!({"karma":"invalid"})).is_none());
    }
}
