use super::{
    URL, check, database,
    direct_connector_handshake::grant,
    direct_sharing::{Person, Way, body},
};
use reqwest::{Method, RequestBuilder, Response, header};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use std::time::Duration;
use tokio::task::JoinHandle;
use uuid::Uuid;

const DAY: &str = "2026-03-04";

/// Says that the same request can be sent again, in the words of its route.
pub async fn come_back(reply: Response) {
    let path = reply.url().path().to_owned();
    assert_eq!(reply.status(), 503, "{path}");
    assert_eq!(reply.headers()[header::RETRY_AFTER], "5", "{path}");
    let reply: Value = reply.json().await.unwrap();
    let error = &reply["error"];
    let message = error.as_str().or(error["message"].as_str()).unwrap();
    assert!(message.contains("Nothing was wrong"), "{path}: {message}");
}

/// Until so many of the server's connections for changes wait, or the first
/// request gave up.
pub async fn waiting(writer: &PgPool, count: i64, first: &JoinHandle<Response>) {
    while !first.is_finished()
        && count
            > sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM pg_stat_activity
                 WHERE datname=current_database() AND application_name='kamille-api-writer'
                   AND wait_event_type='Lock'",
            )
            .fetch_one(writer)
            .await
            .unwrap()
    {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// What was there before and after the changes of `turns`.
pub struct Seen {
    before: Value,
    after: Value,
}
impl Seen {
    /// The account itself, and the two that see it or hear of it.
    const PEOPLE: [&str; 3] = ["sharing-other", "sharing-owner", "sharing-friend"];

    /// The rows of all of them, and what a friend sees of them.
    async fn now(friend: &Person<'_>, auth: &PgPool) -> Value {
        let mut all = json!({});
        for id in Self::PEOPLE {
            all[id] = sqlx::query_scalar("SELECT sharing_test.owned($1)")
                .bind(id)
                .fetch_one(auth)
                .await
                .unwrap();
        }
        for path in ["feed?timeZone=UTC&limit=50", "notifications"] {
            all[path] = body(friend.get(Way::App, path), 200).await;
        }
        all
    }
    /// How many rows came to a table of an account.
    pub fn more(&self, id: &str, table: &str) -> usize {
        let rows = |seen: &Value| seen[id][table].as_array().unwrap().len();
        rows(&self.after) - rows(&self.before)
    }
    pub fn feed_changed(&self) -> bool {
        let path = "feed?timeZone=UTC&limit=50";
        self.before[path] != self.after[path]
    }
}

/// Sends changes while changes of `tables` have to wait. Five of them wait and
/// take all connections for changes, so that the next five do not even get one.
/// Each is in both places once. Then all have to work, and nothing may have been
/// saved before.
pub async fn turns<const N: usize>(
    friend: &Person<'_>,
    auth: &PgPool,
    writer: &PgPool,
    tables: &[&str],
    changes: impl Fn() -> [(u16, RequestBuilder); N],
) -> Seen {
    let before = Seen::now(friend, auth).await;
    const { assert!(N >= 10 && N.is_multiple_of(5)) };
    for turn in 0..N / 5 {
        let mut held = auth.begin().await.unwrap();
        for table in tables {
            sqlx::query("SELECT sharing_test.hold_changes($1)")
                .bind(table)
                .execute(&mut *held)
                .await
                .unwrap();
        }
        let mut requests: Vec<_> = changes().into_iter().map(|(_, r)| r).collect();
        requests.rotate_left(turn * 5);
        requests.truncate(10);
        let mut replies = Vec::new();
        for (n, request) in requests.into_iter().enumerate() {
            replies.push(tokio::spawn(async { request.send().await.unwrap() }));
            if n == 4 {
                waiting(writer, 5, &replies[0]).await;
            }
        }
        for reply in replies {
            come_back(reply.await.unwrap()).await;
        }
        held.rollback().await.unwrap();
    }
    assert!(
        Seen::now(friend, auth).await == before,
        "something was saved"
    );
    for (status, request) in changes() {
        let reply = check(request, status).await;
        let replayed = reply.headers().get("idempotency-replayed");
        assert!(replayed.is_none_or(|v| v != "true"), "{}", reply.url());
    }
    let after = Seen::now(friend, auth).await;
    Seen { before, after }
}

/// Reads while nobody can read `tables`. Each says that it can be sent again.
pub async fn reads(person: &Person<'_>, auth: &PgPool, tables: &[&str], paths: &[(Way, &str)]) {
    let held = hold(auth, tables).await;
    let mut wrong = vec![];
    for some in paths.chunks(5) {
        let sent = some.iter().map(|(way, path)| {
            let request = person.get(*way, path);
            tokio::spawn(async { request.send().await.unwrap() })
        });
        for reply in sent.collect::<Vec<_>>() {
            let reply = reply.await.unwrap();
            if reply.status() == 503 && reply.headers().contains_key(header::RETRY_AFTER) {
                come_back(reply).await;
            } else {
                wrong.push(format!("{} {}", reply.status(), reply.url()));
            }
        }
    }
    held.rollback().await.unwrap();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Nobody can read or change these tables until the transaction ends.
pub async fn hold(auth: &PgPool, tables: &[&str]) -> Transaction<'static, Postgres> {
    let mut held = auth.begin().await.unwrap();
    for table in tables {
        sqlx::query("SELECT sharing_test.hold($1)")
            .bind(table)
            .execute(&mut *held)
            .await
            .unwrap();
    }
    held
}

/// Changes of nutrition and workouts while the database is busy. Five of them
/// wait for a lock that is held until every answer is there, and take all
/// connections for changes, so that the next ones do not even get one.
pub async fn run(person: &Person<'_>) {
    let bearer = grant(person, "read write").await;
    let keyed = |key: Uuid, path: &str, sent: Value| {
        let mut name = header::HeaderMap::new();
        name.insert("idempotency-key", key.to_string().parse().unwrap());
        person
            .send(Way::App, Method::POST, path, sent)
            .headers(name)
    };
    let water = |key: Uuid| {
        let sent = json!({"id":key,"date":DAY,"time":"06:00","volumeMl":250});
        keyed(key, "nutrition/water", sent)
    };
    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let start = |key: Uuid| {
        keyed(
            key,
            "fitness/live-workout",
            json!({"id":key,"startedAt":now}),
        )
    };
    let web = |path: &str, sent: Value| person.send(Way::Web, Method::POST, path, sent);
    let entry = || {
        let sent = json!({"localDate":DAY,"loggedHour":7,"kind":"quick_add","name":"Busy","caloriesKcal":100});
        web("nutrition/entries", sent)
    };
    let snack = |key: Uuid| {
        let sent = json!({"id":key,"kind":"quick_add","date":DAY,"time":"07:30","name":"Busy too",
            "nutrients":{"caloriesKcal":50}});
        keyed(key, "nutrition/entries", sent)
    };
    let editor = || web("fitness/live", json!({}));
    let assistant = || {
        let sent = json!({"localDate":DAY,"loggedHour":8,"volumeMl":250,"clientRequestId":"busy"});
        person
            .client
            .post(format!("{URL}/mcp"))
            .header("accept", "application/json, text/event-stream")
            .bearer_auth(&bearer)
            .json(&json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
                "params":{"name":"log_water","arguments":sent}}))
    };

    let writer = PgPool::connect(&database("writer", "WRITER_PARITY_DB_PASSWORD"))
        .await
        .unwrap();
    let keys: [Uuid; 5] = std::array::from_fn(|_| Uuid::new_v4());
    let mut held = writer.begin().await.unwrap();
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtext('api-v1-key:'||$1||':'||k)::bigint) FROM unnest($2) k",
    )
    .bind(person.id)
    .bind(keys.map(|k| k.to_string()))
    .execute(&mut *held)
    .await
    .unwrap();
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtext($1||':nutrition:busy')::bigint),
          pg_advisory_xact_lock(hashtext('nutrition-log:'||$1),($2::date-DATE '1900-01-01')*24+7),
          kamille_api_live_editor($1,$3,'start',NULL,NULL)",
    )
    .bind(person.id)
    .bind(DAY)
    .bind(Uuid::new_v4())
    .execute(&mut *held)
    .await
    .unwrap();

    let send = |request: RequestBuilder| tokio::spawn(async { request.send().await.unwrap() });
    let tool = send(assistant());
    waiting(&writer, 1, &tool).await;
    let locked = [water(keys[0]), start(keys[1]), entry(), editor()].map(send);
    waiting(&writer, 5, &tool).await;
    let full = [
        water(keys[2]),
        start(keys[3]),
        snack(keys[4]),
        entry(),
        editor(),
    ]
    .map(send);
    // What Kamille keeps of Spotify comes over the same connections.
    let music = [
        person.get(Way::App, "music/connection"),
        person.get(Way::App, "music/summary"),
        person.get(Way::Web, "integrations/spotify/data"),
    ]
    .map(send);
    // The tools are not reached: who is asking cannot be looked up either.
    let asked = send(assistant());

    for reply in locked.into_iter().chain(full).chain(music) {
        come_back(reply.await.unwrap()).await;
    }
    let reply = asked.await.unwrap();
    if reply.status() == 503 {
        come_back(reply).await;
    }
    let reply: Value = tool.await.unwrap().json().await.unwrap();
    assert_eq!(reply["result"]["isError"], true);
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("Nothing was wrong"), "{text}");
    assert!(text.contains("send the same one"), "{text}");

    // The same requests work afterwards, and none of them was saved before.
    held.rollback().await.unwrap();
    check(water(keys[0]), 201).await;
    check(entry(), 201).await;
    check(snack(keys[4]), 201).await;
    let reply: Value = assistant().send().await.unwrap().json().await.unwrap();
    assert!(reply["result"]["isError"] != true, "{reply}");
    let day = body(person.get(Way::App, &format!("nutrition/days/{DAY}")), 200).await;
    assert_eq!(day["fluid"]["water"].as_array().unwrap().len(), 2);
    assert_eq!(day["entries"].as_array().unwrap().len(), 2);
    let live = body(editor(), 201).await;
    let live = format!("fitness/live/{}", live["workout"]["id"].as_str().unwrap());
    check(
        person.send(Way::Web, Method::DELETE, &live, Value::Null),
        204,
    )
    .await;
    check(start(keys[1]), 201).await;
    let live = format!("fitness/live-workout/{}", keys[1]);
    check(
        person.send(Way::App, Method::DELETE, &live, Value::Null),
        204,
    )
    .await;
    fitness(person, &writer).await;
    saved_but_not_shown(person, &writer).await;
    writer.close().await;
    saved(person, &bearer).await;
    reused(person, &bearer).await;
    signed_in(person).await;
}

