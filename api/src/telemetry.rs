//! Short-lived, non-sensitive service metrics for local monitoring.
use chrono::{SecondsFormat, Utc};
use serde_json::json;
use std::{env, time::Duration};
fn rss_kib(status: &str) -> Option<u64> {
    status
        .lines()
        .find_map(|s| s.strip_prefix("VmRSS:"))?
        .split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?
        .checked_mul(1024)
}
fn rss() -> Option<u64> {
    rss_kib(&std::fs::read_to_string("/proc/self/status").ok()?)
}
fn limit() -> Option<u64> {
    env::var("MEMORY_LIMIT_MB")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .and_then(|n| n.checked_mul(1 << 20))
        .filter(|n| *n > 0)
        .or_else(|| {
            [
                "/sys/fs/cgroup/memory.max",
                "/sys/fs/cgroup/memory/memory.limit_in_bytes",
            ]
            .into_iter()
            .filter_map(|p| std::fs::read_to_string(p).ok()?.trim().parse().ok())
            .find(|&n| n > 0 && n < 1 << 60)
        })
}

pub(crate) fn start() {
    if !kamille_api::jobs::schedules::standalone() {
        return;
    }
    let Some(client) = env::var("REDIS_URL")
        .ok()
        .and_then(|url| redis::Client::open(url).ok())
    else {
        return;
    };
    let version = [
        "APP_VERSION",
        "OTEL_SERVICE_VERSION",
        "GIT_SHA_SHORT",
        "RAILWAY_GIT_COMMIT_SHA",
    ]
    .into_iter()
    .filter_map(|key| env::var(key).ok())
    .find(|value| !value.is_empty())
    .map(|value| value.chars().take(12).collect::<String>());
    let started = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(30));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            let (missing, bad) = kamille_api::jobs::push::diagnostics();
            let metrics = json!({
                "rss":rss(),"limit":limit(),"startedAt":started,"version":version,
                "healthy":crate::public::healthy(),"missing":missing,"bad":bad,
                "lastSeenAt":Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true)
            });
            let _ = tokio::time::timeout(Duration::from_secs(2), async {
                let mut conn = client.get_multiplexed_async_connection().await?;
                redis::cmd("SET")
                    .arg("kamille:system:api")
                    .arg(metrics.to_string())
                    .arg("EX")
                    .arg(120)
                    .query_async::<()>(&mut conn)
                    .await
            })
            .await;
        }
    });
}
#[test]
fn process_memory_in_bytes() {
    assert_eq!(rss_kib("Name: api\nVmRSS: 42 kB\n"), Some(43008));
    assert_eq!(rss_kib("VmRSS: 18446744073709551615 kB"), None);
    assert_eq!(rss_kib("VmSize: 1 kB"), None);
}
