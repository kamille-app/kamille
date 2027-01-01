//! Every answer of the food diary, whole: entries, water, days, foods, and the plan as the
//! website shows it, on a calendar that the request names. What looks at the clock is in
//! `nutrition_plan_answers.rs`. A diary is private, so a friend of its owner and a
//! stranger ask for the same things and send the same changes.
use super::{Answers, Setup, URL, Write};
use crate::{
    ORIGIN,
    direct_reads::trap,
    direct_sharing::{Person, Way},
};
use chrono::{DateTime, Utc};
use regex::Regex;
use reqwest::Method;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{LazyLock, OnceLock},
};

/// An id of the fixture, for an entry (e), a food (f), water (a) or a check-in (7), or one
/// that a change below brings (9).
fn id(kind: &str, number: u16) -> String {
    format!("{kind}1660000-0000-4000-8000-{number:012}")
}

/// All of them, which an answer shows as they are. The database makes up every other.
static IDS: LazyLock<String> = LazyLock::new(|| {
    let foods = (1001..3123).map(|n| id("f", n));
    let entries = (1..1150).map(|n| id("e", n));
    let few = ["7", "9", "a", "b", "c", "d"].map(|kind| (0..40).map(move |n| id(kind, n)));
    let all = foods.chain(entries).chain(few.into_iter().flatten());
    all.collect::<Vec<_>>().join(" ")
});

static STARTED: OnceLock<DateTime<Utc>> = OnceLock::new();

/// A time that is newer than the start of this test comes from the clock. The charts have
/// one row for each day, and here one line.
fn prepare(body: &mut Value) {
    static TIME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$").unwrap());
    match body {
        Value::String(text) if TIME.is_match(text) => {
            let at: DateTime<Utc> = text.parse().unwrap();
            if at >= *STARTED.get().unwrap() {
                *text = "<now>".into();
            }
        }
        Value::Array(items) => items.iter_mut().for_each(prepare),
        Value::Object(fields) => {
            // The entry of a picture is the name of its field, which has to be an id in a
            // value. The entries beside it say the order.
            if let Some(Value::Object(mut pictures)) = fields.remove("foodPictures") {
                let entries = fields["entries"].as_array().unwrap().iter();
                let mut list: Vec<_> = entries
                    .map(|entry| {
                        let id = entry["id"].as_str().unwrap();
                        json!({"entry":id,"shown":pictures.remove(id)})
                    })
                    .collect();
                list.extend(pictures.into_iter().map(|one| json!(one)));
                fields.insert("foodPictures".into(), json!(list));
            }
            for (name, value) in fields {
                match value {
                    Value::Array(days) if matches!(name.as_str(), "points" | "weights") => {
                        days.iter_mut().for_each(line);
                    }
                    // The website sorts foods by name alone, so those of one name have
                    // no order.
                    Value::Array(foods) if name == "foods" => {
                        for one in foods.chunk_by_mut(|a, b| a["name"] == b["name"]) {
                            one.sort_by_key(|food| food["id"].to_string());
                        }
                    }
                    value => prepare(value),
                }
            }
        }
        _ => {}
    }
}
fn line(day: &mut Value) {
    let fields = day.as_object().unwrap().iter();
    let fields = fields.map(|(name, value)| format!("{name} {value}"));
    *day = json!(fields.collect::<Vec<_>>().join(", ").replace('"', ""));
}