/// Changes of fitness in the app that wait for their key, one for each function that saves
/// them. Nothing has these ids, so that is the answer when they are sent again.
async fn fitness(person: &Person<'_>, writer: &PgPool) {
    let changes = [
        (Method::DELETE, "routines", ""),
        (Method::DELETE, "live-workout", ""),
        (Method::DELETE, "exercises", ""),
        (Method::POST, "workouts", "/retry-hevy-export"),
    ]
    .map(|(method, area, end)| {
        let key = Uuid::new_v4();
        (method, format!("fitness/{area}/{key}{end}"), key)
    });
    let send = |(method, path, key): &(Method, String, Uuid)| {
        let mut name = header::HeaderMap::new();
        name.insert("idempotency-key", key.to_string().parse().unwrap());
        let sent = person.send(Way::App, method.clone(), path, Value::Null);
        sent.headers(name)
    };
    let mut held = writer.begin().await.unwrap();
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtext('api-v1-key:'||$1||':'||k)::bigint) FROM unnest($2) k",
    )
    .bind(person.id)
    .bind(changes.each_ref().map(|(_, _, key)| key.to_string()))
    .execute(&mut *held)
    .await
    .unwrap();
    let asked = changes.each_ref().map(send);
    let asked = asked.map(|request| tokio::spawn(async { request.send().await.unwrap() }));
    // All of them are in the database, and none was turned away before.
    waiting(writer, 4, &asked[0]).await;
    assert!(asked.iter().all(|reply| !reply.is_finished()));
    for reply in asked {
        come_back(reply.await.unwrap()).await;
    }
    held.rollback().await.unwrap();
    for change in &changes {
        check(send(change), 404).await;
    }
}

