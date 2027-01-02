//! Every reader files a WHOOP day under the day the person woke up. When two
//! cycles have one date, a view with one value a day takes the last cycle that
//! has a value, and lists and averages take every cycle. The rows are from
//! api/parity/whoop-days.sql, read through the restricted database roles.
use super::super::{Limits, Writer, app_fitness, fitness, social};
use crate::User;
use axum::{
    Extension, Router,
    body::{Body, to_bytes},
    http::Request,
};
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgConnectOptions};
use std::{env::var, sync::Arc};
use tower::ServiceExt;

async fn db(name: &str) -> PgPool {
    PgPool::connect_with(
        PgConnectOptions::new()
            .host("127.0.0.1")
            .port(var("KM_MEDIA_PORT").unwrap().parse().unwrap())
            .username(name)
            .password(&var("KM_MEDIA_PASSWORD").unwrap())
            .database("km_media"),
    )
    .await
    .unwrap()
}

async fn get(app: &Router, path: &str) -> Value {
    let req = Request::get(format!("/api/{path}"))
        .body(Body::empty())
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = to_bytes(res.into_body(), 1 << 20).await.unwrap();
    assert_eq!(status, 200, "{path}: {}", String::from_utf8_lossy(&bytes));
    serde_json::from_slice(&bytes).unwrap()
}

/// `[date, value]` of each item, oldest first.
fn days(items: &Value, date: &str, value: &str) -> Value {
    let mut rows: Vec<_> = items
        .as_array()
        .unwrap()
        .iter()
        .map(|item| json!([item.pointer(date), item.pointer(value)]))
        .collect();
    rows.sort_by_key(|row| row[0].to_string());
    json!(rows)
}

#[tokio::test]
#[ignore = "scripts/queue-maintenance.sh provisions disposable, restricted roles"]
async fn whoop_days_everywhere() {
    let app = super::routes()
        .merge(fitness::routes())
        .merge(social::routes())
        .merge(app_fitness::routes())
        .merge(kamille_health::web_routes())
        .merge(kamille_health::app_routes())
        .layer(Extension(Arc::new(Limits::default())))
        .layer(Extension(Writer(Some(db("km_media_writer").await))))
        .layer(Extension(User {
            id: "whoop-week".into(),
        }))
        .with_state(db("km_media_reader").await);
    // The last cycle on the 14th has no value, and on the 20th it has 90.
    let recovery = json!([
        ["2026-12-14", 56],
        ["2026-12-15", 50],
        ["2026-12-16", 51],
        ["2026-12-17", 52],
        ["2026-12-18", 53],
        ["2026-12-19", 54],
        ["2026-12-20", 90],
    ]);
    let zone = "timeZone=America/New_York";
    let range = "from=2026-12-14&to=2026-12-20";

    // The dashboard, on the website and in the app.
    let week = get(&app, &format!("training-week?week=2026-12-16&{zone}")).await;
    let signal = |key| days(&week["days"], "/date", &format!("/whoop/signal/{key}"));
    assert_eq!(signal("recoveryScore"), recovery);
    let steps = json!([6000, 1000, 2000, 3000, 4000, 5000, 70]);
    for (row, n) in signal("stepCount")
        .as_array()
        .unwrap()
        .iter()
        .zip(steps.as_array().unwrap())
    {
        assert_eq!(&row[1], n, "{row}");
    }
    let week = get(&app, &format!("v1/training-week?date=2026-12-16&{zone}")).await;
    assert_eq!(
        days(&week["days"], "/date", "/whoop/recoveryPercent"),
        recovery
    );

    // Health: the website's page lists every cycle, newest first.
    let page = get(&app, "health/whoop").await;
    assert_eq!(
        days(&page["cycles"], "/localDate", "/recoveryScore"),
        json!([
            ["2026-12-14", null],
            ["2026-12-14", 56],
            ["2026-12-15", 50],
            ["2026-12-16", 51],
            ["2026-12-17", 52],
            ["2026-12-18", 53],
            ["2026-12-19", 54],
            ["2026-12-20", 90],
            ["2026-12-20", 44],
            ["2026-12-20", null],
        ])
    );
    assert_eq!(page["cycles"][0]["recoveryScore"], 90);
    // The app's list and day.
    let list = get(&app, "v1/health/days").await;
    assert_eq!(days(&list["items"], "/date", "/recoveryPercent"), recovery);
    let day = get(&app, "v1/health/days/2026-12-18").await;
    assert_eq!(day["day"]["stepCount"], 4000);
    assert_eq!(day["day"]["startedAt"], "2026-12-18T03:41:00.000Z");
    let day = get(&app, "v1/health/days/2026-12-14").await;
    assert_eq!(day["day"]["stepCount"], 6000);
    assert_eq!(day["day"]["startedAt"], "2026-12-14T07:00:00.000Z");
    let stats = get(&app, &format!("v1/health/statistics?interval=day&{range}")).await;
    assert_eq!(
        days(&stats["series"], "/date", "/averageRecoveryPercent"),
        {
            let mut means = recovery.clone();
            for row in means.as_array_mut().unwrap() {
                row[1] = json!(row[1].as_f64());
            }
            // 90 and 44.
            means[6][1] = json!(67.0);
            means
        }
    );

    // Every cycle with a score is counted: 450 / 8 and 74 / 8.
    // The website sends the week as instants.
    let query = "analytics/areas?area=recovery&tz=America/New_York\
        &from=2026-12-14T05:00:00.000Z&to=2026-12-21T04:59:59.999Z";
    let area = get(&app, query).await;
    assert_eq!(area["kpis"]["avg_recovery"], 56.25);
    assert_eq!(area["kpis"]["avg_strain"], 9.25);
    assert_eq!(stats["totals"]["averageRecoveryPercent"], 56.25);

    // The numbers beside a workout are those of its day. The app's posts are in
    // app_watching/rehearsal.rs.
    let list = get(&app, "fitness/summary?tz=America/New_York").await;
    assert_eq!(
        days(&list["items"], "/title", "/whoop/recoveryScore"),
        recovery
    );
    let list = get(&app, &format!("v1/fitness/workouts?{zone}")).await;
    assert_eq!(
        days(&list["items"], "/title", "/whoop/recoveryPercent"),
        recovery
    );
    let feed = get(&app, "feed?tz=America/New_York").await;
    assert_eq!(
        days(&feed["items"], "/title", "/whoop/recoveryScore"),
        recovery
    );
    for item in feed["items"].as_array().unwrap() {
        let id = item["id"].as_str().unwrap();
        let one = get(&app, &format!("fitness/workouts/{id}?tz=America/New_York")).await;
        assert_eq!(
            one["whoop"]["recoveryScore"], item["whoop"]["recoveryScore"],
            "{one}"
        );
    }
}
