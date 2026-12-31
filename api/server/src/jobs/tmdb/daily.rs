use super::{date, fetch, id, num, path, text};
use bullmq::Queue;
use chrono::NaiveDateTime;
use kamille_platform::settings::{self, Tmdb};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{collections::BTreeMap, time::Duration};
use tokio::time::{Instant, sleep, timeout};
use uuid::Uuid;

pub(super) fn parse_season(raw: &Value, expected: i32) -> Option<Value> {
    if num(&raw["season_number"]).is_some_and(|n| n != expected) {
        return None;
    }
    let mut episodes = BTreeMap::new();
    for row in raw["episodes"].as_array()? {
        if num(&row["season_number"]).is_some_and(|n| n != expected) {
            return None;
        }
        if let Some(n) = id(&row["episode_number"]) {
            episodes.insert(
                n,
                json!({
                  "tmdb_id":id(&row["id"]),"episode_number":n,"name":text(&row["name"],300),
                  "air_date":date(&row["air_date"]),"runtime_minutes":num(&row["runtime"])
                }),
            );
        }
    }
    Some(json!({
        "episode_count":num(&raw["episode_count"]).unwrap_or(episodes.len() as i32),
        "tmdb_id":id(&raw["id"]),"season_number":expected,"name":text(&raw["name"],200),
        "air_date":date(&raw["air_date"]),"poster_path":path(&raw["poster_path"]),
        "episodes":episodes.into_values().collect::<Vec<_>>()
    }))
}
async fn images(db: &PgPool, access: &Tmdb) -> Result<(), ()> {
    let stamp = sqlx::query_scalar::<_, NaiveDateTime>("SELECT timezone('utc',clock_timestamp())")
        .fetch_one(db)
        .await
        .map_err(|_| ())?;
    let (Some(raw), _, _) = super::get("configuration", access).await? else {
        return Err(());
    };
    let images = &raw["images"];
    let base = images["secure_base_url"].as_str().ok_or(())?;
    if base.trim_end_matches('/') != "https://image.tmdb.org/t/p" {
        return Err(());
    }
    let sizes = |key: &str| {
        images[key]
            .as_array()
            .map(|a| {
                json!(
                    a.iter()
                        .filter_map(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                )
            })
            .ok_or(())
    };
    sqlx::query("SELECT public.kamille_worker_tmdb_images($1,$2,$3,$4)")
        .bind("https://image.tmdb.org/t/p/")
        .bind(sizes("poster_sizes")?)
        .bind(sizes("backdrop_sizes")?)
        .bind(stamp)
        .execute(db)
        .await
        .map_err(|_| ())?;
    Ok(())
}

#[derive(Default)]
struct Changes {
    refreshed: i32,
    failed: i32,
    blanked: i32,
    paused: bool,
}

async fn refresh(
    db: &PgPool,
    ticket: &Value,
    access: Option<&Tmdb>,
    counts: &mut Changes,
    until: Instant,
) -> Result<(), ()> {
    let title: Uuid = ticket["id"].as_str().ok_or(())?.parse().map_err(|_| ())?;
    let stamp: NaiveDateTime = serde_json::from_value(ticket["stamp"].clone()).map_err(|_| ())?;
    let mut changed = false;
    if ticket["detail"] == true || access.is_none() {
        let (data, outcome, _) = if let Some(access) = access {
            sleep(Duration::from_millis(250)).await;
            fetch(ticket, access).await.unwrap_or((None, "failed", 300))
        } else {
            (None, "failed", 0)
        };
        counts.paused = outcome == "refusal";
        let result =
            sqlx::query_scalar::<_, i32>("SELECT public.kamille_worker_catalog_screen($1,$2,$3)")
                .bind(ticket)
                .bind(data)
                .bind(outcome)
                .fetch_one(db)
                .await
                .map_err(|_| ())?;
        if result < 0 {
            counts.blanked += 1;
            return Ok(());
        }
        if access.is_none() {
            return Ok(());
        }
        if outcome != "ok" {
            counts.failed += 1;
            return Ok(());
        }
        changed = result == 1;
    }
    let mut failed = false;
    if let Some(access) = access
        && ticket["kind"] == "tv"
    {
        let series = id(&ticket["tmdb"]).ok_or(())?;
        let statement = if ticket["follow"] == true {
            "SELECT public.kamille_worker_follow_seasons($1,$2)"
        } else {
            "SELECT public.kamille_worker_seasons($1,$2)"
        };
        let due = sqlx::query_scalar::<_, Vec<i32>>(statement)
            .bind(title)
            .bind(stamp)
            .fetch_one(db)
            .await
            .map_err(|_| ())?;
        for n in due {
            if Instant::now() >= until {
                break;
            }
            sleep(Duration::from_millis(250)).await;
            let (body, status, _) =
                super::get(&format!("tv/{series}/season/{n}?language=en-US"), access)
                    .await
                    .unwrap_or((None, "failed", 300));
            let details = body.as_ref().and_then(|b| parse_season(b, n));
            counts.paused = status == "refusal";
            let updated =
                sqlx::query_scalar::<_, bool>("SELECT public.kamille_worker_season($1,$2,$3,$4)")
                    .bind(title)
                    .bind(n)
                    .bind(stamp)
                    .bind(&details)
                    .fetch_one(db)
                    .await
                    .map_err(|_| ())?;
            if details.is_some() {
                changed |= updated
            } else if updated {
                counts.blanked += 1;
                return Ok(());
            } else {
                failed = true
            }
            if counts.paused {
                break;
            }
        }
    }
    if changed {
        counts.refreshed += 1
    } else if failed {
        counts.failed += 1
    }
    Ok(())
}

/// An interrupted read is safe to retry after its lease. The next watchlist
/// page can enqueue the same title, so recheck freshness on every claim.
pub(in crate::jobs) async fn watchlist(db: &PgPool) -> Result<bool, ()> {
    let Some(claim) =
        sqlx::query_scalar::<_, Option<Value>>("SELECT public.kamille_worker_watch_claim()")
            .fetch_one(db)
            .await
            .map_err(|_| ())?
    else {
        return Ok(false);
    };
    let job: Uuid = serde_json::from_value(claim["job"].clone()).map_err(|_| ())?;
    let lease: Uuid = serde_json::from_value(claim["lease"].clone()).map_err(|_| ())?;
    let ticket = &claim["ticket"];
    let access = settings::tmdb();
    if ticket["images"] == true {
        if let Some(access) = &access {
            images(db, access).await?;
        }
    } else if !ticket.is_null() {
        let until = Instant::now() + Duration::from_secs(90);
        let mut counts = Changes::default();
        tokio::time::timeout_at(
            until,
            refresh(db, ticket, access.as_ref(), &mut counts, until),
        )
        .await
        .map_err(|_| ())??;
        if counts.paused {
            return Err(());
        }
    }
    sqlx::query_scalar::<_, bool>("SELECT public.kamille_worker_watch_ack($1,$2)")
        .bind(job)
        .bind(lease)
        .fetch_one(db)
        .await
        .map_err(|_| ())
}

pub(in crate::jobs) async fn run(db: &PgPool, push: &Queue, send: bool) -> Result<Value, ()> {
    let alerts =
        sqlx::query_scalar::<_, Value>("SELECT * FROM public.kamille_worker_expired_imports($1)")
            .bind(send)
            .fetch_all(db)
            .await
            .map_err(|_| ())?;
    for item in alerts {
        if !matches!(
            timeout(
                Duration::from_secs(2),
                super::super::social::alert(push, &item)
            )
            .await,
            Ok(Ok(()))
        ) {
            tracing::warn!("could not enqueue import notification");
        }
    }
    let batch = sqlx::query_scalar::<_, Value>("SELECT public.kamille_worker_screen_sweep()")
        .fetch_one(db)
        .await
        .map_err(|_| ())?;
    let access = settings::tmdb();
    let mut counts = Changes::default();
    let until = Instant::now() + Duration::from_secs(180);
    for ticket in batch["titles"].as_array().ok_or(())? {
        if counts.paused || Instant::now() >= until {
            break;
        }
        if refresh(db, ticket, access.as_ref(), &mut counts, until)
            .await
            .is_err()
        {
            counts.failed += 1
        }
    }
    if !counts.paused
        && let Some(access) = &access
        && images(db, access).await.is_err()
    {
        tracing::warn!("TMDB image configuration unavailable")
    }
    Ok(
        json!({"deleted":batch["deleted"],"pruned":batch["pruned"],"failed":counts.failed,"refreshed":counts.refreshed,"blanked":counts.blanked}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mismatched_season_and_partial_page_do_not_replace_cached_episodes() {
        assert!(parse_season(&json!({"season_number":1}), 1).is_none());
        assert!(parse_season(&json!({"season_number":2,"episodes":[]}), 1).is_none());
        let parsed=parse_season(&json!({"season_number":0,"episodes":[{"episode_number":1},{"episode_number":1},{"episode_number":0}]}),0).unwrap();
        assert_eq!(parsed["episode_count"], 1);
    }
}