/// The app saves something of fitness and then cannot read it. The same request shows it, and
/// saves nothing twice. Only the read uses the table of an exercise and that of a routine.
async fn saved_but_not_shown(person: &Person<'_>, writer: &PgPool) {
    let auth = PgPool::connect(&database("auth", "AUTH_PARITY_DB_PASSWORD"))
        .await
        .unwrap();
    for (area, table, sent) in [
        (
            "body-check-ins",
            "fitness_progress_entries",
            json!({"date":DAY,"measurements":[{"name":"Weight","kind":"weight","unit":"kg","value":70}]}),
        ),
        (
            "exercises",
            "activity_sets",
            json!({"name":"Busy lift","trackingType":"weight_reps","equipment":null,
                "instructions":null,"primaryMuscles":["lats"],"secondaryMuscles":[]}),
        ),
        (
            "routines",
            "fitness_routine_folders",
            json!({"name":"Busy day","notes":null,"exercises":[]}),
        ),
    ] {
        let id = Uuid::new_v4();
        let send = || {
            let mut sent = sent.clone();
            sent["id"] = json!(id);
            let request = person.send(Way::App, Method::POST, &format!("fitness/{area}"), sent);
            let mut key = header::HeaderMap::new();
            key.insert("idempotency-key", id.to_string().parse().unwrap());
            request.headers(key)
        };
        let ask = || {
            let request = send();
            tokio::spawn(async { request.send().await.unwrap() })
        };
        let (held, reply) = if area == "body-check-ins" {
            // The change uses the table too. So it waits for its next one, and then this
            // request for the table is before that of the read.
            let mut next = auth.begin().await.unwrap();
            sqlx::query("SELECT sharing_test.hold_changes('fitness_progress_measurements')")
                .execute(&mut *next)
                .await
                .unwrap();
            let reply = ask();
            waiting(writer, 1, &reply).await;
            let held = tokio::spawn({
                let auth = auth.clone();
                async move { hold(&auth, &[table]).await }
            });
            let asked = "SELECT EXISTS(SELECT FROM pg_locks WHERE NOT granted
                AND mode='AccessExclusiveLock' AND relation=$1::text::regclass)";
            while !sqlx::query_scalar::<_, bool>(asked)
                .bind(format!("public.{table}"))
                .fetch_one(writer)
                .await
                .unwrap()
            {
                assert!(!reply.is_finished(), "the change did not wait");
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            next.rollback().await.unwrap();
            (held.await.unwrap(), reply)
        } else {
            (hold(&auth, &[table]).await, ask())
        };
        come_back(reply.await.unwrap()).await;
        held.rollback().await.unwrap();
        let reply = check(send(), 201).await;
        let replayed = reply.headers().get("idempotency-replayed");
        assert!(
            replayed.is_some_and(|v| v == "true"),
            "{area} was not saved"
        );
        let shown: Value = reply.json().await.unwrap();
        assert_eq!(shown["id"], json!(id), "{area}");
    }
    auth.close().await;
}