/// The reads of the website, then those of the app.
const READS: [(Way, &str); 77] = [
    (Way::Web, "nutrition/day?date=2021-03-17"),
    (Way::Web, "nutrition/day?date=2021-03-16"),
    (Way::Web, "nutrition/day?date=2021-03-10"),
    (Way::Web, "nutrition/day?date=2021-02-29"),
    (Way::Web, "nutrition/day"),
    (Way::Web, "nutrition/entries?date=2021-03-17"),
    (Way::Web, "nutrition/entries?date=17"),
    (Way::Web, "nutrition/entries"),
    (Way::Web, "nutrition/entries/ENTRY1"),
    (Way::Web, "nutrition/entries/ENTRY3"),
    (Way::Web, "nutrition/entries/ENTRY5"),
    (Way::Web, "nutrition/entries/ENTRY7"),
    (Way::Web, "nutrition/entries/ENTRY8"),
    (Way::Web, "nutrition/entries/ENTRY9"),
    (Way::Web, "nutrition/entries/none"),
    (Way::Web, "nutrition/water?date=2021-03-17"),
    (Way::Web, "nutrition/water?date=today"),
    (Way::Web, "nutrition/water"),
    (Way::Web, "nutrition/week?start=2021-03-08"),
    (Way::Web, "nutrition/week?start=2021-01-01"),
    (Way::Web, "nutrition/week?start=0999-01-01"),
    (Way::Web, "nutrition/week"),
    (Way::Web, "nutrition/foods/usual?date=2021-03-17&hour=8"),
    (Way::Web, "nutrition/foods/usual?date=2021-03-17&hour=18"),
    (Way::Web, "nutrition/foods/usual?date=2021-03-13&hour=8"),
    (Way::Web, "nutrition/foods/usual?date=2021-03-17&hour=08"),
    (Way::Web, "nutrition/foods/usual"),
    (Way::Web, "nutrition/foods/recents"),
    (Way::Web, "nutrition/foods/custom"),
    (Way::Web, "nutrition/foods/recipes"),
    (Way::Web, "nutrition/foods/search?q=quillon"),
    (Way::Web, "nutrition/foods/search?q=MARROWBY"),
    (Way::Web, "nutrition/foods/search?q=m_rrowby"),
    (Way::Web, "nutrition/foods/search?q=hidden"),
    (Way::Web, "nutrition/foods/search?q=%20q%20"),
    (Way::Web, "nutrition/foods/search"),
    (Way::Web, "nutrition/foods/barcode/40123455"),
    (Way::Web, "nutrition/foods/barcode/401234567890"),
    (Way::Web, "nutrition/foods/barcode/0401234567890"),
    (Way::Web, "nutrition/foods/barcode/40999997"),
    (Way::Web, "nutrition/foods/barcode/1234567"),
    (Way::Web, "nutrition/profile"),
    (Way::Web, "nutrition/strategy?today=2021-03-16"),
    (Way::Web, "nutrition/strategy?today=2021-03-17&range=all"),
    (Way::Web, "nutrition/strategy?today=2021-03-17&range=7d"),
    (Way::Web, "nutrition/strategy"),
    (Way::Web, "notifications/unread-count"),
    (Way::App, "nutrition/days/2021-03-17"),
    (Way::App, "nutrition/days/2021-03-10"),
    (Way::App, "nutrition/days/2021-3-17"),
    (Way::App, "nutrition/check-ins"),
    (Way::App, "nutrition/check-ins?limit=12"),
    (Way::App, "nutrition/check-ins?limit=0&cursor=none"),
    (Way::App, "nutrition/custom-foods"),
    (Way::App, "nutrition/custom-foods?limit=3"),
    (Way::App, "nutrition/custom-foods?limit=101&cursor=none"),
    (Way::App, "nutrition/foods?q=quillon"),
    (Way::App, "nutrition/foods?q=q"),
    (Way::App, "nutrition/foods"),
    (Way::App, "nutrition/foods/FOOD1001"),
    (Way::App, "nutrition/foods/FOOD1003"),
    (Way::App, "nutrition/foods/FOOD1006"),
    (Way::App, "nutrition/foods/FOOD1007"),
    (Way::App, "nutrition/foods/FOOD1008"),
    (Way::App, "nutrition/foods/FOOD3001"),
    (Way::App, "nutrition/foods/usda:166001"),
    (Way::App, "nutrition/foods/usda:999"),
    (Way::App, "nutrition/foods/none"),
    (Way::App, "nutrition/foods/barcode/40123455"),
    (Way::App, "nutrition/foods/barcode/401234567890"),
    (Way::App, "nutrition/foods/barcode/0401234567890"),
    (Way::App, "nutrition/foods/barcode/40999997"),
    (Way::App, "nutrition/foods/barcode/1234567"),
    (Way::App, "nutrition/foods/recent"),
    (
        Way::App,
        "nutrition/statistics?from=2021-03-01&to=2021-03-17",
    ),
    (
        Way::App,
        "nutrition/statistics?interval=month&to=2021-03-17",
    ),
    (
        Way::App,
        "nutrition/statistics?interval=day&from=2021-03-08&to=2021-03-10",
    ),
];

