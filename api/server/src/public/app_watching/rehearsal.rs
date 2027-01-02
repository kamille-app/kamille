//! A synthetic app session exercises the same router and restricted database
//! roles as the deployed service. No effect consumer is running.
use super::*;
use crate::public::{AppSession, app_books};
use axum::body::{Body, to_bytes};
use serde_json::Value;
use sqlx::postgres::PgConnectOptions;
use tower::ServiceExt;
use uuid::Uuid;

pub(in crate::public) async fn db(name: &str) -> PgPool {
    login(name, "KM_MEDIA_PASSWORD").await
}
pub(in crate::public) async fn login(name: &str, password: &str) -> PgPool {
    PgPool::connect_with(
        PgConnectOptions::new()
            .host("127.0.0.1")
            .port(std::env::var("KM_MEDIA_PORT").unwrap().parse().unwrap())
            .username(name)
            .password(&std::env::var(password).unwrap())
            .database("km_media"),
    )
    .await
    .unwrap()
}
async fn send(
    app: &Router,
    method: &str,
    path: &str,
    body: Value,
    key: Uuid,
    expected: u16,
) -> Value {
    let req = Request::builder()
        .method(method)
        .uri(format!("/api/v1/{path}"))
        .header("content-type", "application/json")
        .header("idempotency-key", key.to_string())
        .body(if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        })
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let replay = res.headers().contains_key("idempotency-replayed");
    let bytes = to_bytes(res.into_body(), 1048576).await.unwrap();
    let mut value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    assert_eq!(status.as_u16(), expected, "{method} {path}: {value}");
    if replay {
        if !value.is_null() {
            value["replayed"] = json!(true);
        } else {
            value = json!({"replayed":true});
        }
    }
    value
}
#[tokio::test]
#[ignore = "scripts/queue-maintenance.sh provisions disposable, restricted roles"]
async fn app_media_without_worker() {
    let storage = storage().await;
    assert!(
        kamille_platform::catalogue::enabled(true) && kamille_platform::catalogue::enabled(false)
    );
    let app = routes()
        .merge(app_books::routes())
        .merge(
            crate::public::app_fitness::routes().layer(Extension(std::sync::Arc::new(
                crate::public::Limits::default(),
            ))),
        )
        .merge(kamille_health::app_routes())
        .merge(crate::public::app_social::routes())
        .merge(crate::public::app_nutrition::routes())
        .layer(Extension(Writer(Some(db("km_media_writer").await))))
        .layer(Extension(Catalogue::new(db("km_media_jobs").await)))
        .layer(Extension(User {
            id: "app-watch".into(),
        }))
        .layer(Extension(AppSession::for_tests()))
        .with_state(db("km_media_reader").await);
    let key = Uuid::new_v4();
    connector().await;
    check_ins(&app).await;
    let add = json!({"kind":"tv","tmdbId":916572,"status":"watching"});
    let url = "watching/titles";
    let id = "51700000-0000-4000-8000-000000000010";
    let value = send(&app, "POST", url, add.clone(), key, 201).await;
    assert_eq!(value["id"], id);
    assert_eq!(
        send(&app, "POST", url, add, key, 201).await["replayed"],
        true
    );
    assert_eq!(
        send(
            &app,
            "POST",
            url,
            json!({"kind":"tv","tmdbId":916572,"status":"paused"}),
            key,
            409
        )
        .await["error"]["code"],
        "idempotency_key_reused"
    );
    let path = format!("{url}/{id}");
    send(
        &app,
        "PATCH",
        &path,
        json!({"visibility":"friends","rating":3.5,"version":1}),
        Uuid::new_v4(),
        200,
    )
    .await;
    let stale = send(
        &app,
        "PATCH",
        &path,
        json!({"rating":2,"version":1}),
        Uuid::new_v4(),
        409,
    )
    .await;
    assert_eq!(stale["error"]["current"]["entry"]["rating"], 3.5);
    let log = Uuid::new_v4();
    send(
        &app,
        "POST",
        "watching/diary",
        json!({"id":log,"titleId":id,"watchedOn":null}),
        Uuid::new_v4(),
        201,
    )
    .await;
    let path = format!("watching/diary/{log}");
    let entry = send(
        &app,
        "PATCH",
        &path,
        json!({"seasonNumber":2,"version":1}),
        Uuid::new_v4(),
        200,
    )
    .await;
    assert_eq!(entry["seasonNumber"], 2);
    let read = |path: &str, status: u16| {
        let app = &app;
        let path = path.to_owned();
        async move { send(app, "GET", &path, Value::Null, Uuid::new_v4(), status).await }
    };
    let first = read("feed?limit=1", 200).await;
    let next = first["nextCursor"].as_str().unwrap();
    let second = read(
        &format!("feed?limit=1&cursor={next}&timeZone=America%2FNew_York"),
        200,
    )
    .await;
    let single = read(
        "posts/workout:17230000-0000-4000-8000-000000000000?timeZone=America%2FNew_York",
        200,
    )
    .await;
    assert_eq!(single["day"], "2026-02-14");
    assert!(single["content"].get("notes").is_none());
    assert!(second["items"].as_array().unwrap().contains(&single));
    let diary = read(&format!("posts/watch-log:{log}"), 200).await;
    assert_eq!(diary["content"]["event"], "watched");
    let own = read("profiles/me/posts?limit=1", 200).await;
    let next = own["nextCursor"].as_str().unwrap();
    assert_eq!(
        read(&format!("profiles/me/posts?cursor={next}"), 200).await["items"][0]["id"],
        single["id"]
    );
    read("profiles/app_friend/posts", 403).await;
    read("posts/workout:17230000-0000-4000-8000-000000000002", 404).await;
    read("feed?cursor=junk", 422).await;
    read("feed?limit=0", 422).await;
    // An edit token is computed over UTF-8 bytes. A retry must neither
    // recreate a comment nor apply an edit to another post.
    for post in [
        "workout:17230000-0000-4000-8000-000000000000".to_owned(),
        format!("watch-log:{log}"),
    ] {
        let path = format!("posts/{post}/comments");
        let id = Uuid::new_v4();
        let body = json!({"id":id,"body":" hello 🐕 "});
        let k = Uuid::new_v4();
        let added = send(&app, "POST", &path, body.clone(), k, 201).await;
        assert_eq!(added["body"], "hello 🐕");
        assert_eq!(
            send(&app, "POST", &path, body, k, 201).await["replayed"],
            true
        );
        let list = send(&app, "GET", &path, Value::Null, Uuid::new_v4(), 200).await;
        assert_eq!(list["items"][0]["id"], id.to_string());
        let item = format!("{path}/{id}");
        let other = if post.starts_with("workout:") {
            format!("watch-log:{log}")
        } else {
            "workout:17230000-0000-4000-8000-000000000000".to_owned()
        };
        send(
            &app,
            "PUT",
            &format!("posts/{other}/comments/{id}/like"),
            Value::Null,
            Uuid::new_v4(),
            404,
        )
        .await;
        let patch = json!({"version":added["version"],"body":"edited"});
        let edit = send(&app, "PATCH", &item, patch.clone(), Uuid::new_v4(), 200).await;
        assert_eq!(edit["body"], "edited");
        let stale = send(&app, "PATCH", &item, patch, Uuid::new_v4(), 409).await;
        assert_eq!(stale["error"]["current"]["body"], "edited");
        let liked = send(
            &app,
            "PUT",
            &format!("{item}/like"),
            Value::Null,
            Uuid::new_v4(),
            200,
        )
        .await;
        assert_eq!(liked["isLiked"], true);
        send(&app, "DELETE", &item, Value::Null, Uuid::new_v4(), 204).await;
        send(&app, "DELETE", &item, Value::Null, Uuid::new_v4(), 204).await;
    }
    send(&app, "DELETE", &path, Value::Null, Uuid::new_v4(), 204).await;
    send(
        &app,
        "PUT",
        "books/916572/status",
        json!({"status":"reading","date":null}),
        Uuid::new_v4(),
        201,
    )
    .await;
    send(
        &app,
        "PATCH",
        "books/916572",
        json!({"review":"great","privateNotes":"local"}),
        Uuid::new_v4(),
        200,
    )
    .await;

    let key = Uuid::new_v4();
    let request = "friend-requests/app_friend";
    assert_eq!(
        send(&app, "PUT", request, Value::Null, key, 200).await["relationship"],
        "request_sent"
    );
    assert_eq!(
        send(&app, "PUT", request, Value::Null, key, 200).await["replayed"],
        true
    );
    let requests = send(
        &app,
        "GET",
        "friend-requests?direction=sent",
        Value::Null,
        Uuid::new_v4(),
        200,
    )
    .await;
    assert_eq!(
        requests["items"][0]["user"]["avatarUrl"],
        "https://example.invalid/friend.jpg"
    );
    let profile = send(
        &app,
        "GET",
        "profiles/app_friend",
        Value::Null,
        Uuid::new_v4(),
        200,
    )
    .await;
    assert_eq!(profile["relationship"], "request_sent");
    assert_eq!(profile["github"], Value::Null);
    let report = json!({"id":Uuid::new_v4(),"target":{"type":"person","userId":"app_friend"},"reason":"spam","note":null,"alsoBlock":true});
    assert_eq!(
        send(&app, "POST", "reports", report, Uuid::new_v4(), 201).await["isBlocked"],
        true
    );
    send(
        &app,
        "GET",
        "profiles/app_friend",
        Value::Null,
        Uuid::new_v4(),
        404,
    )
    .await;
    let k = Uuid::new_v4();
    let prefs = "fitness/preferences";
    send(
        &app,
        "PATCH",
        prefs,
        json!({"defaultRestSeconds":90,"sendWorkoutsToHevy":true}),
        k,
        409,
    )
    .await;
    let body = json!({"defaultRestSeconds":45,"sendWorkoutsToHevy":null});
    assert_eq!(
        send(&app, "PATCH", prefs, body.clone(), k, 200).await["defaultRestSeconds"],
        45
    );
    assert_eq!(
        send(&app, "PATCH", prefs, body, k, 200).await["replayed"],
        true
    );
    exercise_live(&app).await;
    photo_tickets(&app).await;
    assert!(storage.saved.load(std::sync::atomic::Ordering::Relaxed) >= 2);
    nutrition_plan(&app).await;
    let get = |url| send(&app, "GET", url, Value::Null, key, 200);
    let recipe = Uuid::new_v4();
    send(
        &app,
        "POST",
        "nutrition/recipes/19750000-0000-4000-8000-000000000002/copy",
        json!({"id":recipe}),
        Uuid::new_v4(),
        201,
    )
    .await;
    let picture = format!("nutrition/recipes/{recipe}/photo-uploads");
    let req = json!({"contentType":"image/webp","sizeBytes":933});
    let token = Uuid::new_v4();
    let upload = send(&app, "POST", &picture, req.clone(), token, 201).await;
    assert_eq!(
        upload["putUrl"],
        send(&app, "POST", &picture, req, token, 201).await["putUrl"]
    );
    assert!(upload["putUrl"].as_str().unwrap().contains("recipe-upload"));
    let recipes = get("nutrition/recipes?scope=friends&limit=1").await;
    assert_eq!(recipes["items"][0]["name"], "Recipe 1", "{recipes}");
    assert_eq!(
        recipes["items"][0]["owner"]["avatarUrl"],
        "https://example.invalid/cook.jpg"
    );
    let page = format!(
        "nutrition/recipes?scope=friends&limit=1&cursor={}",
        recipes["nextCursor"].as_str().unwrap()
    );
    let second = get(&page).await;
    assert_eq!(second["items"][0]["name"], "Recipe 2");
    assert!(second["nextCursor"].is_null());
    let shared = get("nutrition/recipes/19750000-0000-4000-8000-000000000001").await;
    assert_eq!(shared["isMine"], false);
    assert_eq!(shared["ingredients"][0]["counted"], true);
    assert!(!shared.to_string().contains("private match"));
    send(
        &app,
        "GET",
        "nutrition/recipes/19750000-0000-4000-8000-000000000003",
        Value::Null,
        key,
        404,
    )
    .await;
    let catalog = get("nutrition/foods/usda:3758153").await;
    assert_eq!(catalog["name"], "Catalog");
    let local = get("nutrition/foods/barcode/123456789012").await;
    assert_eq!(local["name"], "Own");
    recipe_save(&app, &local["id"]).await;
    drink_volume(&app, &local["id"]).await;
    let first = get("fitness/records?limit=1&q=Exercise").await;
    assert_eq!(first["items"][0]["name"], "Exercise Élévation");
    assert_eq!(first["items"][0]["exerciseId"], Value::Null);
    let url = format!(
        "fitness/records?limit=1&q=Exercise&cursor={}",
        first["nextCursor"].as_str().unwrap()
    );
    let second = get(&url).await;
    assert_eq!(second["items"][0]["name"], "Exercise Row");
    assert!(second["nextCursor"].is_null());
    let old = "fitness/workouts/17230000-0000-4000-8000-000000000004";
    // Of two WHOOP cycles on the day of a workout, the last one with a score counts.
    let last = json!({"recoveryPercent":66,"strain":7.5});
    let earlier = json!({"recoveryPercent":31,"strain":4.5});
    let list = get("fitness/workouts?timeZone=UTC").await;
    for (id, badge) in [("4", &last), ("0", &earlier)] {
        let id = format!("17230000-0000-4000-8000-00000000000{id}");
        let mut rows = list["items"].as_array().unwrap().iter();
        let row = rows.find(|row| row["id"] == id).unwrap();
        assert_eq!(&row["whoop"], badge, "{row}");
        let url = format!("fitness/workouts/{id}?timeZone=UTC");
        let alone = send(&app, "GET", &url, Value::Null, key, 200).await;
        assert_eq!(&alone["whoop"], badge, "{alone}");
        let url = format!("posts/workout:{id}?timeZone=UTC");
        let post = send(&app, "GET", &url, Value::Null, key, 200).await;
        assert_eq!(&post["content"]["whoop"], badge, "{post}");
    }
    let update = json!({"sport":"strength","visibility":"friends","startedAt":"1999-01-01T00:00:00.000Z","title":"Kept original sets",
        "notes":null,"averageHeartRateBpm":null,"durationSeconds":null,"distanceMeters":null,"caloriesKcal":300,
        "exercises":[{"exerciseId":null,"sets":[{"kind":"working","weightKg":50,"reps":4,"durationSeconds":null,"distanceMeters":null},
        {"kind":"working","weightKg":40,"reps":4,"durationSeconds":null,"distanceMeters":null}]}]});
    let edit_key = Uuid::new_v4();
    let edited = send(&app, "PUT", old, update.clone(), edit_key, 200).await;
    assert_eq!(edited["title"], "Kept original sets", "{edited}");
    assert_eq!(
        send(&app, "PUT", old, update, edit_key, 200).await["replayed"],
        true
    );
    let converted = Uuid::new_v4();
    let save_path = format!("{old}/save-as-routine");
    let copy_key = Uuid::new_v4();
    let copied = send(
        &app,
        "POST",
        &save_path,
        json!({"id":converted}),
        copy_key,
        201,
    )
    .await;
    for row in [&edited, &copied] {
        let rendered = row.to_string();
        assert!(!rendered.contains("Hidden name"));
        assert!(!rendered.contains("00000000-0000-4000-8000-000000000098"));
    }
    let duplicate = Uuid::new_v4();
    send(
        &app,
        "POST",
        &format!("fitness/routines/{converted}/duplicate"),
        json!({"id":duplicate}),
        Uuid::new_v4(),
        201,
    )
    .await;
    let del_key = Uuid::new_v4();
    send(&app, "DELETE", old, Value::Null, del_key, 204).await;
    send(&app, "DELETE", old, Value::Null, del_key, 204).await;
    assert_eq!(
        send(
            &app,
            "POST",
            &save_path,
            json!({"id":converted}),
            copy_key,
            201
        )
        .await["replayed"],
        true
    );
    let day = get("health/days/2026-01-01").await;
    assert_eq!(day["connection"]["service"], "whoop");
    assert_eq!(day["day"]["workouts"][0]["sport"], "run", "{day}");
    assert_eq!(day["day"]["workouts"].as_array().unwrap().len(), 1);
}