/// Nobody can look up a session. That is not the same as having none.
async fn signed_in(person: &Person<'_>) {
    let auth = PgPool::connect(&database("auth", "AUTH_PARITY_DB_PASSWORD"))
        .await
        .unwrap();
    let mut held = auth.begin().await.unwrap();
    sqlx::query("SELECT sharing_test.hold('session')")
        .execute(&mut *held)
        .await
        .unwrap();
    let water = json!({"id":Uuid::new_v4(),"date":DAY,"time":"06:00","volumeMl":250});
    let start = || person.get(Way::Web, "dashboard/bootstrap");
    let (read, change, app, public, address, first) = tokio::join!(
        person.get(Way::Web, "tasks/filters").send(),
        person
            .send(Way::Web, Method::POST, "fitness/live", json!({}))
            .send(),
        person
            .send(Way::App, Method::POST, "nutrition/water", water)
            .send(),
        // These two also work without a session.
        person
            .get(Way::Web, &format!("social/profile/{}", person.id))
            .send(),
        person
            .get(Way::Web, &format!("profile/address?id={}", person.id))
            .send(),
        // The dashboard asks this one first, and leaves for the sign-in on a 401.
        start().send(),
    );
    held.rollback().await.unwrap();
    auth.close().await;
    for reply in [read, change, app, public, address, first] {
        come_back(reply.unwrap()).await;
    }
    assert_eq!(body(start(), 200).await["user"]["id"], person.id);
    let nobody = person.client.get(format!("{URL}/api/dashboard/bootstrap"));
    assert_eq!(body(nobody, 401).await, json!({"user":null}));
}