/// What the changes of the website change, and then those of the app.
const AFTER: [(Way, &str); 17] = [
    (Way::Web, "nutrition/day?date=2021-03-16"),
    (Way::Web, "nutrition/day?date=2021-03-17"),
    (Way::Web, "nutrition/day?date=2021-03-18"),
    (Way::Web, "nutrition/foods/custom"),
    (Way::Web, "nutrition/foods/recents"),
    (Way::Web, "nutrition/week?start=2021-03-15"),
    (Way::Web, "nutrition/profile"),
    (Way::Web, "nutrition/strategy?today=2021-03-19"),
    (Way::Web, "notifications/unread-count"),
    (Way::App, "nutrition/check-ins?limit=2"),
    (Way::App, "nutrition/days/2021-03-16"),
    (Way::App, "nutrition/days/2021-03-17"),
    (Way::App, "nutrition/days/2021-03-18"),
    (Way::App, "nutrition/days/2021-03-20"),
    (Way::App, "nutrition/custom-foods"),
    (Way::App, "nutrition/foods/recent"),
    (Way::Web, "nutrition/foods/barcode/40123462"),
];

fn web() -> Vec<Write> {
    use Method as M;
    let send = |method, path: &str, sent| -> Write {
        (Way::Web, method, fill(path).leak(), None, filled(sent))
    };
    let add = |sent: Value| {
        let mut entry = json!({"localDate":"2021-03-18","loggedHour":9});
        let fields = sent.as_object().unwrap().clone();
        entry.as_object_mut().unwrap().extend(fields);
        send(M::POST, "nutrition/entries", entry)
    };
    let batch = |entries| {
        let sent = json!({"localDate":"2021-03-18","loggedHour":12,"entries":entries});
        send(M::POST, "nutrition/entries/batch", sent)
    };
    let (can, bread) = (
        json!({"id":"NEW1","kind":"food","foodId":"FOOD3002"}),
        json!({"id":"NEW2","kind":"quick_add","name":"Bread","caloriesKcal":90,"carbsG":17.5}),
    );
    let water = |sent: Value| send(M::POST, "nutrition/water", sent);
    let glass = json!({"localDate":"2021-03-18","loggedHour":8,"volumeMl":235.37,"clientRequestId":" second glass "});
    let custom = json!({"name":" New   porridge ","brand":"","barcode":"40123462","basis":"per_serving","servingLabel":"Plate",
        "servingGrams":250,"servingVolumeMl":100,"caloriesKcal":212.5,"proteinG":7.25,"carbsG":30,"fatG":5,"fiberG":4.1});
    let mut per_100g = custom.clone();
    per_100g["basis"] = json!("per_100g");
    per_100g["barcode"] = Value::Null;
    per_100g["name"] = json!("Changed porridge");
    let mut nameless = custom.clone();
    nameless["name"] = json!(" ");
    let goal = json!({"goalType":"lose","ratePctPerWeek":0.7504,"targetWeightKg":58.126});
    let manual = json!({"mode":"manual","proteinLevel":"low","macroSplit":"keto",
        "targets":{"caloriesKcal":2000,"proteinG":100.005,"carbsG":50,"fatG":155}});
    let coached = json!({"mode":"coached","proteinLevel":"extra_high","macroSplit":"low_carb"});
    let mut uneven = manual.clone();
    uneven["targets"]["fatG"] = json!(20);
    let setup = json!({"sex":"male","birthYear":1990,"heightCm":180.25,"activityLevel":"active","checkinDayOfWeek":5,
        "timelineStartHour":4,"timelineEndHour":21,"recordedOn":"2021-03-18","currentWeightKg":71.455,
        "goal":{"goalType":"gain","ratePctPerWeek":0.25,"targetWeightKg":75},
        "program":{"mode":"coached","proteinLevel":"moderate","macroSplit":"balanced"}});
    let mut hours = setup.clone();
    hours["timelineEndHour"] = json!(3);
    let decide = |sent| send(M::POST, "nutrition/check-ins?today=2021-03-18", sent);
    vec![
        // A day.
        send(
            M::PATCH,
            "nutrition/day",
            json!({"localDate":"2021-03-16","status":"incomplete","notes":"  Flight  "}),
        ),
        send(
            M::PATCH,
            "nutrition/day",
            json!({"localDate":"2021-03-17","status":"fasting"}),
        ),
        send(
            M::PATCH,
            "nutrition/day",
            json!({"localDate":"2021-03-17","status":"feast"}),
        ),
        // One entry. The food of the owner is not one of the others, and a shared one is.
        add(
            json!({"kind":"quick_add","name":" New snack ","caloriesKcal":123.456,"proteinG":4.005,"volumeMl":33.33,"loggedMinute":41}),
        ),
        add(json!({"kind":"quick_add","caloriesKcal":0})),
        add(json!({"kind":"food","foodId":"FOOD1001","servingQuantity":1.25})),
        add(json!({"kind":"food","foodId":"FOOD1002","servingLabel":"½ STÜCK"})),
        add(
            json!({"kind":"food","foodId":"FOOD1004","servingLabel":"100g","servingQuantity":3,"loggedMinute":1}),
        ),
        add(json!({"kind":"food","foodId":"FOOD1001","servingLabel":"Barrel"})),
        add(
            json!({"kind":"food","external":{"source":"usda","externalId":"166001"},"servingQuantity":0.5}),
        ),
        add(json!({"kind":"food","external":{"source":"usda","externalId":"999"}})),
        add(json!({"kind":"food","foodId":"FOOD3004"})),
        add(json!({"kind":"quick_add","name":"No calories"})),
        add(json!({"kind":"quick_add","caloriesKcal":1,"loggedHour":24})),
        // Several. An id belongs to whoever was first.
        batch(json!([can, bread])),
        batch(json!([bread, {"id":"NEW3","kind":"quick_add","caloriesKcal":10}])),
        batch(json!([bread, bread])),
        batch(json!([can, {"id":"NEW20","kind":"food","foodId":"FOOD3004"}])),
        batch(json!([])),
        // Copies, of an entry with a food of the friend too. One that is gone stops all.
        send(
            M::POST,
            "nutrition/entries/copy",
            json!({"localDate":"2021-03-18","loggedHour":6,
            "copies":[{"id":"NEW4","entryId":"ENTRY1"},{"id":"NEW5","entryId":"ENTRY8"}]}),
        ),
        send(
            M::POST,
            "nutrition/entries/copy",
            json!({"localDate":"2021-03-19",
            "copies":[{"id":"NEW5","entryId":"ENTRY8"},{"id":"NEW6","entryId":"ENTRY6"}]}),
        ),
        send(
            M::POST,
            "nutrition/entries/copy",
            json!({"localDate":"2021-03-18",
            "copies":[{"id":"NEW7","entryId":"ENTRY1"},{"id":"NEW8","entryId":"ENTRY9"}]}),
        ),
        send(
            M::POST,
            "nutrition/entries/copy",
            json!({"localDate":"2021-03-18","copies":[]}),
        ),
        // An entry changes. The amount of a food brings its numbers along.
        send(
            M::PATCH,
            "nutrition/entries/ENTRY1",
            json!({"servingQuantity":2,"servingLabel":"cup"}),
        ),
        send(
            M::PATCH,
            "nutrition/entries/ENTRY2",
            json!({"servingQuantity":1}),
        ),
        send(
            M::PATCH,
            "nutrition/entries/ENTRY7",
            json!({"servingQuantity":2.5}),
        ),
        send(
            M::PATCH,
            "nutrition/entries/ENTRY6",
            json!({"volumeMl":null,"loggedMinute":0}),
        ),
        send(
            M::PATCH,
            "nutrition/entries/ENTRY3",
            json!({"name":"","caloriesKcal":70.555,"proteinG":1,
            "localDate":"2021-03-18","loggedHour":10,"loggedMinute":5}),
        ),
        send(
            M::PATCH,
            "nutrition/entries/ENTRY1",
            json!({"caloriesKcal":1}),
        ),
        send(
            M::PATCH,
            "nutrition/entries/ENTRY1",
            json!({"servingLabel":"Barrel"}),
        ),
        send(M::PATCH, "nutrition/entries/ENTRY9", json!({"volumeMl":5})),
        send(M::PATCH, "nutrition/entries/none", json!({"volumeMl":5})),
        // Away and back.
        send(M::DELETE, "nutrition/entries/ENTRY4", Value::Null),
        send(M::DELETE, "nutrition/entries/ENTRY4", Value::Null),
        send(M::POST, "nutrition/entries/ENTRY4/restore", Value::Null),
        send(M::POST, "nutrition/entries/ENTRY9/restore", Value::Null),
        send(M::DELETE, "nutrition/entries/none", Value::Null),
        send(
            M::POST,
            "nutrition/entries/remove",
            json!({"ids":["ENTRY5","ENTRY40","ENTRY13"]}),
        ),
        send(M::POST, "nutrition/entries/remove", json!({"ids":[]})),
        // Water. The same request again is the same glass.
        water(glass.clone()),
        water(glass.clone()),
        water(
            json!({"localDate":"2021-03-18","loggedHour":8,"volumeMl":100,"clientRequestId":"second glass"}),
        ),
        water(json!({"localDate":"2021-03-18","loggedHour":23,"loggedMinute":59,"volumeMl":5000})),
        water(json!({"localDate":"2021-03-18","loggedHour":8,"volumeMl":5000.1})),
        send(M::DELETE, "nutrition/water/WATER1", Value::Null),
        send(M::DELETE, "nutrition/water/WATER1", Value::Null),
        send(M::DELETE, "nutrition/water/WATER5", Value::Null),
        send(M::PUT, "nutrition/fluid-goal", json!({"goalMl":2750.4})),
        send(M::PUT, "nutrition/fluid-goal", json!({"goalMl":499})),
        // Foods of one's own. Entries keep what was eaten when a food changes or goes.
        send(M::POST, "nutrition/foods/custom", custom.clone()),
        send(M::POST, "nutrition/foods/custom", nameless),
        send(M::PATCH, "nutrition/foods/custom/FOOD1001", per_100g),
        send(M::PATCH, "nutrition/foods/custom/FOOD1003", custom.clone()),
        send(M::PATCH, "nutrition/foods/custom/FOOD3001", custom),
        send(M::DELETE, "nutrition/foods/custom/FOOD1002", Value::Null),
        send(M::DELETE, "nutrition/foods/custom/FOOD1002", Value::Null),
        send(M::DELETE, "nutrition/foods/custom/FOOD3001", Value::Null),
        // The plan. The stranger has none until the setup, and then all have one.
        decide(json!({"id":"CHECK0","decision":"maybe"})),
        decide(json!({"id":"CHECK0","decision":"accepted"})),
        decide(json!({"id":"CHECK0","decision":"kept"})),
        send(M::PUT, "nutrition/goals?today=2021-03-18", goal.clone()),
        send(M::PUT, "nutrition/goals", goal),
        send(
            M::PUT,
            "nutrition/goals?today=2021-03-18",
            json!({"goalType":"lose","targetWeightKg":19}),
        ),
        send(M::PUT, "nutrition/program?today=2021-03-18", manual),
        send(M::PUT, "nutrition/program?today=2021-03-18", uneven),
        send(M::PUT, "nutrition/program?today=2021-03-18", coached),
        send(M::PUT, "nutrition/profile", hours),
        send(M::PUT, "nutrition/profile", setup),
    ]
}