async fn check_ins(app: &Router) {
    let path = "fitness/body-check-ins";
    let id = Uuid::new_v4();
    let a = "61200000-0000-4000-8000-000000000001";
    let b = "61200000-0000-4000-8000-000000000002";
    let other = "61200000-0000-4000-8000-000000000003";
    let complete = format!("fitness/photo-uploads/{a}/complete");
    let k = Uuid::new_v4();
    send(app, "POST", &complete, Value::Null, k, 200).await;
    assert_eq!(
        send(app, "POST", &complete, Value::Null, k, 200).await["replayed"],
        true
    );
    let k = Uuid::new_v4();
    let body = json!({"id":id,"measurements":[],"date":"2026-03-05","photoIds":[a,b]});
    let saved = send(app, "POST", path, body.clone(), k, 201).await;
    assert_eq!(
        send(app, "POST", path, body, k, 201).await["replayed"],
        true
    );
    let one = &saved["photos"][0]["id"];
    let two = &saved["photos"][1]["id"];
    assert!(one.is_string() && two.is_string() && one != two);
    let item = format!("{path}/{id}");
    for ids in [json!([other]), json!([one, a]), json!([])] {
        send(
            app,
            "PATCH",
            &item,
            json!({"photoIds":ids}),
            Uuid::new_v4(),
            422,
        )
        .await;
    }
    let swapped = send(
        app,
        "PATCH",
        &item,
        json!({"photoIds":[two,a]}),
        Uuid::new_v4(),
        200,
    )
    .await;
    assert_eq!(swapped["photos"][1]["id"], *one);
    send(
        app,
        "PATCH",
        &item,
        json!({"photoIds":[b]}),
        Uuid::new_v4(),
        200,
    )
    .await;
    assert_eq!(
        send(app, "GET", path, Value::Null, Uuid::new_v4(), 200).await["items"][0]["photos"][0]["id"],
        *two
    );
    send(app, "DELETE", &item, Value::Null, Uuid::new_v4(), 204).await;
}