/// The result of a tool.
pub async fn tool(person: &Person<'_>, bearer: &str, name: &str, sent: Value) -> Value {
    let sent = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":name,"arguments":sent}});
    let request = person.client.post(format!("{URL}/mcp"));
    let request = request
        .header("accept", "application/json, text/event-stream")
        .bearer_auth(bearer)
        .json(&sent);
    let mut reply = check(request, 200).await.json::<Value>().await.unwrap();
    reply["result"].take()
}

/// A tool says that the same call can be sent again.
pub fn call_again(reply: &Value) {
    assert_eq!(reply["isError"], true, "{reply}");
    let text = reply["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("Nothing was wrong"), "{text}");
}

/// An ID that comes again with other fields may have been meant as a repeat, so
/// the refusal says how to repeat the call. Some of these come from SQL.
async fn reused(person: &Person<'_>, bearer: &str) {
    let day = "2026-03-06";
    let weight = |value: u8| json!([{"name":"Weight","kind":"weight","unit":"kg","value":value}]);
    for (name, first, second) in [
        (
            "log_water",
            json!({"localDate":day,"loggedHour":9,"volumeMl":250}),
            json!({"localDate":day,"loggedHour":9,"volumeMl":300}),
        ),
        (
            "save_recipe",
            json!({"name":"One","servings":2,"ingredients":["x"],"onlyMe":true}),
            json!({"name":"Two","servings":2,"ingredients":["x"],"onlyMe":true}),
        ),
        (
            "log_activity",
            json!({"sport":"walk","startTime":"2026-03-06T08:00:00Z","durationSec":600}),
            json!({"sport":"walk","startTime":"2026-03-06T08:00:00Z","durationSec":900}),
        ),
        (
            "log_measurements",
            json!({"recordedOn":day,"measurements":weight(70)}),
            json!({"recordedOn":day,"measurements":weight(71)}),
        ),
    ] {
        let send = async |mut sent: Value| {
            sent["clientRequestId"] = json!("used again");
            tool(person, bearer, name, sent).await
        };
        let saved = send(first.clone()).await;
        assert!(saved["isError"] != true, "{name}: {saved}");
        let refused = send(second).await;
        assert_eq!(refused["isError"], true, "{name}");
        let text = refused["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("send the same fields again"),
            "{name}: {text}"
        );
        let repeated = send(first).await;
        assert!(repeated["isError"] != true, "{name}: {repeated}");
    }
}

/// The tools save something and then cannot read it again. An error would make
/// the assistant repeat them, so the answer is that it is saved.
async fn saved(person: &Person<'_>, bearer: &str) {
    let day = "2026-03-05";
    let call = async |name: &str, sent: Value| {
        let reply = tool(person, bearer, name, sent).await;
        assert!(reply["isError"] != true, "{name}: {reply}");
        let text = reply["content"][0]["text"].as_str().unwrap();
        // The data is JSON in a marked block.
        let data = text.lines().find(|l| l.starts_with('{')).unwrap();
        let data = serde_json::from_str::<Value>(data).unwrap();
        (text.to_owned(), data)
    };
    let food =
        json!({"localDate":day,"loggedHour":9,"caloriesKcal":100,"clientRequestId":"saved food"});
    let (_, food) = call("log_quick_add", food).await;
    let food =
        |id: &str| json!({"entryId":food["entry"]["id"],"caloriesKcal":200,"clientRequestId":id});
    let water =
        json!({"localDate":day,"loggedHour":9,"volumeMl":250,"clientRequestId":"saved water"});
    let status = json!({"localDate":day,"status":"incomplete","clientRequestId":"saved day"});
    let recipe = json!({"name":"Saved","servings":2,"ingredients":["x"],"onlyMe":true,
        "clientRequestId":"saved recipe"});
    let (_, first) = call("save_recipe", recipe.clone()).await;
    let edit = json!({"recipeId":first["recipe"]["id"],"version":first["recipe"]["version"],
        "servings":4,"clientRequestId":"saved edit"});
    call("edit_recipe", edit.clone()).await;
    // Two more entries: one to delete, and one to restore.
    let other = async |id: &str| {
        let sent = json!({"localDate":day,"loggedHour":10,"caloriesKcal":50,"clientRequestId":id});
        call("log_quick_add", sent).await.1["entry"]["id"].clone()
    };
    let (kept, gone) = (other("kept").await, other("gone").await);
    let entry = |id: &Value, call: &str| json!({"entryId":id,"clientRequestId":call});
    call("delete_food_entry", entry(&kept, "saved first")).await;

    let auth = PgPool::connect(&database("auth", "AUTH_PARITY_DB_PASSWORD"))
        .await
        .unwrap();
    let mut held = auth.begin().await.unwrap();
    // Only the reads use these two. The recipe's changes are asked for again,
    // because saving one needs its ingredients too.
    sqlx::query(
        "SELECT sharing_test.hold('nutrition_meal_photos'),sharing_test.hold('recipe_ingredients')",
    )
    .execute(&mut *held)
    .await
    .unwrap();
    let (water_then, status_then, food_then, recipe_then) = tokio::join!(
        call("log_water", water.clone()),
        call("set_nutrition_day_status", status),
        call("update_food_entry", food("saved change")),
        call("save_recipe", recipe),
    );
    let (edit_then, gone_then, kept_then) = tokio::join!(
        call("edit_recipe", edit),
        call("delete_food_entry", entry(&gone, "saved delete")),
        call("restore_food_entry", entry(&kept, "saved restore")),
    );
    held.rollback().await.unwrap();
    auth.close().await;
    for (text, _) in [
        &water_then,
        &status_then,
        &food_then,
        &recipe_then,
        &edit_then,
        &gone_then,
        &kept_then,
    ] {
        assert!(text.contains("do not repeat this call"), "{text}");
    }
    assert_eq!(water_then.1["fluid"], Value::Null);
    assert!(water_then.1["water"]["id"].is_string());
    assert_eq!(status_then.1["day"], Value::Null);
    assert_eq!(food_then.1["entry"]["caloriesKcal"].as_f64(), Some(200.));
    assert_eq!(recipe_then.1["recipe"], Value::Null);
    assert_eq!(recipe_then.1["recipeId"], first["recipe"]["id"]);
    assert_eq!(edit_then.1["recipe"], Value::Null);
    assert_eq!(edit_then.1["recipeId"], first["recipe"]["id"]);
    assert_eq!(edit_then.1["notCountedNow"], Value::Null);
    for (then, id) in [(&gone_then, &gone), (&kept_then, &kept)] {
        assert_eq!(then.1["day"], Value::Null);
        assert_eq!(then.1["entry"]["id"], *id);
    }

    // All of it is saved, and the same call again saves nothing twice.
    let (text, again) = call("log_water", water).await;
    assert!(!text.contains("do not repeat"), "{text}");
    assert_eq!(again["water"]["id"], water_then.1["water"]["id"]);
    let seen = body(person.get(Way::App, &format!("nutrition/days/{day}")), 200).await;
    assert_eq!(seen["fluid"]["water"].as_array().unwrap().len(), 1);
    let calories = &seen["entries"][0]["nutrients"]["caloriesKcal"];
    assert_eq!(calories.as_f64(), Some(200.));
    let left: Vec<_> = seen["entries"].as_array().unwrap().iter().collect();
    assert!(left.iter().any(|e| e["id"] == kept));
    assert!(left.iter().all(|e| e["id"] != gone));
}
