use super::{
    URL, check,
    direct_sharing::{Way, body, sign_in},
};
use reqwest::{Client, Method};
use serde_json::{Value, json};

pub async fn run(client: &Client, cookie: &str, token: &str) {
    let fitness = |path: &str| format!("{URL}/api/v1/fitness/{path}");
    let get = |path: &str| client.get(fitness(path)).bearer_auth(token);
    let write = |method: Method, path: &str, n: u32| {
        client
            .request(method, fitness(path))
            .bearer_auth(token)
            .header(
                "Idempotency-Key",
                format!("854eaf6f-280a-4c95-a8ef-{n:012}"),
            )
    };
    check(
        client.get(fitness("routines")).header("cookie", cookie),
        401,
    )
    .await;
    check(
        client
            .get(format!(
                "{URL}/api/v1/training-week?date=2026-01-14&timeZone=UTC"
            ))
            .bearer_auth(token),
        200,
    )
    .await;
    check(
        client
            .get(format!("{URL}/api/v1/health/days/2026-02-30"))
            .bearer_auth(token),
        422,
    )
    .await;
    check(get("routines?limit=0"), 422).await;
    check(get("workouts/not-an-id"), 404).await;
    check(
        client
            .post(fitness("workouts/not-an-id/refresh"))
            .bearer_auth(token),
        404,
    )
    .await;
    for (service, key, status) in [
        ("hevy", "  ", 422),
        ("whoop", "fake", 403),
        ("spotify", "fake", 404),
    ] {
        check(
            client
                .put(fitness(&format!("connections/{service}")))
                .bearer_auth(token)
                .json(&json!({"apiKey":key})),
            status,
        )
        .await;
    }
    check(
        client
            .delete(fitness("connections/spotify"))
            .bearer_auth(token),
        404,
    )
    .await;
    check(get("workouts?timeZone=America/Toronto"), 200).await;
    check(get("workouts?timeZone=unknown"), 422).await;
    check(get("live-workout"), 200).await;
    check(
        client
            .post(fitness("exercises"))
            .bearer_auth(token)
            .json(&json!({})),
        422,
    )
    .await;
    let exercise = "74cbac90-cf12-4c98-acec-0bd975589932";
    let payload = json!({"id":exercise,"name":"  App curl ","trackingType":"weight_reps","primaryMuscles":["biceps","biceps"],
        "secondaryMuscles":["biceps","forearms"],"userId":"auth-linked"});
    let post = || write(Method::POST, "exercises", 1).json(&payload);
    let result = check(post(), 201).await.json::<Value>().await.unwrap();
    assert_eq!(result["name"], "App curl");
    assert_eq!(result["secondaryMuscles"], json!(["forearms"]));
    let replay = check(post(), 201).await;
    assert_eq!(replay.headers()["idempotency-replayed"], "true");
    let changed = json!({"name":"App extension","trackingType":"duration","equipment":null,"primaryMuscles":["biceps"],"secondaryMuscles":[],"instructions":null});
    let path = format!("exercises/{exercise}");
    let conflict = check(write(Method::PUT, &path, 1).json(&changed), 409)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(conflict["error"]["code"], "idempotency_key_reused");
    check(write(Method::PUT, &path, 2).json(&changed), 200).await;
    let routine = "b40fd913-8974-4d8b-bd6b-437eda167231";
    let draft = json!({"id":routine,"name":" App routine ","exercises":[{"exerciseId":exercise,"sets":[{"kind":"working","durationSeconds":5}]}]});
    let saved = check(write(Method::POST, "routines", 3).json(&draft), 201)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(saved["name"], "App routine");
    assert_eq!(saved["exercises"][0]["sets"][0]["kind"], "working");
    let copy = "5d2b1c1e-3f0a-4a55-9a0e-6b0e3f1f7c21";
    let copies = || {
        write(Method::POST, &format!("routines/{routine}/duplicate"), 14).json(&json!({"id":copy}))
    };
    let first = check(copies(), 201).await.json::<Value>().await.unwrap();
    assert_eq!(first["id"], copy);
    assert_eq!(first["name"], "App routine");
    assert_eq!(first["exercises"][0]["sets"][0]["durationSeconds"], 5);
    let again = check(copies(), 201).await;
    assert_eq!(again.headers()["idempotency-replayed"], "true");
    assert_eq!(again.json::<Value>().await.unwrap(), first);
    check(write(Method::DELETE, &format!("routines/{copy}"), 15), 204).await;
    let deleted = || write(Method::DELETE, &format!("routines/{routine}"), 4);
    check(deleted(), 204).await;
    assert_eq!(
        check(deleted(), 204).await.headers()["idempotency-replayed"],
        "true"
    );

    // A workout saved as a routine.
    let lift = "7f0c53a4-52a5-4b3b-8f6c-0c5d1a3e9b62";
    let session = json!({"id":lift,"title":"Lift","sport":"strength","startedAt":"2025-07-01T12:00:00.000Z",
        "durationSeconds":900,"visibility":"private","exercises":[{"exerciseId":exercise,"sets":[{"kind":"working","durationSeconds":45}]}]});
    check(write(Method::POST, "workouts", 16).json(&session), 201).await;
    let plan = "2c9b6a0d-8f5e-4d37-b1a4-9e7d2f6c8a13";
    let saves = || {
        write(
            Method::POST,
            &format!("workouts/{lift}/save-as-routine"),
            17,
        )
        .json(&json!({"id":plan}))
    };
    let first = check(saves(), 201).await.json::<Value>().await.unwrap();
    assert_eq!(first["id"], plan);
    assert_eq!(first["exercises"][0]["sets"][0]["durationSeconds"], 45);
    let again = check(saves(), 201).await;
    assert_eq!(again.headers()["idempotency-replayed"], "true");
    assert_eq!(again.json::<Value>().await.unwrap(), first);
    check(write(Method::DELETE, &format!("routines/{plan}"), 18), 204).await;
    check(write(Method::DELETE, &format!("workouts/{lift}"), 19), 204).await;
    check(write(Method::DELETE, &path, 5), 204).await;
    let id = "a162cc32-1b02-4c44-8b36-68d67b2c14f1";
    let progress = json!({"id":id,"date":"2026-01-14","measurements":[{"name":"Weight","kind":"weight","unit":"kg","value":70.125}]});
    let saved = check(
        write(Method::POST, "body-check-ins", 6).json(&progress),
        201,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(saved["measurements"][0]["value"], 70.13);
    let path = format!("body-check-ins/{id}");
    check(write(Method::DELETE, &path, 7), 204).await;
    check(get(&path), 404).await;

    let activity = "22de9f6f-9335-433c-9b8a-72dbb202532f";
    let mut log = json!({"id":activity,"title":"Lunch walk","sport":"walk","startedAt":"2025-07-01T12:00:00.000Z","durationSeconds":900,"visibility":"private","caloriesKcal":55,"exercises":[]});
    let saved = check(write(Method::POST, "workouts", 8).json(&log), 201)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(saved["caloriesKcal"], 55);
    let path = format!("workouts/{activity}");
    let item = check(get(&format!("{path}?timeZone=America/Toronto")), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(item, saved);
    check(get(&format!("{path}?timeZone=unknown")), 422).await;
    check(
        client
            .post(fitness(&format!("{path}/refresh")))
            .bearer_auth(token),
        422,
    )
    .await;
    log["notes"] = Value::Null;
    log["distanceMeters"] = json!(1000);
    log["averageHeartRateBpm"] = Value::Null;
    let changed = check(write(Method::PUT, &path, 9).json(&log), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(changed["distanceMeters"], 1000);
    check(write(Method::DELETE, &path, 10), 204).await;
    let live = "5707a888-428f-41b2-848c-8f5725592f42";
    // The clock of the phone is ahead.
    let ahead = chrono::Utc::now() + chrono::TimeDelta::minutes(2);
    let start =
        json!({"id":live,"startedAt":ahead.to_rfc3339_opts(chrono::SecondsFormat::Millis,true)});
    let current = check(write(Method::POST, "live-workout", 11).json(&start), 201)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(current["workout"]["id"], live);
    let stored: chrono::DateTime<chrono::Utc> = current["workout"]["startedAt"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(stored <= chrono::Utc::now());
    // Replay a versioned edit, then read the saved state through the SQL reader.
    let mut edit = current["workout"].clone();
    edit["title"] = json!("App training");
    let save = || write(Method::PUT, &format!("live-workout/{live}"), 13).json(&edit);
    let saved = check(save(), 200).await.json::<Value>().await.unwrap();
    assert_eq!(saved["workout"]["version"], 2);
    assert_eq!(
        check(save(), 200).await.headers()["idempotency-replayed"],
        "true"
    );
    let current = check(get("live-workout"), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(current["workout"], saved["workout"]);
    check(
        write(Method::DELETE, &format!("live-workout/{live}"), 12),
        204,
    )
    .await;
    check(write(Method::POST, "live-workout", 11).json(&start), 404).await;
}

/// A refused workout or routine names the field. Nothing is saved then, so the
/// same key and id are free for the corrected one.
pub async fn refusals(client: &Client, token: &str) {
    let write = |method: Method, path: &str, n: u32| {
        client
            .request(method, format!("{URL}/api/v1/fitness/{path}"))
            .bearer_auth(token)
            .header(
                "Idempotency-Key",
                format!("1f0b7a52-64d1-4e0c-9a37-{n:012}"),
            )
    };
    let issue = async |request, path: &str, message: &str| {
        let body: Value = check(request, 422).await.json().await.unwrap();
        assert_eq!(
            body["error"],
            json!({"code":"invalid_request","message":"The request is not valid.",
                "issues":[{"path":path,"message":message}]})
        );
    };
    let future = "must not be in the future";
    let choose = "Choose an available exercise.";
    let empty = "Add at least one set with a value.";
    let (kept, removed) = (
        "0d4fc0a4-2f5b-4c0e-8b43-5b1f6f0c9a01",
        "0d4fc0a4-2f5b-4c0e-8b43-5b1f6f0c9a02",
    );
    for (n, id) in [(1, kept), (2, removed)] {
        let made = json!({"id":id,"name":format!("Refusal {n}"),"trackingType":"duration",
            "primaryMuscles":["biceps"],"secondaryMuscles":[]});
        check(write(Method::POST, "exercises", n).json(&made), 201).await;
    }
    let set = json!({"kind":"working","weightKg":null,"reps":null,"durationSeconds":45,"distanceMeters":null});
    let uses = |ids: &[&str]| -> Value {
        ids.iter()
            .map(|id| json!({"exerciseId":id,"sets":[set]}))
            .collect()
    };
    let (old, new) = (
        "b7a2c1de-93f4-4d52-8e6b-7f0a1c2d3e01",
        "b7a2c1de-93f4-4d52-8e6b-7f0a1c2d3e02",
    );
    let workout = |id: &str, exercises: Value| {
        json!({"id":id,"title":"Lift","notes":null,"sport":"strength","startedAt":"2025-07-01T12:00:00.000Z",
            "durationSeconds":900,"distanceMeters":null,"averageHeartRateBpm":null,"visibility":"private",
            "exercises":exercises})
    };
    let plan_set = json!({"kind":"working","weightKg":null,"reps":null,"repRange":null,"durationSeconds":45,"distanceMeters":null});
    let routine = |id: &str, ids: &[&str]| {
        let exercises: Value = ids
            .iter()
            .map(|id| json!({"exerciseId":id,"notes":null,"restSeconds":null,"supersetGroup":null,"sets":[plan_set]}))
            .collect();
        json!({"id":id,"name":"Plan","notes":null,"exercises":exercises})
    };
    let (log, lifts) = (Method::POST, "workouts");
    check(
        write(log.clone(), lifts, 3).json(&workout(old, uses(&[removed]))),
        201,
    )
    .await;
    check(
        write(log.clone(), "routines", 4).json(&routine(old, &[removed])),
        201,
    )
    .await;
    check(
        write(Method::DELETE, &format!("exercises/{removed}"), 5),
        204,
    )
    .await;

    let mut later = workout(new, uses(&[kept]));
    later["startedAt"] = json!("2999-01-01T00:00:00.000Z");
    let mut nothing = uses(&[kept]);
    nothing[0]["sets"][0] = json!({"kind":"working","weightKg":null,"reps":8,"durationSeconds":null,"distanceMeters":null});
    let stranger = "0d4fc0a4-2f5b-4c0e-8b43-5b1f6f0c9a03";
    let post = |body: Value| write(log.clone(), lifts, 6).json(&body);
    issue(post(later.clone()), "startedAt", future).await;
    issue(
        post(workout(new, uses(&[kept, removed]))),
        "exercises.1.exerciseId",
        choose,
    )
    .await;
    issue(
        post(workout(new, uses(&[stranger, kept]))),
        "exercises.0.exerciseId",
        choose,
    )
    .await;
    issue(post(workout(new, nothing.clone())), "exercises", empty).await;
    check(post(workout(new, uses(&[kept]))), 201).await;

    // One that was removed can stay where it was.
    let path = format!("workouts/{new}");
    let change = |body: Value| write(Method::PUT, &path, 7).json(&body);
    issue(change(later), "startedAt", future).await;
    issue(
        change(workout(new, uses(&[kept, kept, removed]))),
        "exercises.2.exerciseId",
        choose,
    )
    .await;
    issue(change(workout(new, nothing)), "exercises", empty).await;
    check(change(workout(new, uses(&[kept, kept]))), 200).await;
    let path = format!("workouts/{old}");
    let both = |ids: &[&str]| write(Method::PUT, &path, 8).json(&workout(old, uses(ids)));
    issue(both(&[removed, stranger]), "exercises.1.exerciseId", choose).await;
    check(both(&[removed, kept]), 200).await;

    let post = |ids: &[&str]| write(log.clone(), "routines", 9).json(&routine(new, ids));
    issue(post(&[kept, removed]), "exercises.1.exerciseId", choose).await;
    check(post(&[kept]), 201).await;
    let path = format!("routines/{old}");
    let change = |ids: &[&str]| write(Method::PUT, &path, 10).json(&routine(old, ids));
    issue(
        change(&[stranger, removed]),
        "exercises.0.exerciseId",
        choose,
    )
    .await;
    check(change(&[removed, kept]), 200).await;

    let start = json!({"id":old,"startedAt":"2999-01-01T00:00:00.000Z"});
    issue(
        write(log.clone(), "live-workout", 11).json(&start),
        "startedAt",
        future,
    )
    .await;

    // Any other field, in each kind of body.
    let words = "must be 1 to 200 characters";
    let mut sent = workout(stranger, uses(&[kept]));
    sent["title"] = json!(" ");
    issue(write(log.clone(), lifts, 20).json(&sent), "title", words).await;
    let mut sent = workout(new, uses(&[kept, kept]));
    sent["exercises"][1]["sets"][0]["reps"] = json!(1001);
    issue(
        write(Method::PUT, &format!("workouts/{new}"), 21).json(&sent),
        "exercises.1.sets.0.reps",
        "must be a whole number from 0 to 1000",
    )
    .await;
    let mut sent = routine(old, &[kept]);
    sent["exercises"][0]["sets"][0]["repRange"] = json!({"min":9,"max":5});
    issue(
        write(Method::PUT, &format!("routines/{old}"), 22).json(&sent),
        "exercises.0.sets.0.repRange.min",
        "must be at most max",
    )
    .await;
    let walk = json!({"id":stranger,"title":"Walk","sport":"walk","startedAt":"2025-07-01T12:00:00.000Z",
        "durationSeconds":900,"visibility":"private","exercises":[]});
    check(write(log.clone(), lifts, 23).json(&walk), 201).await;
    issue(
        write(
            log.clone(),
            &format!("workouts/{stranger}/save-as-routine"),
            24,
        )
        .json(&json!({"id":stranger})),
        "workout",
        "Only strength workouts can be saved as routines.",
    )
    .await;
    let start = |id: &str| {
        write(log.clone(), "live-workout", 25)
            .json(&json!({"id":id,"startedAt":chrono::Utc::now()}))
    };
    issue(start("x"), "id", "Expected a new UUID").await;
    let live: Value = check(start(old), 201).await.json().await.unwrap();
    let mut live = live["workout"].clone();
    live["title"] = json!("");
    let path = format!("live-workout/{old}");
    issue(write(Method::PUT, &path, 26).json(&live), "title", words).await;
    live["title"] = json!("Lift");
    live["endedAt"] = json!("now");
    issue(
        write(log.clone(), &format!("{path}/finish"), 27).json(&live),
        "endedAt",
        "must be a time such as 2026-12-01T17:30:00.000Z",
    )
    .await;
    for (n, path) in [
        (12, format!("workouts/{old}")),
        (13, format!("workouts/{new}")),
        (14, format!("routines/{old}")),
        (15, format!("routines/{new}")),
        (16, format!("exercises/{kept}")),
        (17, format!("workouts/{stranger}")),
        (18, path),
    ] {
        check(write(Method::DELETE, &path, n), 204).await;
    }
}

/// Refusals of a live workout with a code that tells the app what to do.
pub async fn over_limits(client: &Client, auth: &sqlx::PgPool) {
    let app = check(sign_in(client, auth, "odd-gmt", Way::App).await, 200).await;
    let token = app.headers()["set-auth-token"].to_str().unwrap();
    let send = async |method: Method, path: &str, sent: &Value, status: u16| {
        let request = client
            .request(method, format!("{URL}/api/v1/fitness/{path}"))
            .bearer_auth(token)
            .header("Idempotency-Key", uuid::Uuid::new_v4().to_string());
        body(request.json(sent), status).await
    };
    let long: uuid::Uuid = sqlx::query_scalar("SELECT sharing_test.long_routine('odd-gmt')")
        .fetch_one(auth)
        .await
        .unwrap();
    let id = uuid::Uuid::new_v4();
    let start = json!({"id":id,"startedAt":chrono::Utc::now(),"routineId":long});
    let refused = send(Method::POST, "live-workout", &start, 409).await;
    assert_eq!(refused["error"]["code"], "routine_over_limits");

    // Two devices start from the same version. The second adds to the 40 of the first.
    let exercise = uuid::Uuid::new_v4();
    let made = json!({"id":exercise,"name":"Long","trackingType":"reps_only","primaryMuscles":[],"secondaryMuscles":[]});
    send(Method::POST, "exercises", &made, 201).await;
    let start = json!({"id":id,"startedAt":chrono::Utc::now()});
    let mut live = send(Method::POST, "live-workout", &start, 201).await["workout"].take();
    let path = format!("live-workout/{id}");
    let plan = json!({"weightKg":null,"reps":null,"durationSeconds":null,"distanceMeters":null});
    let row = || {
        json!({"key":uuid::Uuid::new_v4(),"exerciseId":exercise,"restSeconds":null,"sets":[
            {"key":uuid::Uuid::new_v4(),"kind":"working","weightKg":null,"reps":5,"durationSeconds":null,
             "distanceMeters":null,"completed":true,"completedAt":null,"planned":plan}]})
    };
    // Two wrong ways to finish it. The exercise counts only repetitions.
    let finish = format!("{path}/finish");
    let mut wrong = live.clone();
    wrong["exercises"] = json!([row()]);
    wrong["endedAt"] = json!(chrono::Utc::now());
    wrong["visibility"] = json!("private");
    wrong["workoutId"] = Value::Null;
    let refused = send(Method::POST, &finish, &wrong, 422).await;
    assert_eq!(refused["error"]["issues"][0]["path"], "workoutId");
    wrong.as_object_mut().unwrap().remove("workoutId");
    wrong["exercises"][0]["sets"][0]["reps"] = Value::Null;
    wrong["exercises"][0]["sets"][0]["durationSeconds"] = json!(45);
    let refused = send(Method::POST, &finish, &wrong, 422).await;
    assert_eq!(
        refused["error"]["issues"],
        json!([{"path":"exercises","message":"Add at least one set with a value."}])
    );

    live["exercises"] = (0..40).map(|_| row()).collect();
    let first = send(Method::PUT, &path, &live, 200).await;
    live["exercises"] = json!([row()]);
    let refused = send(Method::PUT, &path, &live, 409).await;
    assert_eq!(refused["error"]["code"], "workout_over_limits");
    live["endedAt"] = json!(chrono::Utc::now());
    live["visibility"] = json!("private");
    let refused = send(Method::POST, &finish, &live, 409).await;
    assert_eq!(refused["error"]["code"], "workout_over_limits");
    // Together they are short enough, so the app is told to save first.
    live["exercises"] = json!([]);
    let refused = send(Method::POST, &finish, &live, 409).await;
    assert_eq!(refused["error"]["code"], "version_conflict");
    let request = client
        .get(format!("{URL}/api/v1/fitness/live-workout"))
        .bearer_auth(token);
    assert_eq!(body(request, 200).await["workout"], first["workout"]);
}
