use super::{ORIGIN, URL, check};
use reqwest::{Client, Method};
use serde_json::{Value, json};

pub async fn run(client: &Client, cookie: &str, token: &str) {
    let get = |path: &str| {
        client
            .get(format!("{URL}/api/{path}"))
            .header("cookie", cookie)
    };
    let write = |verb: Method, path: &str| {
        client
            .request(verb, format!("{URL}/api/{path}"))
            .header("cookie", cookie)
            .header("origin", ORIGIN)
    };
    for path in [
        "nutrition/week?start=2026-01-01",
        "nutrition/profile",
        "nutrition/day?date=2026-01-01",
        "recipes",
        "recipes?scope=friends",
        "nutrition/entries?date=2026-01-01",
        "nutrition/foods/usual?date=2026-01-01&hour=0",
        "nutrition/foods/custom",
        "nutrition/foods/recipes",
        "nutrition/foods/recents",
        "recipes/sharing",
    ] {
        check(get(path), 200).await;
    }
    check(
        client
            .get(format!("{URL}/api/nutrition/profile"))
            .bearer_auth(token),
        401,
    )
    .await;
    check(get("nutrition/water?date=2026-02-29"), 400).await;
    check(get("nutrition/entries/not-an-id"), 404).await;
    check(get("nutrition/foods/search?q=a"), 400).await;
    check(get("nutrition/foods/barcode/abc"), 400).await;
    check(get("nutrition/food-pictures/search?q=bread"), 404).await;
    check(get("nutrition/food-pictures/search?key=bread&q=a"), 400).await;
    check(
        write(Method::POST, "nutrition/photos/uploads")
            .json(&json!({"contentType":"image/svg+xml","sizeBytes":512})),
        400,
    )
    .await;
    check(write(Method::POST,"nutrition/photos/uploads").json(&json!({"contentType":"image/jpeg","sizeBytes":512,"entryIds":["764395c3-09cc-49dd-9f20-93d987122fac"]})),404).await;
    check(
        write(
            Method::POST,
            "nutrition/photos/uploads/764395c3-09cc-49dd-9f20-93d987122fac/attach",
        ),
        404,
    )
    .await;
    check(write(Method::PUT, "nutrition/food-pictures/own"), 410).await;
    check(
        write(Method::POST, "nutrition/food-pictures/own")
            .json(&json!({"key":"bread","uploadId":"764395c3-09cc-49dd-9f20-93d987122fac"})),
        404,
    )
    .await;
    check(
        write(Method::PUT, "nutrition/food-pictures").json(&json!({"key":"bread","code":"abc"})),
        400,
    )
    .await;
    check(
        write(Method::DELETE, "nutrition/food-pictures?key=notlogged"),
        404,
    )
    .await;
    check(
        write(Method::POST, "recipes/match").json(&json!({"term":"abc","foods":[]})),
        400,
    )
    .await;
    let single = check(
        write(Method::POST, "recipes/match").json(&json!({"text":"2 g x"})),
        200,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(single["suggestion"]["amount"], 2.0);
    assert!(
        single["suggestion"]["candidates"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let blocked = check(
        write(Method::POST, "recipes/import")
            .json(&json!({"url":"https://127.0.0.1/soup?utm_campaign=abc#top"})),
        400,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(blocked["code"], "blocked");
    assert_eq!(blocked["sourceUrl"], "https://127.0.0.1/soup");
    check(
        write(Method::POST, "recipes/import").json(&json!({"url":"file:///private"})),
        400,
    )
    .await;
    check(
        write(Method::POST, "nutrition/entries/remove").json(&json!({"ids":[]})),
        400,
    )
    .await;
    check(
        write(Method::PUT, "recipes/sharing").json(&json!({"defaultVisibility":"public"})),
        400,
    )
    .await;
    // The same request again is saved again, not refused as a repeat.
    for _ in 0..2 {
        let sharing = check(
            write(Method::PUT, "recipes/sharing")
                .json(&json!({"defaultVisibility":"private","domain":"watching"})),
            200,
        )
        .await
        .json::<Value>()
        .await
        .unwrap();
        assert_eq!(sharing["sharing"]["defaultVisibility"], "private");
    }

    let goal = |body: Value| write(Method::PUT, "nutrition/fluid-goal").json(&body);
    check(goal(json!({"data":{"goalMl":1200}})), 400).await;
    check(goal(json!({"goalMl":499.9})), 400).await;
    check(goal(json!({"goalMl":1820.6})), 200).await;
    let water = |body: Value| write(Method::POST, "nutrition/water").json(&body);
    check(
        water(json!({"localDate":"2026-01-01","loggedHour":7,"volumeTenthsMl":500})),
        400,
    )
    .await;
    let data = json!({"localDate":"2026-01-01","loggedHour":7,"volumeMl":235.37,"clientRequestId":"  direct water "});
    let saved = check(water(data.clone()), 201)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(saved["water"]["volumeMl"], 235.4);
    assert_eq!(saved["water"]["loggedMinute"], 0);
    let replay = check(water(data.clone()), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(replay["water"], saved["water"]);
    assert_eq!(replay["replayed"], true);
    let mut changed = data.clone();
    changed["volumeMl"] = json!(300);
    check(water(changed), 409).await;
    let fluid = check(get("nutrition/water?date=2026-01-01"), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(fluid["fluid"]["goalMl"].as_f64(), Some(1821.));
    assert_eq!(fluid["fluid"]["waterMl"], 235.4);
    check(
        write(
            Method::DELETE,
            &format!("nutrition/water/{}", saved["water"]["id"].as_str().unwrap()),
        ),
        200,
    )
    .await;
    check(water(data), 404).await;

    let mut food = json!({"name":" Rye bread ","barcode":"123456780777","basis":"per_serving","servingLabel":" slice ","servingGrams":40,"caloriesKcal":103.4,"proteinG":2.5,"carbsG":15,"fatG":1,"fiberG":1.1});
    let saved = check(
        write(Method::POST, "nutrition/foods/custom").json(&food),
        201,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(saved["food"]["caloriesKcal"].as_f64(), Some(258.5));
    assert_eq!(saved["food"]["name"], "Rye bread");
    let path = format!(
        "nutrition/foods/custom/{}",
        saved["food"]["id"].as_str().unwrap()
    );
    food["name"] = json!("Brown bread");
    check(write(Method::PATCH, &path).json(&food), 200).await;
    let foods = check(get("nutrition/foods/custom"), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert!(
        foods["foods"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["name"] == "Brown bread")
    );
    let entry=check(write(Method::POST,"nutrition/entries").json(&json!({
        "localDate":"2026-01-02","loggedHour":9,"loggedMinute":31,"kind":"food","foodId":saved["food"]["id"],"servingLabel":"slice",
        "caloriesKcal":500,"userId":"ignored"
    })),201).await.json::<Value>().await.unwrap()["entry"].clone();
    assert_eq!(entry["caloriesKcal"].as_f64(), Some(103.4));
    assert_eq!(entry["loggedMinute"], 31);
    let item = format!("nutrition/entries/{}", entry["id"].as_str().unwrap());
    check(
        write(Method::PATCH, &item).json(&json!({"caloriesKcal":100})),
        400,
    )
    .await;
    let edit = check(
        write(Method::PATCH, &item).json(&json!({"servingQuantity":2,"loggedHour":10})),
        200,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(edit["entry"]["caloriesKcal"].as_f64(), Some(206.8));
    check(write(Method::DELETE, &item), 200).await;
    check(write(Method::POST, &format!("{item}/restore")), 200).await;
    let copy_id = uuid::Uuid::new_v4();
    let batch_id = uuid::Uuid::new_v4();
    for _ in 0..2 {
        check(
            write(Method::POST, "nutrition/entries/copy").json(&json!({
               "localDate":"2026-01-03","copies":[{"id":copy_id,"entryId":entry["id"]}]
            })),
            201,
        )
        .await;
        check(
            write(Method::POST, "nutrition/entries/batch").json(&json!({
               "localDate":"2026-01-03","loggedHour":11,
               "entries":[{"kind":"quick_add","id":batch_id,"caloriesKcal":130,"name":"toast"}]
            })),
            201,
        )
        .await;
    }
    let another_id = uuid::Uuid::new_v4();
    let mixed = check(
        write(Method::POST, "nutrition/entries/copy").json(&json!({
            "localDate":"2026-01-03","copies":[
                {"id":another_id,"entryId":entry["id"]},
                {"id":copy_id,"entryId":entry["id"]}
            ]
        })),
        201,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(mixed["entries"][0]["id"], another_id.to_string());
    assert_eq!(mixed["entries"][1]["id"], copy_id.to_string());
    check(
        write(Method::PATCH, "nutrition/day")
            .json(&json!({"localDate":"2026-01-03","status":"incomplete","notes":"  travel  "})),
        200,
    )
    .await;
    let diary = check(get("nutrition/day?date=2026-01-03"), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(diary["entries"].as_array().unwrap().len(), 3);
    assert!(diary["photos"].is_array());
    check(
        write(Method::POST, "nutrition/entries/remove")
            .json(&json!({"ids":[entry["id"],batch_id,copy_id,another_id]})),
        200,
    )
    .await;
    let barcode = check(get("nutrition/foods/barcode/123456780777"), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(barcode["food"]["id"], saved["food"]["id"]);
    food["servingLabel"] = json!("½ tasse");
    check(write(Method::PATCH, &path).json(&food), 200).await;
    let snack_id = uuid::Uuid::new_v4();
    let toast_id = uuid::Uuid::new_v4();
    let mixed = json!({"localDate":"2026-01-04","loggedHour":9,"entries":[
        {"kind":"quick_add","id":snack_id,"caloriesKcal":20,"name":"fruit"},
        {"kind":"food","id":toast_id,"foodId":saved["food"]["id"],"servingLabel":"½ TASSE","servingQuantity":2}
    ]});
    for _ in 0..2 {
        let response = check(
            write(Method::POST, "nutrition/entries/batch").json(&mixed),
            201,
        )
        .await
        .json::<Value>()
        .await
        .unwrap();
        assert_eq!(response["entries"][1]["servingLabel"], "½ tasse");
        assert_eq!(response["entries"][1]["caloriesKcal"].as_f64(), Some(206.8));
    }
    check(
        write(Method::POST, "nutrition/entries/remove").json(&json!({"ids":[snack_id,toast_id]})),
        200,
    )
    .await;
    check(write(Method::DELETE, &path), 200).await;
    check(
        write(Method::POST, "nutrition/check-ins?today=2026-01-03")
            .json(&json!({"id":batch_id,"decision":"kept"})),
        404,
    )
    .await;
    check(
        write(Method::PUT, "nutrition/goals").json(&json!({"goalType":"gain"})),
        400,
    )
    .await;
    check(write(Method::PUT,"nutrition/program?today=2026-01-03").json(&json!({"mode":"manual","targets":{"caloriesKcal":2000,"proteinG":2,"fatG":2,"carbsG":2},"proteinLevel":"high","macroSplit":"balanced"})),400).await;
    let profile=check(write(Method::PUT,"nutrition/profile").json(&json!({"sex":"female","birthYear":1985,"heightCm":165.21,"activityLevel":"active","recordedOn":"2026-01-03"})),200).await.json::<Value>().await.unwrap();
    assert_eq!(profile["profile"]["heightCm"].as_f64(), Some(165.2));
    let plan = check(
        write(Method::PUT, "nutrition/goals?today=2026-01-03")
            .json(&json!({"goalType":"gain","ratePctPerWeek":0.125,"targetWeightKg":65})),
        200,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(plan["ratePctPerWeek"].as_f64(), Some(0.125));
    let profile=check(write(Method::PUT,"nutrition/profile").json(&json!({
        "sex":"female","birthYear":1985,"heightCm":165.2,"activityLevel":"active","recordedOn":"2026-01-03",
        "currentWeightKg":62.32,"initialExpenditureKcal":2100,
        "goal":{"goalType":"maintain"},"program":{"mode":"coached","proteinLevel":"moderate","macroSplit":"balanced"}
    })),200).await.json::<Value>().await.unwrap();
    assert_eq!(profile["prefill"]["weightKg"].as_f64(), Some(62.32));
    assert_eq!(
        profile["program"]["targets"]["caloriesKcal"].as_f64(),
        Some(2100.)
    );
    let strategy = check(get("nutrition/strategy?today=2026-01-12"), 200)
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(strategy["checkIn"]["status"], "pending");
    assert_eq!(strategy["checkIn"]["recommendHold"], true);
    let decision = check(
        write(Method::POST, "nutrition/check-ins?today=2026-01-12")
            .json(&json!({"id":strategy["checkIn"]["id"],"decision":"kept"})),
        200,
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(decision["status"], "kept");
    assert_eq!(decision["appliedTargets"], decision["previousTargets"]);
    check(write(Method::PUT,"nutrition/program?today=2026-01-13").json(&json!({"mode":"manual","targets":{"caloriesKcal":2000,"proteinG":100,"fatG":80,"carbsG":220},"proteinLevel":"high","macroSplit":"balanced"})),200).await;
    let mut draft = json!({"name":" Breakfast ","ingredients":[{"text":"2½ cups (300 g) flour","match":null,"writtenGrams":100}],"steps":[" Mix "],"servings":2,"visibility":"private"});
    let recipe = check(write(Method::POST, "recipes").json(&draft), 201)
        .await
        .json::<Value>()
        .await
        .unwrap()["recipe"]
        .clone();
    assert_eq!(recipe["isOwner"], true);
    assert_eq!(recipe["name"], "Breakfast");
    let path = format!("recipes/{}", recipe["id"].as_str().unwrap());
    check(get(&format!("{path}/photo")), 404).await;
    check(write(Method::PUT, &format!("{path}/photo")), 410).await;
    check(
        write(Method::POST, &format!("{path}/photo-upload"))
            .json(&json!({"contentType":"image/png","sizeBytes":10485761})),
        413,
    )
    .await;
    check(
        write(Method::POST, &format!("{path}/photo"))
            .json(&json!({"uploadId":"764395c3-09cc-49dd-9f20-93d987122fac"})),
        404,
    )
    .await;
    check(write(Method::DELETE, &format!("{path}/photo")), 200).await;
    draft["ingredients"].as_array_mut().unwrap().push(json!({"text":"40 g oats","match":{"foodId":null,"foodName":"Personal oats","foodSource":"custom","per100g":{"caloriesKcal":100,"proteinG":5,"carbsG":2,"fatG":0,"fiberG":1},"grams":40,"gramsSource":"weight"}}));
    draft["name"] = json!("Bread");
    check(write(Method::PUT, &path).json(&draft), 200).await;
    check(
        write(Method::PATCH, &path).json(&json!({"visibility":"followers"})),
        200,
    )
    .await;
    let copy = check(write(Method::POST, &format!("{path}/copy")), 201)
        .await
        .json::<Value>()
        .await
        .unwrap()["recipe"]
        .clone();
    assert_ne!(recipe["id"], copy["id"]);
    assert_eq!(copy["ingredients"].as_array().unwrap().len(), 2);
    assert_eq!(copy["ingredients"][1]["match"]["foodName"], "oats");
    check(
        write(
            Method::DELETE,
            &format!("recipes/{}", copy["id"].as_str().unwrap()),
        ),
        200,
    )
    .await;
    check(write(Method::DELETE, &path), 200).await;
    check(get(&path), 404).await;
}
