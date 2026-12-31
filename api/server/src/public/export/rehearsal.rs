//! The whole download against a real database with the restricted logins, and a
//! storage server on loopback. The rows are in api/parity/data-export.sql.
use super::*;
use crate::public::app_watching::rehearsal::{db, storage};
use axum::{body::to_bytes, http::Request};
use std::io::{Cursor, Read};
use tower::ServiceExt;

const MIB: usize = 1024 * 1024;

fn app(pool: PgPool, writer: PgPool, exports: &Arc<Exports>, user: &str) -> Router {
    Router::new()
        .route("/api/account/export", post(request))
        .route("/api/account/export/{link}", get(download))
        .layer(Extension(exports.clone()))
        .layer(Extension(Writer(Some(writer))))
        .layer(Extension(Arc::<Limits>::default()))
        .layer(Extension(User { id: user.into() }))
        .layer(Extension(Account(json!({
            "id": user, "name": "Own Person", "username": "export_own", "email": "own@example.invalid"
        }))))
        .with_state(pool)
}

async fn ask(app: &Router, photos: bool) -> (StatusCode, Value) {
    let request = Request::post("/api/account/export")
        .header("content-type", "application/json")
        .body(Body::from(json!({"photos": photos}).to_string()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), MIB).await.unwrap();
    (status, serde_json::from_slice(&body).unwrap())
}

async fn open(app: &Router, link: &Value) -> Response {
    let request = Request::get(link["url"].as_str().unwrap())
        .body(Body::empty())
        .unwrap();
    app.clone().oneshot(request).await.unwrap()
}