async fn exercise_live(app: &Router) {
    let id = Uuid::new_v4();
    let path = "fitness/live-workout";
    let now = chrono::Utc::now();
    let when = |n| {
        (now - chrono::Duration::seconds(n)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    };
    let start = send(
        app,
        "POST",
        path,
        json!({"id":id,"routineId":null,"startedAt":when(60)}),
        Uuid::new_v4(),
        201,
    )
    .await;
    let activity = &start["workout"]["workoutId"];
    let path = format!("{path}/{id}");
    let mut body = json!({"title":"New title","version":1,"notes":null,"defaultRestSeconds":null,"rest":null,"notice":null,
    "exercises":[{"key":"group","exerciseId":"00000000-0000-4000-8000-000000000099","restSeconds":null,
     "sets":[{"key":"set","kind":"working","weightKg":15,"reps":5,"durationSeconds":null,"distanceMeters":null,
      "completed":false,"completedAt":null,"planned":{"weightKg":null,"reps":null,"durationSeconds":null,"distanceMeters":null}}]}]});
    let saved = send(app, "PUT", &path, body.clone(), Uuid::new_v4(), 200).await;
    assert_eq!(saved["merged"], false);
    assert_eq!(saved["workout"]["exercises"][0]["name"], "Bench");
    body["title"] = json!("Old title");
    body["exercises"][0]["sets"][0]["completed"] = json!(true);
    body["exercises"][0]["sets"][0]["completedAt"] = json!(when(10));
    let key = Uuid::new_v4();
    let merged = send(app, "PUT", &path, body.clone(), key, 200).await;
    assert_eq!(merged["merged"], true);
    assert_eq!(merged["workout"]["title"], "New title");
    assert_eq!(
        merged["workout"]["exercises"][0]["sets"][0]["completed"],
        true
    );
    assert_eq!(
        send(app, "PUT", &path, body.clone(), key, 200).await["workout"]["version"],
        3
    );
    body["workoutId"] = activity.clone();
    body["endedAt"] = json!(when(1));
    body["visibility"] = json!("private");
    let end = format!("{path}/finish");
    send(app, "POST", &end, body.clone(), Uuid::new_v4(), 409).await;
    body["version"] = json!(3);
    let end_key = Uuid::new_v4();
    assert_eq!(
        send(app, "POST", &end, body.clone(), end_key, 201).await["alreadyFinished"],
        false
    );
    assert_eq!(
        send(app, "POST", &end, body.clone(), end_key, 201).await["replayed"],
        true
    );
    assert_eq!(
        send(app, "POST", &end, body, Uuid::new_v4(), 201).await["alreadyFinished"],
        true
    );
}

async fn photo_tickets(app: &Router) {
    let entry = Uuid::new_v4();
    send(app,"POST","nutrition/entries",json!({"id":entry,"kind":"quick_add","date":"2026-01-02","time":"11:30","name":"Soup","nutrients":{"caloriesKcal":225}}),Uuid::new_v4(),201).await;
    let url = "nutrition/photo-uploads";
    let key = Uuid::new_v4();
    let body = json!({"entryIds":[entry],"contentType":"image/jpeg","sizeBytes":1527});
    let mut absent = body.clone();
    absent["entryIds"] = json!([Uuid::new_v4()]);
    send(app, "POST", url, absent, Uuid::new_v4(), 404).await;
    let ticket = send(app, "POST", url, body.clone(), key, 201).await;
    let mut again = send(app, "POST", url, body, key, 201).await;
    assert_eq!(again["replayed"].take(), true);
    again.as_object_mut().unwrap().remove("replayed");
    assert_eq!(ticket, again);
    assert_eq!(ticket["entryIds"], json!([entry]));
    assert!(
        ticket["putUrl"]
            .as_str()
            .unwrap()
            .contains("X-Amz-Expires=600")
    );
    assert_eq!(
        send(app, "GET", url, Value::Null, key, 200).await["items"],
        json!([ticket])
    );
    let path = format!("{url}/{}", ticket["id"].as_str().unwrap());
    let remove = Uuid::new_v4();
    send(app, "DELETE", &path, Value::Null, remove, 204).await;
    assert_eq!(
        send(app, "DELETE", &path, Value::Null, remove, 204).await["replayed"],
        true
    );
    assert_eq!(
        send(app, "GET", url, Value::Null, key, 200).await["items"],
        json!([])
    );
    send(
        app,
        "DELETE",
        &format!("nutrition/photos/{entry}?entryId=oops"),
        Value::Null,
        Uuid::new_v4(),
        422,
    )
    .await;
    let food = send(
        app,
        "POST",
        &format!("nutrition/entries/{entry}/picture-uploads"),
        json!({"contentType":"image/png","sizeBytes":png().len()}),
        Uuid::new_v4(),
        201,
    )
    .await;
    assert!(food["useBefore"].as_str().unwrap() > food["putExpiresAt"].as_str().unwrap());
    upload(&food).await;
    let food_path = format!("nutrition/entries/{entry}/picture");
    let body = json!({"uploadId":food["id"]});
    let key = Uuid::new_v4();
    send(app, "PUT", &food_path, body.clone(), key, 200).await;
    assert_eq!(
        send(app, "PUT", &food_path, body, key, 200).await["replayed"],
        true
    );
    let key = Uuid::new_v4();
    send(app, "DELETE", &food_path, Value::Null, key, 204).await;
    assert_eq!(
        send(app, "DELETE", &food_path, Value::Null, key, 204).await["replayed"],
        true
    );
    let meal = send(
        app,
        "POST",
        url,
        json!({"entryIds":[entry],"contentType":"image/png","sizeBytes":png().len()}),
        Uuid::new_v4(),
        201,
    )
    .await;
    upload(&meal).await;
    let path = format!("{url}/{}/attach", meal["id"].as_str().unwrap());
    let key = Uuid::new_v4();
    let attached = send(app, "POST", &path, Value::Null, key, 200).await;
    assert_eq!(attached["photo"]["entryIds"], json!([entry]));
    assert!(attached["photo"]["url"].is_string());
    assert_eq!(
        send(app, "POST", &path, Value::Null, key, 200).await["replayed"],
        true
    );
    assert_eq!(
        send(app, "POST", &path, Value::Null, Uuid::new_v4(), 200).await["photo"]["id"],
        attached["photo"]["id"]
    );
    send(
        app,
        "DELETE",
        &format!(
            "nutrition/photos/{}",
            attached["photo"]["id"].as_str().unwrap()
        ),
        Value::Null,
        Uuid::new_v4(),
        204,
    )
    .await;
}

async fn recipe_save(app: &Router, food: &Value) {
    let invalid = send(
        app,
        "POST",
        "nutrition/recipes/import",
        json!({"url":"not a URL"}),
        Uuid::new_v4(),
        422,
    )
    .await;
    assert_eq!(invalid["error"]["details"]["reason"], "invalid_url");
    let line = send(
        app,
        "POST",
        "nutrition/recipes/match-ingredient",
        json!({"text":"x","query":"x","recipeId":null}),
        Uuid::new_v4(),
        200,
    )
    .await;
    assert_eq!(line["others"], json!([]));

    let id = Uuid::new_v4();
    let mut body = json!({"id":id,"name":"Rice bowl","servings":2,"steps":[],"ingredients":[{"text":"rice","foodId":food,"grams":100,"gramsSource":"weight","match":{"foodName":"Forged","per100g":{"caloriesKcal":999}}}],"description":null,"prepMinutes":null,"cookMinutes":null,"sourceUrl":null,"cookedWeightGrams":null,"visibility":"friends"});
    let key = Uuid::new_v4();
    let saved = send(app, "POST", "nutrition/recipes", body.clone(), key, 201).await;
    assert_eq!(saved["id"], json!(id));
    assert_eq!(saved["ingredients"][0]["foodName"], "Own", "{saved}");
    assert!(!saved.to_string().contains("Forged"));
    assert_eq!(
        send(app, "POST", "nutrition/recipes", body.clone(), key, 201).await["replayed"],
        true
    );
    let path = format!("nutrition/recipes/{id}");
    body["ingredients"][0]["id"] = saved["ingredients"][0]["id"].clone();
    body["updatedAt"] = saved["updatedAt"].clone();
    body["name"] = json!("Rice and beans");
    body["visibility"] = json!("private");
    let edited = send(app, "PUT", &path, body.clone(), Uuid::new_v4(), 200).await;
    assert_eq!(edited["visibility"], "friends");
    assert_eq!(edited["name"], "Rice and beans");
    let photo = send(
        app,
        "POST",
        &format!("{path}/photo-uploads"),
        json!({"contentType":"image/png","sizeBytes":png().len()}),
        Uuid::new_v4(),
        201,
    )
    .await;
    upload(&photo).await;
    let key = Uuid::new_v4();
    let picture = json!({"uploadId":photo["id"]});
    let endpoint = format!("{path}/photo");
    send(app, "PUT", &endpoint, picture.clone(), key, 200).await;
    assert_eq!(
        send(app, "PUT", &endpoint, picture, key, 200).await["replayed"],
        true
    );
    body["updatedAt"] = json!("2020-01-01T00:00:00.000Z");
    assert_eq!(
        send(app, "PUT", &path, body, Uuid::new_v4(), 409).await["error"]["code"],
        "version_conflict"
    );
    let dest = Uuid::new_v4();
    let copy = format!("{path}/copy");
    let key = Uuid::new_v4();
    let recipe = send(app, "POST", &copy, json!({"id":dest}), key, 201).await;
    assert_eq!(recipe["id"], json!(dest));
    assert!(recipe["photo"]["url"].is_string(), "{recipe}");
    let remove = Uuid::new_v4();
    send(app, "DELETE", &path, Value::Null, remove, 204).await;
    assert_eq!(
        send(app, "DELETE", &path, Value::Null, remove, 204).await["replayed"],
        true
    );
    assert_eq!(
        send(app, "POST", &copy, json!({"id":dest}), key, 201).await["replayed"],
        true
    );
}

async fn nutrition_plan(app: &Router) {
    let path = "nutrition/plan?timeZone=America%2FNew_York";
    let mut body = json!({"profile":{"sex":"male","birthYear":1990,"heightCm":180,"activityLevel":"active","checkInWeekday":"saturday"},"currentWeightKg":81.25,"goal":{"type":"maintain","ratePercentPerWeek":0}});
    send(app, "PATCH", path, body.clone(), Uuid::new_v4(), 422).await;
    assert!(send(app, "GET", path, Value::Null, Uuid::new_v4(), 200).await["profile"].is_null());
    body["program"] = json!({"mode":"manual","proteinLevel":"high","macroSplit":"balanced","targets":{"caloriesKcal":2000,"proteinGrams":120,"fatGrams":60,"carbsGrams":245}});
    let key = Uuid::new_v4();
    let result = send(app, "PATCH", path, body.clone(), key, 200).await;
    assert_eq!(result["program"]["mode"], "manual", "{result}");
    assert_eq!(
        send(app, "PATCH", path, body, key, 200).await["replayed"],
        true
    );
    let weight = json!({"currentWeightKg":80.5});
    send(app, "PATCH", path, weight.clone(), key, 409).await;
    let key = Uuid::new_v4();
    send(app, "PATCH", path, weight.clone(), key, 200).await;
    assert_eq!(
        send(app, "PATCH", path, weight, key, 200).await["replayed"],
        true
    );
    let count=sqlx::query_scalar::<_,i64>("SELECT count(*) FROM fitness_progress_entries e JOIN fitness_progress_measurements m ON m.entry_id=e.id WHERE user_id='app-watch' AND m.kind='weight' AND m.value IN (81.25,80.50) AND e.recorded_at::time='12:00'").fetch_one(&db("km_media_reader").await).await.unwrap();
    assert_eq!(count, 2);
}

async fn drink_volume(app: &Router, food: &Value) {
    let id = Uuid::new_v4();
    let key = Uuid::new_v4();
    let mut body = json!({"kind":"food","date":"2026-01-02","time":"11:33","foodId":food,"id":id,"quantity":1,"servingLabel":"100 G"});
    let url = "nutrition/entries";
    let logged = send(app, "POST", url, body.clone(), key, 201).await;
    assert_eq!(logged["volumeMl"].as_f64(), Some(90.), "{logged}");
    assert_eq!(logged["time"], "11:33");
    assert_eq!(
        send(app, "POST", url, body.clone(), key, 201).await["replayed"],
        true
    );
    let path = format!("{url}/{id}");
    let edit = Uuid::new_v4();
    let change = json!({"servingLabel":"100g","quantity":2});
    let revised = send(app, "PATCH", &path, change.clone(), edit, 200).await;
    assert_eq!(revised["volumeMl"].as_f64(), Some(180.));
    assert_eq!(revised["nutrients"]["caloriesKcal"].as_f64(), Some(20.));
    assert_eq!(
        send(app, "PATCH", &path, change, edit, 200).await["replayed"],
        true
    );
    let key = Uuid::new_v4();
    send(app, "PATCH", &path, json!({"name":"Override"}), key, 422).await;
    assert!(
        send(app, "PATCH", &path, json!({"volumeMl":null}), key, 200).await["volumeMl"].is_null()
    );
    body["id"] = json!(Uuid::new_v4());
    body["volumeMl"] = Value::Null;
    assert!(send(app, "POST", url, body, Uuid::new_v4(), 201).await["volumeMl"].is_null());
}

pub(in crate::public) fn png() -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(24, 24)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

pub(in crate::public) async fn upload(ticket: &Value) {
    let url = kamille_platform::files::fixture_url(ticket["putUrl"].as_str().unwrap().into());
    reqwest::Client::new()
        .put(url)
        .header("content-type", "image/png")
        .body(png())
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
}

/// What the local store holds, by address and with the type of each object.
#[derive(Default)]
pub(in crate::public) struct Objects {
    files: std::sync::Mutex<HashMap<String, (String, Vec<u8>)>>,
    /// How many clean pictures came.
    saved: std::sync::atomic::AtomicUsize,
}
impl Objects {
    pub(in crate::public) fn keys(&self) -> Vec<String> {
        self.files.lock().unwrap().keys().cloned().collect()
    }
}

pub(in crate::public) async fn storage() -> std::sync::Arc<Objects> {
    use std::sync::{Arc, atomic::Ordering};
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    kamille_platform::files::FIXTURE
        .set(socket.local_addr().unwrap())
        .unwrap();
    let objects = Arc::new(Objects::default());
    let shared = objects.clone();
    let router = Router::new().fallback(move |req: Request| {
        let objects = shared.clone();
        async move {
            let Objects { files, saved } = &*objects;
            assert!(req.uri().query().unwrap().contains("X-Amz-Signature="));
            let path = req.uri().path().to_owned();
            match req.method().as_str() {
                "PUT" => {
                    let mime = req.headers()["content-type"].to_str().unwrap().to_owned();
                    let bytes = to_bytes(req.into_body(), 1048576).await.unwrap().to_vec();
                    if mime == "image/webp" {
                        assert_eq!(
                            image::guess_format(&bytes).unwrap(),
                            image::ImageFormat::WebP
                        );
                        saved.fetch_add(1, Ordering::Relaxed);
                    }
                    files.lock().unwrap().insert(path, (mime, bytes));
                    StatusCode::OK.into_response()
                }
                "DELETE" => {
                    files.lock().unwrap().remove(&path);
                    StatusCode::NO_CONTENT.into_response()
                }
                "GET" | "HEAD" => match files.lock().unwrap().get(&path).cloned() {
                    Some((mime, bytes)) => (
                        [
                            ("content-type", mime),
                            ("content-length", bytes.len().to_string()),
                        ],
                        bytes,
                    )
                        .into_response(),
                    None => StatusCode::NOT_FOUND.into_response(),
                },
                _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
            }
        }
    });
    tokio::spawn(async move { axum::serve(socket, router).await.unwrap() });
    objects
}

async fn connector() {
    let router = crate::public::mcp::routes()
        .layer(Extension(Catalogue::new(db("km_media_jobs").await)))
        .layer(Extension(db("km_media_reader").await))
        .layer(Extension(Writer(Some(db("km_media_writer").await))))
        .layer(Extension("127.0.0.1".parse::<std::net::IpAddr>().unwrap()))
        .with_state(db("km_media_reader").await);
    let send = |token: &'static str, payload: Value, expected: u16| {
        let app = router.clone();
        async move {
            let req = Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("authorization", format!("Bearer {token}"))
                .header("accept", "application/json, text/event-stream")
                .header("content-type", "application/json")
                .body(Body::from(payload.to_string()))
                .unwrap();
            let res = app.oneshot(req).await.unwrap();
            assert_eq!(res.status(), expected);
            let bytes = to_bytes(res.into_body(), 1048576).await.unwrap();
            if bytes.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(&bytes).unwrap()
            }
        }
    };
    let private = |name: &str, args: Value| json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":args}});
    let extract = |response: Value| -> Value {
        let text = response["result"]["content"][0]["text"].as_str().unwrap();
        serde_json::from_str(
            text.lines()
                .find(|l| l.starts_with('{'))
                .unwrap_or_else(|| panic!("{text}")),
        )
        .unwrap()
    };
    let activity = private(
        "log_activity",
        json!({"sport":"run","clientRequestId":"run1","startTime":"2025-11-02T01:30","distanceM":2000,"durationSec":600}),
    );
    let saved = extract(send("private-log", activity.clone(), 200).await);
    assert_eq!(saved["activity"]["visibility"], "private");
    assert_eq!(
        saved["activity"]["startTime"],
        "2025-11-02T01:30:00.000-04:00"
    );
    assert_eq!(saved["activity"]["distance"], "2.0 km");
    assert_eq!(
        extract(send("private-log", activity.clone(), 200).await)["replayed"],
        true
    );
    let mut conflict = activity.clone();
    conflict["params"]["arguments"]["distanceM"] = json!(2200);
    assert_eq!(
        send("private-log", conflict, 200).await["result"]["isError"],
        true
    );
    let summary = private(
        "fitness_summary",
        json!({"from":"2025-11-02","to":"2025-11-02"}),
    );
    let totals = extract(send("private-log", summary, 200).await);
    assert_eq!(totals["distanceM"], 2000);
    assert_eq!(totals["workouts"], 1);
    let single = private("get_workout", json!({"workoutId":saved["activity"]["id"]}));
    let detail = extract(send("private-log", single, 200).await);
    assert_eq!(detail["workout"]["setCount"], 0);
    let mine = extract(send("private-log", private("list_workouts", json!({})), 200).await);
    assert_eq!(mine["workouts"].as_array().unwrap().len(), 1);
    let feed = extract(send("private-log", private("get_feed", json!({"limit":1})), 200).await);
    assert_eq!(feed["items"][0]["title"], "Shared");
    assert_eq!(feed["items"][0]["notes"], Value::Null);
    assert_eq!(feed["items"][0]["caloriesKcal"], Value::Null);
    assert_eq!(feed["hasMore"], true);
    let page = extract(
        send(
            "private-log",
            private("get_feed", json!({"cursor":feed["nextCursor"]})),
            200,
        )
        .await,
    );
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert_eq!(page["items"][0]["id"], saved["activity"]["id"]);
    assert_eq!(page["hasMore"], false);
    let check_in = private(
        "log_measurements",
        json!({"clientRequestId":"measurement 1","measurements":[{"name":"Waist","kind":"length","unit":"in","value":30},{"name":"Weight","kind":"weight","value":60,"unit":"kg"}]}),
    );
    let logged = extract(send("private-log", check_in.clone(), 200).await);
    assert_eq!(logged["checkIn"]["measurements"][0]["displayValue"], "76.2");
    let mut second = check_in.clone();
    second["params"]["arguments"]["measurements"]
        .as_array_mut()
        .unwrap()
        .reverse();
    assert_eq!(
        extract(send("private-log", second, 200).await)["replayed"],
        true
    );
    let listed = extract(send("private-log", private("list_measurements", json!({})), 200).await);
    assert_eq!(listed["checkIns"].as_array().unwrap().len(), 1);
    assert_eq!(listed["latest"][1]["displayValue"], "60.0");
    let mut changed = check_in;
    changed["params"]["arguments"]["measurements"][0]["value"] = json!(28);
    assert_eq!(
        send("private-log", changed, 200).await["result"]["isError"],
        true
    );
    let days = extract(
        send(
            "private-log",
            private("list_whoop_days", json!({"from":"2025-01-03T02:00:00Z"})),
            200,
        )
        .await,
    );
    assert_eq!(days["connected"], false);
    // Both cycles on the day are listed, and both count in the averages.
    assert_eq!(days["days"].as_array().unwrap().len(), 2);
    assert_eq!(days["days"][0]["timeAsleepMin"], 9);
    assert_eq!(days["averages"]["caloriesBurnedKcal"], 5500);
    let detail = extract(
        send(
            "private-log",
            private("get_whoop_day", json!({"date":"2025-01-02"})),
            200,
        )
        .await,
    );
    assert_eq!(detail["cycles"].as_array().unwrap().len(), 2);
    assert_eq!(
        detail["cycles"][0]["workouts"][0]["start"],
        "2025-01-02T08:15:00.000-05:00"
    );
    assert_eq!(detail["cycles"][0]["workouts"][0]["distance"], "1.2 km");
    assert!(!detail.to_string().contains("hidden"));
    let diary = extract(
        send(
            "private-log",
            private("list_watch_diary", json!({"minStars":4.5,"likedOnly":true})),
            200,
        )
        .await,
    );
    assert_eq!(diary["logs"][0]["rating"], 4.5);
    assert_eq!(diary["logs"][0]["review"].as_str().unwrap().len(), 500);
    let entries = extract(
        send(
            "private-log",
            private("list_watch_shelf", json!({"kind":"movie"})),
            200,
        )
        .await,
    );
    assert_eq!(entries["entries"][0]["rating"], 4.5);
    let film = &entries["entries"][0]["titleId"];
    let detail = extract(
        send(
            "private-log",
            private("get_watch_entry", json!({"titleId":film})),
            200,
        )
        .await,
    );
    assert_eq!(
        detail["entry"]["logs"][0]["review"].as_str().unwrap().len(),
        600
    );
    let yearly = extract(
        send(
            "private-log",
            private("get_watch_stats", json!({"year":2025})),
            200,
        )
        .await,
    );
    assert_eq!(yearly["stats"]["distribution"]["4.5"], 1);
    let search = extract(
        send(
            "private-log",
            private("search_watch_titles", json!({"query":"Tangerine Comet"})),
            200,
        )
        .await,
    );
    assert_eq!(search["results"][0]["id"], *film);
    assert_eq!(search["results"][0]["rating"], 4.5);
    let rate = private(
        "rate_title",
        json!({"titleId":film,"stars":3.5,"clientRequestId":"rate"}),
    );
    assert_eq!(
        extract(send("private-log", rate.clone(), 200).await)["entry"]["rating"],
        3.5
    );
    let created = private(
        "log_watch",
        json!({"titleId":film,"watchedOn":null,"clientRequestId":"watch","tags":[" drama "],"stars":4}),
    );
    let logged = extract(send("private-log", created.clone(), 200).await);
    assert_eq!(logged["log"]["tags"][0], "drama");
    assert_eq!(logged["log"]["rewatch"], true);
    assert_eq!(logged["log"]["watchedOn"], Value::Null);
    let log_id = &logged["log"]["id"];
    let edit = private(
        "update_watch_log",
        json!({"logId":log_id,"clientRequestId":"edit","stars":null,"review":"changed"}),
    );
    let changed = extract(send("private-log", edit, 200).await);
    assert_eq!(changed["log"]["review"], "changed");
    assert_eq!(changed["log"]["rating"], Value::Null);
    let delete = private(
        "delete_watch_log",
        json!({"logId":log_id,"clientRequestId":"delete"}),
    );
    assert_eq!(
        extract(send("private-log", delete.clone(), 200).await)["deleted"],
        true
    );
    assert_eq!(
        extract(send("private-log", delete, 200).await)["replayed"],
        true
    );
    assert_eq!(
        extract(send("private-log", created, 200).await)["log"]["id"],
        *log_id
    );
    let show = "51700000-0000-4000-8000-000000000010";
    let add = private(
        "add_to_watchlist",
        json!({"titleId":show,"clientRequestId":"show"}),
    );
    let added = extract(send("private-log", add.clone(), 200).await);
    assert_eq!(added["alreadyOnShelf"], false);
    let mut mark = private(
        "mark_episodes_watched",
        json!({"titleId":show,"clientRequestId":"first episode","episode":{"seasonNumber":1,"episodeNumber":1}}),
    );
    let progress = extract(send("private-log", mark.clone(), 200).await);
    assert_eq!(progress["entry"]["episodesWatched"], 1);
    mark["params"]["arguments"]["clientRequestId"] = json!("second request");
    assert_eq!(
        extract(send("private-log", mark, 200).await)["alreadyWatched"],
        true
    );
    let remove = private(
        "remove_from_shelf",
        json!({"entryId":added["entry"]["id"],"clientRequestId":"remove"}),
    );
    assert_eq!(
        extract(send("private-log", remove, 200).await)["deleted"],
        true
    );
    assert_eq!(
        extract(send("private-log", add, 200).await)["replayed"],
        true
    );
    let mut conflict = rate;
    conflict["params"]["arguments"]["stars"] = json!(1);
    assert_eq!(
        send("private-log", conflict, 200).await["result"]["isError"],
        true
    );
    let food_day = json!({"localDate":"2025-02-16"});
    let journal = private("get_nutrition_day", food_day.clone());
    let meal = extract(send("private-log", journal.clone(), 200).await);
    assert_eq!(meal["day"]["entries"][0]["foodName"], "Lunch");
    let summary = extract(
        send(
            "private-log",
            private("get_nutrition_summary", food_day.clone()),
            200,
        )
        .await,
    );
    let expenditure = extract(
        send(
            "private-log",
            private("get_nutrition_expenditure", food_day),
            200,
        )
        .await,
    );
    assert_eq!(summary["summary"]["weightUnit"], expenditure["weightUnit"]);
    let by_code = extract(
        send(
            "private-log",
            private("search_foods", json!({"query":"123456789012"})),
            200,
        )
        .await,
    );
    assert_eq!(by_code["foods"][0]["name"], "Catalog");
    let reserve = private(
        "request_food_photo_upload",
        json!({"entryIds":[meal["day"]["entries"][0]["id"]],"sizeBytes":png().len(),"contentType":"image/png"}),
    );
    let ticket = extract(send("private-log", reserve, 200).await);
    assert_eq!(ticket["entries"][0]["foodName"], "Lunch");
    upload(&json!({"putUrl":ticket["upload"]["url"]})).await;
    let attach = private("attach_food_photo", json!({"uploadId":ticket["uploadId"]}));
    let saved_photo = extract(send("private-log", attach.clone(), 200).await);
    assert_eq!(
        extract(send("private-log", attach, 200).await)["replayed"],
        true
    );
    let after = extract(send("private-log", journal, 200).await);
    assert_eq!(
        after["day"]["entries"][0]["photoIds"][0],
        saved_photo["photo"]["id"]
    );
    assert!(after["day"]["photos"][0].get("url").is_none());
    let repeat_change = async |name: &str, args: Value| {
        let change = private(name, args);
        let first = extract(send("private-log", change.clone(), 200).await);
        assert_eq!(first["replayed"], false, "{name}");
        let again = extract(send("private-log", change, 200).await);
        assert_eq!(again["replayed"], true, "{name}");
        assert_eq!(first["entry"], again["entry"]);
        first
    };
    let snack=repeat_change("log_quick_add",json!({"clientRequestId":"snack","localDate":"2025-02-17","loggedHour":10,"caloriesKcal":100})).await;
    assert_eq!(snack["entry"]["foodName"], "Quick add");
    assert_eq!(send("private-log",private("log_quick_add",json!({"clientRequestId":"snack","localDate":"2025-02-17","loggedHour":10,"caloriesKcal":101})),200).await["result"]["isError"],true);
    let entry = &snack["entry"]["id"];
    let change=repeat_change("update_food_entry",json!({"clientRequestId":"brunch","entryId":entry,"name":"Brunch","localDate":"2025-02-18"})).await;
    assert_eq!(change["entry"]["foodName"], "Brunch");
    assert_eq!(change["previousDay"]["date"], "2025-02-17");
    repeat_change(
        "delete_food_entry",
        json!({"clientRequestId":"delete meal","entryId":entry}),
    )
    .await;
    repeat_change(
        "restore_food_entry",
        json!({"clientRequestId":"restore meal","entryId":entry}),
    )
    .await;
    let water = repeat_change(
        "log_water",
        json!({"clientRequestId":"glass","loggedHour":8,"volumeFlOz":8}),
    )
    .await;
    assert_eq!(water["water"]["volumeMl"], 236.6);
    assert!(!water["fluid"]["totalMl"].is_null());
    let status = repeat_change(
        "set_nutrition_day_status",
        json!({"clientRequestId":"forgot dinner","status":"incomplete","localDate":"2025-02-18"}),
    )
    .await;
    assert_eq!(status["day"]["status"], "incomplete");
    let logged=repeat_change("log_food_entry",json!({"clientRequestId":"catalog meal","loggedHour":11,"loggedMinute":15,"foodId":by_code["foods"][0]["id"]})).await;
    assert_eq!(logged["entry"]["loggedMinute"], 15);
    let made=repeat_change("save_recipe",json!({"clientRequestId":"create dish","onlyMe":true,"name":"Synthetic","servings":2,"ingredients":["x"],"steps":["Mix","Wait"]})).await;
    let dish = &made["recipe"];
    assert_eq!(dish["visibility"], "only me");
    let recipe_id = &dish["id"];
    let list = extract(
        send(
            "private-log",
            private("list_recipes", json!({"query":"Synthetic"})),
            200,
        )
        .await,
    );
    assert_eq!(list["recipes"][0]["id"], *recipe_id);
    let read = extract(
        send(
            "private-log",
            private("get_recipe", json!({"recipeId":recipe_id})),
            200,
        )
        .await,
    );
    assert_eq!(read["recipe"], *dish);
    let mut edit_dish = json!({"clientRequestId":"change dish","recipeId":recipe_id,"version":dish["version"],"stepChanges":[{"action":"remove","number":1},{"action":"add","text":"Serve","after":2}],"ingredientChanges":[{"action":"change","id":dish["ingredients"][0]["id"],"foodId":by_code["foods"][0]["id"],"grams":100}],"whoCanSee":"friends"});
    let updated = repeat_change("edit_recipe", edit_dish.clone()).await;
    assert_eq!(updated["recipe"]["ingredients"][0]["counted"], true);
    assert_eq!(updated["recipe"]["steps"], json!(["Wait", "Serve"]));
    assert_eq!(updated["recipe"]["visibility"], "friends");
    edit_dish["clientRequestId"] = json!("stale edit");
    assert_eq!(
        send("private-log", private("edit_recipe", edit_dish), 200).await["result"]["isError"],
        true
    );
    let dinner = repeat_change(
        "log_recipe",
        json!({"clientRequestId":"dish log","loggedHour":19,"recipeId":recipe_id,"servings":1}),
    )
    .await;
    assert_eq!(dinner["entry"]["foodName"], "Synthetic");
    assert_eq!(send("private-log",private("save_recipe_from_link",json!({"url":format!("https://example.invalid/{}","x".repeat(400)),"clientRequestId":"oversized"})),200).await["result"]["isError"],true);
    let log = private(
        "log_bowel_movement",
        json!({"clientRequestId":"first","time":"2024-11-03T01:15","bristolType":4,"note":"⟦test⟧","userId":"app-watch"}),
    );
    let saved = extract(send("private-log", log.clone(), 200).await);
    let id = &saved["entry"]["id"];
    assert_eq!(saved["entry"]["occurredAt"], "2024-11-03T05:15:00.000Z");
    assert_eq!(saved["entry"]["note"], "[test]");
    let gap = private(
        "log_bowel_movement",
        json!({"clientRequestId":"spring","time":"2024-03-10T02:15"}),
    );
    assert_eq!(
        send("private-log", gap, 200).await["result"]["isError"],
        true
    );
    let update = private("update_bowel_movement", json!({"entryId":id,"note":null}));
    assert!(extract(send("private-log", update, 200).await)["entry"]["note"].is_null());
    assert_eq!(
        extract(send("private-log", log, 200).await)["replayed"],
        true
    );
    let list = private("list_bowel_movements", json!({"to":"2024-11-03"}));
    let report = extract(send("private-log", list, 200).await);
    assert_eq!(report["days"][0]["count"], 1);
    assert_eq!(report["days"].as_array().unwrap().len(), 30);
    let delete = private("delete_bowel_movement", json!({"entryId":id}));
    assert_eq!(
        extract(send("private-log", delete, 200).await)["deleted"],
        true
    );
    let projects =
        extract(send("private-log", private("list_task_projects", json!({})), 200).await);
    assert_eq!(projects["projects"][0]["isInbox"], true, "{projects}");
    let add = private(
        "add_task",
        json!({"text":"Check inventory p1 tomorrow","clientRequestId":"connector-check-1"}),
    );
    let first = extract(send("private-log", add.clone(), 200).await);
    assert_eq!(first["task"]["content"], "Check inventory", "{first}");
    assert_eq!(first["task"]["priority"], "p1");
    assert_eq!(first["replayed"], false);
    assert_eq!(
        extract(send("private-log", add, 200).await)["replayed"],
        true
    );
    let task = &first["task"]["id"];
    let version = &first["task"]["version"];
    for (name, args) in [
        ("list_tasks", json!({"view":"inbox"})),
        ("search_tasks", json!({"query":"inventory"})),
    ] {
        let list = extract(send("private-log", private(name, args), 200).await);
        assert_eq!(list["tasks"][0]["id"], *task, "{list}");
    }
    let detail = extract(
        send(
            "private-log",
            private("get_task", json!({"taskId":task})),
            200,
        )
        .await,
    );
    assert_eq!(detail["task"]["id"], *task);
    let update = private(
        "update_task",
        json!({"version":version,"taskId":task,"priority":"p3"}),
    );
    let edited = extract(send("private-log", update.clone(), 200).await);
    assert_eq!(edited["task"]["priority"], "p3");
    assert_eq!(
        send("private-log", update, 200).await["result"]["isError"],
        true
    );
    let complete = private(
        "complete_task",
        json!({"taskId":task,"version":edited["task"]["version"]}),
    );
    let done = extract(send("private-log", complete, 200).await);
    assert_eq!(done["task"]["checked"], true);
    assert!(
        done["task"]["completedAt"]
            .as_str()
            .is_some_and(|s| s.ends_with("-04:00") || s.ends_with("-05:00"))
    );
    let again = private(
        "reopen_task",
        json!({"taskId":task,"version":done["task"]["version"]}),
    );
    assert_eq!(
        extract(send("private-log", again, 200).await)["task"]["checked"],
        false
    );
    let token = "synthetic-reader";
    let call = |name: &str| json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":{}}});
    send("missing", call("whoami"), 401).await;
    let list = send(
        token,
        json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
        200,
    )
    .await;
    let tools = list["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["name"] == "whoami"));
    assert!(
        tools
            .iter()
            .all(|t| t["annotations"]["readOnlyHint"] == true)
    );
    assert!(!list.to_string().contains("bowel_movement"));
    for name in ["log_water", "list_bowel_movements", "invented"] {
        let denied = send(token, call(name), 200).await;
        assert_eq!(denied["error"]["code"], -32602);
    }
    let result = send(token, call("whoami"), 200).await;
    let text = result["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("Viewer") && text.contains("⟦content "));
    assert!(!text.contains("@example.invalid"));
    let ping = json!({"jsonrpc":"2.0","id":2,"method":"ping"});
    send(
        token,
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        202,
    )
    .await;
    send(token, Value::Array(vec![ping.clone(); 101]), 400).await;
    send(token, Value::Array(vec![ping.clone(); 201]), 413).await;
    let result = send(token, Value::Array(vec![ping.clone(); 100]), 200).await;
    assert_eq!(result.as_array().unwrap().len(), 100);
    send(token, Value::Array(vec![ping; 20]), 429).await;
}
