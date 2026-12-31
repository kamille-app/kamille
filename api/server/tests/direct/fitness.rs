use super::{ORIGIN, URL, check};
use reqwest::{Client, Method};
use serde_json::{Value, json};

pub async fn run(client: &Client, cookie: &str, token: &str) {
    let get = |path: &str| {
        client
            .get(format!("{URL}/api/fitness/{path}"))
            .header("cookie", cookie)
    };
    let write = |verb: Method, path: &str| {
        client
            .request(verb, format!("{URL}/api/fitness/{path}"))
            .header("cookie", cookie)
            .header("origin", ORIGIN)
    };
    for path in [
        "summary",
        "routines",
        "progress",
        "exercises",
        "exercises/search?q=curl",
    ] {
        check(get(path), 200).await;
    }
    check(
        client
            .get(format!("{URL}/api/fitness/progress"))
            .bearer_auth(token),
        401,
    )
    .await;
    // The SPA uses this response to offer to start a new workout.
    assert_eq!(
        check(get("live"), 404).await.json::<Value>().await.unwrap(),
        json!({"error":"Workout not found"})
    );
    check(get("workouts/not-an-id"), 404).await;
    check(get("exercises/search?muscle=nonsense"), 400).await;
    for action in ["hevy", "refresh"] {
        check(
            write(
                Method::POST,
                &format!("workouts/764395c3-09cc-49dd-9f20-93d987122fac/{action}"),
            ),
            404,
        )
        .await;
    }

    let saved=check(write(Method::POST,"progress").json(&json!({"recordedAt":"2026-01-14","measurements":[{"kind":"weight","unit":"lbs","name":"Weight","value":150}]})),201).await.json::<Value>().await.unwrap();
    let id = saved["id"].as_str().unwrap();
    check(get("progress"), 200).await;
    check(write(Method::DELETE, &format!("progress/{id}")), 200).await;
    check(write(Method::DELETE, &format!("progress/{id}")), 404).await;
    check(
        write(Method::POST, "progress").json(&json!({"recordedAt":"2026-02-29","measurements":[]})),
        400,
    )
    .await;
    check(
        write(Method::POST, "progress").json(
            &json!({"recordedAt":"2026-01-12","fileIds":["764395c3-09cc-49dd-9f20-93d987122fac"]}),
        ),
        400,
    )
    .await;
    let exercise=check(write(Method::POST,"exercises").json(&json!({"name":"Direct curl","trackingType":"weight_reps","primaryMuscles":["biceps","biceps"],"secondaryMuscles":["biceps","forearms"]})),201).await.json::<Value>().await.unwrap();
    assert_eq!(exercise["secondaryMuscles"], json!(["forearms"]));
    let custom = format!("exercises/custom/{}", exercise["id"].as_str().unwrap());
    check(
        write(Method::PATCH, &custom).json(&json!({"name":"Direct curl edited"})),
        200,
    )
    .await;

    let plan = json!([{"exerciseId":exercise["id"],"sets":[{"weightKg":"30.75","reps":12,"setType":"normal"}]}]);
    let routine = "b1645e2f-66e2-494e-b8e6-a1a141248ffe";
    let copy = "6534f9ee-42db-44ff-8690-031bc8ac5e96";
    let converted = "37570b70-31d4-40d1-9ffa-f78c90c44948";
    let draft = json!({"name":"New session","exercises":plan,"id":routine});
    check(write(Method::POST, "routines").json(&draft), 201).await;
    check(write(Method::POST, "routines").json(&draft), 200).await;
    check(
        write(Method::PATCH, &format!("routines/{routine}")).json(&draft),
        200,
    )
    .await;
    check(get(&format!("page-data/routine?id={routine}")), 200).await;
    check(
        write(Method::POST, &format!("routines/{routine}/duplicate")).json(&json!({"id":copy})),
        201,
    )
    .await;
    let id = "3064e0b5-aeb6-49a8-9049-21d786e40501";
    let mut session = json!({"id":id,"kind":"strength","title":"Log","visibility":"private","date":"2025-11-02","timeZone":"America/New_York","startTime":"01:25","durationSec":3600,"exercises":plan});
    check(write(Method::POST, "workouts").json(&session), 201).await;
    check(write(Method::POST, "workouts").json(&session), 200).await;
    let path = format!("workouts/{id}");
    let view = check(get(&path), 200).await.json::<Value>().await.unwrap();
    assert_eq!(view["activity"]["startTime"], "2025-11-02T05:25:00.000Z");
    assert_eq!(view["volumeKg"], 369.0);
    check(write(Method::POST, &format!("{path}/refresh")), 400).await;
    check(
        write(Method::POST, &format!("{path}/routine")).json(&json!({"id":converted})),
        201,
    )
    .await;
    session["visibility"] = json!("followers");
    session["preservedStart"] = json!("2025-11-02T06:25:12.000Z");
    check(write(Method::PATCH, &path).json(&session), 200).await;
    let view = check(get(&path), 200).await.json::<Value>().await.unwrap();
    assert_eq!(view["activity"]["visibility"], "followers");
    assert_eq!(view["activity"]["startTime"], "2025-11-02T06:25:12.000Z");
    session["date"] = json!("2025-03-09");
    session["startTime"] = json!("02:10");
    check(write(Method::PATCH, &path).json(&session), 400).await;
    check(write(Method::DELETE, &path), 204).await;
    check(get(&path), 404).await;
    let start = check(
        write(Method::POST, "live").json(&json!({"routineId":routine})),
        201,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    let live = &start["workout"];
    let live_path = format!("live/{}", live["id"].as_str().unwrap());
    check(get("live"), 200).await;
    check(get(&live_path), 200).await;
    check(write(Method::POST, "live").json(&json!({})), 409).await;
    let mut save = json!({"title":"Device A","version":1,"clientId":"direct-device-a","document":live["document"]});
    check(write(Method::PATCH, &live_path).json(&save), 200).await;
    save["clientId"] = json!("direct-device-b");
    save["document"]["exercises"][0]["sets"][0]["completed"] = json!(true);
    let merged = check(write(Method::PATCH, &live_path).json(&save), 409)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(merged["conflict"], true);
    assert_eq!(
        merged["workout"]["document"]["exercises"][0]["sets"][0]["completed"],
        true
    );
    save["version"] = merged["workout"]["version"].clone();
    save["timeZone"] = json!("UTC");
    save["activityId"] = live["activityId"].clone();
    let finish = format!("{live_path}/finish");
    check(write(Method::POST, &finish).json(&save), 200).await;
    let replay = check(write(Method::POST, &finish).json(&save), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(replay["replayed"], true);
    // The SPA uses this response to offer to start a new workout.
    assert_eq!(
        check(get("live"), 404).await.json::<Value>().await.unwrap(),
        json!({"error":"Workout not found"})
    );
    let live_saved = format!("workouts/{}", live["activityId"].as_str().unwrap());
    let view = check(get(&live_saved), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(view["volumeKg"], 369.0);
    check(write(Method::DELETE, &live_saved), 204).await;
    let blank = check(write(Method::POST, "live").json(&json!({})), 201)
        .await
        .json::<Value>()
        .await
        .unwrap();
    check(
        write(
            Method::DELETE,
            &format!("live/{}", blank["workout"]["id"].as_str().unwrap()),
        ),
        204,
    )
    .await;
    for rid in [routine, copy, converted] {
        check(write(Method::DELETE, &format!("routines/{rid}")), 204).await;
    }
    check(write(Method::DELETE, &custom), 200).await;
}