fn app() -> Vec<Write> {
    use Method as M;
    let send = |method, path: &str, key: u8, sent| -> Write {
        let key = format!("91660000-0000-4000-8000-0000000001{key:02}");
        let key: &str = key.leak();
        (Way::App, method, fill(path).leak(), Some(key), filled(sent))
    };
    let snack = json!({"id":"NEW10","kind":"quick_add","date":"2021-03-20","time":"07:45","name":"  App snack ",
        "nutrients":{"caloriesKcal":150.126,"proteinGrams":3,"carbsGrams":null}});
    let mut renamed = snack.clone();
    renamed["name"] = json!("Another");
    let entry = |new: &str, food: &str, label: &str| json!({"id":new,"kind":"food","date":"2021-03-20","time":"07:45","foodId":food,"servingLabel":label,"quantity":1.505});
    let mut dry = entry("NEW12", "usda:166001", "1 cup");
    dry["volumeMl"] = json!(12.34);
    let mut still = entry("NEW13", "FOOD3002", "can");
    still["volumeMl"] = Value::Null;
    let glass = json!({"id":"NEW14","date":"2021-03-20","time":"23:59","volumeMl":312.35});
    let food = json!({"id":"NEW15","name":" App food ","brand":"App Mill","barcode":"40123479","nutrientsBasis":"per_serving",
        "serving":{"label":"Scoop","grams":40,"volumeMl":20},
        "nutrients":{"caloriesKcal":150,"proteinGrams":10,"carbsGrams":20.5,"fatGrams":3,"fiberGrams":2}});
    let mut changed = food.clone();
    changed.as_object_mut().unwrap().remove("id");
    changed["serving"]
        .as_object_mut()
        .unwrap()
        .remove("volumeMl");
    changed["barcode"] = Value::Null;
    let mut keyless = send(M::POST, "nutrition/water", 1, glass.clone());
    keyless.3 = None;
    vec![
        // A key belongs to one request. Repeated, it changes nothing.
        keyless,
        send(M::POST, "nutrition/entries", 2, snack.clone()),
        send(M::POST, "nutrition/entries", 2, snack.clone()),
        send(M::POST, "nutrition/entries", 2, renamed),
        send(M::POST, "nutrition/entries", 3, snack),
        send(
            M::POST,
            "nutrition/entries",
            4,
            entry("NEW11", "FOOD1004", "100 G"),
        ),
        send(M::POST, "nutrition/entries", 5, dry),
        send(M::POST, "nutrition/entries", 6, still),
        send(
            M::POST,
            "nutrition/entries",
            7,
            entry("NEW21", "FOOD1001", "Barrel"),
        ),
        send(
            M::POST,
            "nutrition/entries",
            8,
            entry("NEW22", "usda:999", "1 cup"),
        ),
        send(
            M::PATCH,
            "nutrition/entries/ENTRY1",
            9,
            json!({"quantity":0.5}),
        ),
        send(
            M::PATCH,
            "nutrition/entries/ENTRY10",
            10,
            json!({"name":null,"nutrients":{"fatGrams":9.5,"fiberGrams":null},"volumeMl":70}),
        ),
        send(
            M::PATCH,
            "nutrition/entries/ENTRY2",
            11,
            json!({"date":"2021-03-20","time":"06:05"}),
        ),
        send(
            M::PATCH,
            "nutrition/entries/ENTRY1",
            12,
            json!({"nutrients":{"fatGrams":1}}),
        ),
        send(M::PATCH, "nutrition/entries/ENTRY1", 13, json!({})),
        send(
            M::PATCH,
            "nutrition/entries/ENTRY10",
            38,
            json!({"quantity":2}),
        ),
        send(
            M::PATCH,
            "nutrition/entries/none",
            14,
            json!({"quantity":1}),
        ),
        send(M::DELETE, "nutrition/entries/ENTRY11", 15, Value::Null),
        send(M::DELETE, "nutrition/entries/ENTRY11", 15, Value::Null),
        send(M::DELETE, "nutrition/entries/ENTRY12", 16, Value::Null),
        send(
            M::POST,
            "nutrition/entries/ENTRY12/restore",
            17,
            Value::Null,
        ),
        send(
            M::POST,
            "nutrition/entries/copy",
            18,
            json!({"date":"2021-03-20",
            "entries":[{"id":"NEW16","entryId":"ENTRY8"},{"id":"NEW17","entryId":"ENTRY7"}]}),
        ),
        send(
            M::POST,
            "nutrition/entries/copy",
            19,
            json!({"date":"2021-03-20","time":"05:30",
            "entries":[{"id":"NEW18","entryId":"ENTRY16"},{"id":"NEW19","entryId":"ENTRY40"}]}),
        ),
        send(
            M::POST,
            "nutrition/entries/copy",
            37,
            json!({"date":"2021-03-20","time":"05:30",
            "entries":[{"id":"NEW23","entryId":"ENTRY16"}]}),
        ),
        send(
            M::PATCH,
            "nutrition/days/2021-03-16",
            20,
            json!({"notes":"  From the app "}),
        ),
        send(
            M::PATCH,
            "nutrition/days/2021-03-20",
            21,
            json!({"status":"fasting"}),
        ),
        send(M::PATCH, "nutrition/days/2021-03-20", 22, json!({})),
        send(
            M::PATCH,
            "nutrition/days/2021-3-20",
            23,
            json!({"status":"normal"}),
        ),
        send(M::POST, "nutrition/water", 24, glass.clone()),
        send(M::POST, "nutrition/water", 24, glass.clone()),
        send(M::POST, "nutrition/water", 25, glass),
        send(M::DELETE, "nutrition/water/WATER2", 26, Value::Null),
        send(M::DELETE, "nutrition/water/WATER3", 27, Value::Null),
        send(M::POST, "nutrition/water/WATER3/restore", 28, Value::Null),
        send(M::PUT, "nutrition/fluid-goal", 29, json!({"goalMl":1999.5})),
        send(M::PUT, "nutrition/fluid-goal", 30, json!({"goalMl":8001})),
        send(M::POST, "nutrition/custom-foods", 31, food.clone()),
        send(M::POST, "nutrition/custom-foods", 31, food.clone()),
        send(M::POST, "nutrition/custom-foods", 32, food),
        send(
            M::PUT,
            "nutrition/custom-foods/FOOD1004",
            33,
            changed.clone(),
        ),
        send(M::PUT, "nutrition/custom-foods/FOOD1005", 34, changed),
        send(
            M::DELETE,
            "nutrition/custom-foods/FOOD1008",
            35,
            Value::Null,
        ),
        send(
            M::DELETE,
            "nutrition/custom-foods/FOOD2002",
            36,
            Value::Null,
        ),
    ]
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn answers_stay_the_same() {
    STARTED.set(Utc::now()).unwrap();
    // A search also asks the public food databases, and here it gets no answer.
    let (proxy, asked) = trap().await;
    let setup = Setup::behind(&proxy).await;
    let client = &setup.client;
    let owner = Person::sign_in(client, &setup.auth, "diary-owner", 1).await;
    let friend = Person::sign_in(client, &setup.auth, "diary-friend", 2).await;
    let other = Person::sign_in(client, &setup.auth, "diary-other", 3).await;
    let people = [&owner, &friend, &other];

    // No time counts from a newest one here, as all are fixed or from the clock.
    let mut answers = Answers::new(client, &people, DateTime::<Utc>::MIN_UTC, &IDS, prepare);
    answers.reads(&READS, fill).await;
    // The next page of two lists of the owner. For the others the place in it is only that.
    for list in [
        "nutrition/custom-foods?limit=3",
        "nutrition/check-ins?limit=12",
    ] {
        let page = owner.get(Way::App, list).send().await.unwrap();
        let page: Value = page.json().await.unwrap();
        let next = format!("{list}&cursor={}", page["nextCursor"].as_str().unwrap());
        for person in people {
            let name = format!("{} GET /api/v1/{list}&cursor=NEXT", person.id);
            answers.add(name, person.get(Way::App, &next)).await;
        }
    }
    // A server counts what comes without a sign-in, and a new one starts at zero.
    drop(setup._server);
    let setup = Setup::behind(&proxy).await;
    let (web, app) = (web(), app());
    let mut routes = BTreeMap::new();
    for (way, method, path, ..) in web.iter().chain(&app) {
        let url = Answers::url(*way, path);
        let route = url.split('?').next().unwrap().replace(char::is_numeric, "");
        routes.entry((route, method.as_str())).or_insert(url);
    }
    for ((_, method), url) in routes {
        // Without a sign-in only the route matters.
        let request = setup
            .client
            .request(method.parse().unwrap(), format!("{URL}{url}"));
        let request = request.header("origin", ORIGIN).json(&json!({}));
        answers.add(format!("nobody {method} {url}"), request).await;
    }
    let (after_web, after_app) = AFTER.split_at(9);
    answers.writes(&web).await;
    answers.reads(after_web, fill).await;
    answers.writes(&app).await;
    answers.reads(after_app, fill).await;
    // How often each of the two was asked. Nothing else may be.
    let mut hosts = BTreeMap::<_, usize>::new();
    for line in asked.lock().unwrap().iter() {
        *hosts.entry(line.clone()).or_default() += 1;
    }
    let other =
        |host: &String| !host.contains("usda.gov:443 ") && !host.contains("openfoodfacts.org:443 ");
    assert!(!hosts.keys().any(other), "{hosts:?}");
    answers
        .found
        .push(json!({"request":"what left the server","asked":hosts}));
    answers.compare("nutrition", include_str!("nutrition_answers.json"));
}

/// Put the id for a name such as `ENTRY7`.
fn fill(text: &str) -> String {
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(ENTRY|FOOD|WATER|CHECK|NEW)(\d+)").unwrap());
    let put = |found: &regex::Captures| {
        let kind = match &found[1] {
            "ENTRY" => "e",
            "FOOD" => "f",
            "WATER" => "a",
            "CHECK" => "7",
            _ => "9",
        };
        id(kind, found[2].parse().unwrap())
    };
    NAME.replace_all(text, put).into_owned()
}
fn filled(sent: Value) -> Value {
    serde_json::from_str(&fill(&sent.to_string())).unwrap()
}