type Zip = zip::ZipArchive<Cursor<Vec<u8>>>;
fn text(zip: &mut Zip, name: &str) -> String {
    let mut text = String::new();
    zip.by_name(name)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

#[tokio::test]
#[ignore = "scripts/queue-maintenance.sh provisions disposable, restricted roles"]
async fn data_export_is_complete_and_private() {
    storage().await;
    for n in [1, 2, 4, 5] {
        let bytes = format!("photo{n}").into_bytes();
        // The storage fixture checks the bytes of WebP files only.
        crate::public::files::put(&format!("export/photo-{n}"), "image/png", bytes)
            .await
            .unwrap_or_else(|_| panic!("the export could not start"));
    }
    let (reader, writer) = (db("km_media_reader").await, db("km_media_writer").await);
    let exports = Arc::<Exports>::default();
    let own = app(reader.clone(), writer.clone(), &exports, "export-own");
    let other = app(reader.clone(), writer.clone(), &exports, "export-other");

    let (status, link) = ask(&own, true).await;
    assert_eq!(status, StatusCode::OK, "{link}");
    // The other account cannot use the link, and does not use it up.
    assert_eq!(open(&other, &link).await.status(), StatusCode::NOT_FOUND);
    let response = open(&own, &link).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/zip");
    let name = response.headers()[header::CONTENT_DISPOSITION]
        .to_str()
        .unwrap();
    assert!(name.starts_with("attachment; filename=\"kamille-export-20"));
    // The first download has not been read yet, so it is still running.
    let (status, refused) = ask(&own, true).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    let bytes = to_bytes(response.into_body(), 64 * MIB)
        .await
        .unwrap()
        .to_vec();
    assert_eq!(open(&own, &link).await.status(), StatusCode::NOT_FOUND);

    let mut zip = Zip::new(Cursor::new(bytes)).unwrap();
    let names: Vec<String> = zip
        .file_names()
        .map(|name| name.unwrap().into_owned())
        .collect();
    for name in &names {
        let mut content = Vec::new();
        zip.by_name(name)
            .unwrap()
            .read_to_end(&mut content)
            .unwrap();
        let content = String::from_utf8(content).unwrap();
        for secret in ["Foreign", "4321.5", "photo4", "photo5", "export-other"] {
            assert!(!content.contains(secret), "{secret} in {name}");
        }
    }

    let account: Value = serde_json::from_str(&text(&mut zip, "account/account.json")).unwrap();
    assert_eq!(account["email"], "own@example.invalid");
    let settings: Value = serde_json::from_str(&text(&mut zip, "account/settings.json")).unwrap();
    assert_eq!(settings[0]["time_zone"], "Europe/Stockholm");
    let tasks = text(&mut zip, "tasks/tasks.csv");
    assert!(tasks.contains("\"Own task, \"\"quoted\"\"\",\"Two\nlines\",Own project,Own section,,\"Own-label, second\",1,2026-05-10,"));
    assert!(tasks.contains(",2026-01-02T03:04:05Z,"));
    assert_eq!(text(&mut zip, "tasks/completions.csv").lines().count(), 2);
    let projects: Value = serde_json::from_str(&text(&mut zip, "tasks/projects.json")).unwrap();
    assert_eq!(projects[0]["sections"][0]["name"], "Own section");
    let food = text(&mut zip, "food/log.csv");
    assert!(
        food.contains(",2026-02-03,07:05,Own oats,,1.0,,,,210.5,7.0,38.0,4.0,5.0,food\r\n"),
        "{food}"
    );
    assert!(food.contains(",'=1+1,"));
    // Every row once, in order, across three pages.
    let water: Vec<i64> = text(&mut zip, "food/water.csv")
        .lines()
        .skip(1)
        .map(|line| line.rsplit(',').next().unwrap().parse::<f64>().unwrap() as i64)
        .collect();
    let mut sorted = water.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, (1..=1203).collect::<Vec<_>>());
    let workouts = text(&mut zip, "fitness/workouts.csv");
    assert_eq!(workouts.lines().count(), 2);
    assert!(workouts.contains(",2026-02-05T06:07:08Z,,strength,Own workout,manual,"));
    let sets = text(&mut zip, "fitness/sets.csv");
    assert!(sets.find("1,Own squat 0,,5,82.5").unwrap() < sets.find("2,Own squat 1,").unwrap());
    let body = text(&mut zip, "fitness/measurements.csv");
    assert!(body.contains(",2026-02-07T08:09:10Z,Own weight,weight,81.25,kg,,Own check-in"));

    let meal = "food/photos/2026-02-03_f7000000-0000-4000-8000-000000000001.webp";
    assert_eq!(text(&mut zip, meal), "photo1");
    let progress = "fitness/photos/2026-02-07_f7000000-0000-4000-8000-000000000002.webp";
    assert_eq!(text(&mut zip, progress), "photo2");
    assert_eq!(names.iter().filter(|n| n.contains("/photos/")).count(), 2);
    let list = text(&mut zip, "food/photos.csv");
    let entry = "a7000000-0000-4000-8000-000000000001";
    assert!(list.contains(&format!("0001.webp,{entry},2026-02-03T12:01:00Z\r\n")));
    // The storage has lost this one. The archive says so and is complete.
    assert!(list.contains(&format!("\r\n,{entry},2026-02-03T12:03:00Z\r\n")));
    let manifest: Value = serde_json::from_str(&text(&mut zip, "manifest.json")).unwrap();
    assert_eq!(manifest["version"], build::VERSION);
    assert_eq!(manifest["missingPhotos"], 1);
    let rows = |path: &str| {
        let files = manifest["files"].as_array().unwrap();
        files.iter().find(|f| f["path"] == path).unwrap()["rows"].clone()
    };
    assert_eq!(rows("food/water.csv"), 1203);
    let read_me = text(&mut zip, "README.txt");
    assert!(read_me.contains("1 photos could not be read"));
    for name in names
        .iter()
        .filter(|n| n.ends_with("csv") || n.ends_with("json"))
    {
        assert!(
            name == "manifest.json" || read_me.contains(name.as_str()),
            "{name}"
        );
    }

    // Someone who stops reading holds no database connection, and frees the turn.
    let (_, link) = ask(&own, false).await;
    let paused = open(&own, &link).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(reader.num_idle(), reader.size() as usize);
    drop(paused);
    tokio::time::timeout(Duration::from_secs(5), async {
        while exports.free("export-own").is_err() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();

    // Three more make five. The sixth has to wait, but only for this account.
    for _ in 0..3 {
        let (status, link) = ask(&own, false).await;
        assert_eq!(status, StatusCode::OK);
        let bytes = to_bytes(open(&own, &link).await.into_body(), 64 * MIB)
            .await
            .unwrap();
        let mut zip = Zip::new(Cursor::new(bytes.to_vec())).unwrap();
        assert!(
            zip.file_names()
                .all(|name| !name.unwrap().contains("photos"))
        );
        assert!(text(&mut zip, "README.txt").contains("You chose to leave out your photos."));
    }
    let (status, limited) = ask(&own, false).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(limited["error"].as_str().unwrap().contains("5 times a day"));
    assert_eq!(ask(&other, false).await.0, StatusCode::OK);
}
