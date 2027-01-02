//! Every answer of the assistant's tools for food, water and recipes, whole. Three people
//! connect an assistant: one with a diary and recipes, a friend, and a stranger. Each asks
//! for the same things and sends the same changes. What a tool answers is a text with the
//! data in it, and both are stored.
//!
//! That a saved change is not reported as an error when the database is busy is in the unit
//! tests of `mcp/native/food`.
use super::{Answers, Setup, URL};
use crate::{
    check,
    direct_reads::trap,
    direct_sharing::{Person, Way},
};
use chrono::{DateTime, Utc};
use regex::{Captures, Regex};
use reqwest::{Client, Method, RequestBuilder};
use serde_json::{Value, json};
use std::sync::{LazyLock, OnceLock};

/// An id of the fixture: a recipe (c), a line of one (1), a food (f), an entry (e), water
/// (a), a photo (3) or an upload (4).
fn id(kind: &str, number: u16) -> String {
    format!("{kind}1690000-0000-4000-8000-{number:012}")
}
/// All of them, which an answer shows as they are. The database makes up every other.
static IDS: LazyLock<String> = LazyLock::new(|| {
    let kinds = ["c", "d", "1", "f", "e", "a", "2", "3", "4"];
    let all = kinds.map(|kind| (0..230).map(move |n| id(kind, n)));
    all.into_iter().flatten().collect::<Vec<_>>().join(" ")
});
/// Put the id for a name such as `RECIPE7`.
fn fill(sent: Value) -> Value {
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(RECIPE|LINE|FOOD|ENTRY|PHOTO|UPLOAD)(\d+)").unwrap());
    let put = |found: &Captures| {
        let kind = match &found[1] {
            "RECIPE" => "c",
            "LINE" => "1",
            "FOOD" => "f",
            "ENTRY" => "e",
            "PHOTO" => "3",
            _ => "4",
        };
        id(kind, found[2].parse().unwrap())
    };
    serde_json::from_str(&NAME.replace_all(&sent.to_string(), put)).unwrap()
}

static STARTED: OnceLock<DateTime<Utc>> = OnceLock::new();
/// The day of these accounts, which an answer names where a call leaves it out.
static TODAY: OnceLock<String> = OnceLock::new();

/// What a tool says, and the data in it.
pub(super) fn said(text: &str) -> Value {
    let Some((says, data)) = text.split_once("\nData:\n") else {
        return json!({"says":text});
    };
    // Each answer has a mark of its own around what may come from somebody else.
    let mut lines = data.splitn(2, '\n');
    let mark = lines.next().unwrap();
    let mark = mark.strip_prefix("⟦content ").unwrap();
    let (data, end) = lines.next().unwrap().rsplit_once('\n').unwrap();
    assert_eq!(end, format!("⟦/content {mark}"));
    json!({"says":says,"data":serde_json::from_str::<Value>(data).unwrap()})
}
fn prepare(body: &mut Value) {
    if let Some(Value::Array(content)) = body.pointer_mut("/result/content") {
        let [one] = content.as_mut_slice() else {
            panic!("{content:?}");
        };
        assert_eq!(one["type"], "text");
        *one = said(one["text"].as_str().unwrap());
    }
    name(body);
}
fn name(body: &mut Value) {
    static TIME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z").unwrap());
    static SIGNED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(X-Amz-(?:Date|Signature|Credential))=[^&'\s]+").unwrap());
    static DAY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"/\d{4}/\d\d/\d\d/").unwrap());
    match body {
        Value::String(text) => {
            let named = TIME.replace_all(text, |found: &Captures| {
                let at: DateTime<Utc> = found[0].parse().unwrap();
                let wait = (at - Utc::now()).num_seconds();
                if at < *STARTED.get().unwrap() {
                    found[0].to_owned()
                } else if wait <= 0 {
                    "<now>".into()
                } else {
                    // Something that began a moment ago.
                    format!("<now {:+} min>", (wait + 30) / 60)
                }
            });
            let named = SIGNED.replace_all(&named, "$1=<it>");
            let named = DAY.replace_all(&named, "/<day>/");
            *text = match TODAY.get() {
                Some(today) => named.replace(today, "<today>"),
                None => named.into_owned(),
            };
        }
        Value::Array(items) => items.iter_mut().for_each(name),
        Value::Object(fields) => {
            // The meals of an attached photo come in no order.
            if let Some(Value::Array(meals)) = fields
                .get_mut("photo")
                .and_then(|photo| photo.get_mut("entryIds"))
            {
                meals.sort_by_key(Value::to_string);
            }
            fields.values_mut().for_each(name);
        }
        _ => {}
    }
}

type Call = (&'static str, Value);
fn reads() -> Vec<Call> {
    vec![
        ("get_nutrition_day", json!({"localDate":"2021-05-10"})),
        ("get_nutrition_day", json!({"localDate":"2021-05-11"})),
        ("get_nutrition_day", json!({})),
        ("get_nutrition_day", json!({"localDate":"2021-02-30"})),
        ("get_nutrition_day", json!({"localDate":"tomorrow"})),
        ("get_nutrition_summary", json!({"localDate":"2021-05-11"})),
        (
            "get_nutrition_expenditure",
            json!({"localDate":"2021-05-11"}),
        ),
        ("search_foods", json!({"query":"wexford"})),
        ("search_foods", json!({"query":"40169001"})),
        ("search_foods", json!({"query":"40169003"})),
        ("search_foods", json!({"query":"40169990"})),
        ("search_foods", json!({"query":" w "})),
        ("list_recipes", json!({})),
        ("list_recipes", json!({"scope":"friends"})),
        ("list_recipes", json!({"query":"bake"})),
        ("list_recipes", json!({"limit":1})),
        ("list_recipes", json!({"limit":51})),
        ("get_recipe", json!({"recipeId":"RECIPE1"})),
        ("get_recipe", json!({"recipeId":"RECIPE2"})),
        ("get_recipe", json!({"recipeId":"RECIPE21"})),
        ("get_recipe", json!({"recipeId":"RECIPE22"})),
        ("get_recipe", json!({"recipeId":"RECIPE99"})),
    ]
}

fn changes() -> Vec<Call> {
    let food = |request: &str, sent: Value| {
        let mut body = json!({"clientRequestId":request,"loggedHour":12,"localDate":"2021-05-12"});
        body.as_object_mut()
            .unwrap()
            .extend(sent.as_object().unwrap().clone());
        body
    };
    let edit = |request: &str, sent: Value| {
        let mut body = json!({"clientRequestId":request,"recipeId":"RECIPE1","version":"2021-05-02T01:00:00.000Z"});
        body.as_object_mut()
            .unwrap()
            .extend(sent.as_object().unwrap().clone());
        body
    };
    let carrots = json!({"source":"usda","externalId":"169003","name":"Something else","servings":[{"label":"1 medium","gramWeight":1}],
        "caloriesKcal":1,"proteinG":1,"carbsG":1,"fatG":1,"fiberG":1});
    let mut unknown = carrots.clone();
    unknown["externalId"] = json!("169999");
    let dish = json!({"clientRequestId":"dish","name":"Wexford mash","servings":2,"description":"Plain","prepMinutes":5,"steps":["Mash."],
        "sourceUrl":"https://recipes.example.test/mash","ingredients":["250 g Wexford carrots","2 tbsp something unknown"]});
    let mut other = dish.clone();
    other["name"] = json!("Another mash");
    let mut mine = dish.clone();
    mine["clientRequestId"] = json!("mine");
    mine["onlyMe"] = json!(true);
    let mut bad = dish.clone();
    bad["clientRequestId"] = json!("bad");
    bad["sourceUrl"] = json!("ftp://recipes.example.test/mash");
    let photo = json!({"entryIds":["ENTRY1","ENTRY4"],"contentType":"image/jpeg","sizeBytes":5000});
    let mut apart = photo.clone();
    apart["entryIds"] = json!(["ENTRY1", "ENTRY5"]);
    let mut removed = photo.clone();
    removed["entryIds"] = json!(["ENTRY1", "ENTRY6"]);
    let changed = edit(
        "edit",
        json!({"name":"Wexford bake, more","servings":5,"description":null,"whoCanSee":"only_me","cookedWeightG":900,
            "stepChanges":[{"action":"remove","number":1},{"action":"change","number":2,"text":"Two, changed."},{"action":"add","after":2,"text":"New."}],
            "ingredientChanges":[{"action":"change","id":"LINE10","grams":350.25},{"action":"change","id":"LINE11","text":"2 Wexford carrots"},
                {"action":"remove","id":"LINE12"},{"action":"add","text":"100 g porridge","foodId":"FOOD1","grams":100}]}),
    );
    let link = |path: u8| {
        let sent = json!({"clientRequestId":"link","url":format!("http://127.0.0.1/soup{path}")});
        ("save_recipe_from_link", sent)
    };
    let mut all = vec![
        // A food: one's own, a shared one, and one that only its address names. The numbers
        // that the assistant sends for it are not used. The same call again changes nothing.
        (
            "log_food_entry",
            food(
                "porridge",
                json!({"foodId":"FOOD1","servingQuantity":1.25,"servingLabel":"bowl","loggedMinute":7}),
            ),
        ),
        (
            "log_food_entry",
            food(
                "porridge",
                json!({"foodId":"FOOD1","servingQuantity":1.25,"servingLabel":"bowl","loggedMinute":7}),
            ),
        ),
        (
            "log_food_entry",
            food("porridge", json!({"foodId":"FOOD1","servingQuantity":2})),
        ),
        (
            "log_food_entry",
            food("juice", json!({"foodId":"FOOD4","volumeFlOz":8})),
        ),
        (
            "log_food_entry",
            food("carrots", json!({"external":carrots})),
        ),
        (
            "log_food_entry",
            food("unknown", json!({"external":unknown})),
        ),
        (
            "log_food_entry",
            food("barrel", json!({"foodId":"FOOD1","servingLabel":"Barrel"})),
        ),
        ("log_food_entry", food("nothing", json!({}))),
        (
            "log_food_entry",
            json!({"clientRequestId":"today","loggedHour":0,"foodId":"FOOD3"}),
        ),
        (
            "log_food_entry",
            json!({"clientRequestId":"today","loggedHour":0,"foodId":"FOOD3"}),
        ),
        (
            "log_quick_add",
            food(
                "quick",
                json!({"caloriesKcal":250.255,"proteinG":12.5,"name":"  Market snack "}),
            ),
        ),
        (
            "log_quick_add",
            food(
                "quick",
                json!({"caloriesKcal":250.255,"proteinG":12.5,"name":"  Market snack "}),
            ),
        ),
        // On another day it is another meal.
        (
            "log_quick_add",
            food(
                "quick",
                json!({"caloriesKcal":250.255,"proteinG":12.5,"name":"  Market snack ","localDate":"2021-05-13"}),
            ),
        ),
        (
            "log_quick_add",
            food("nameless", json!({"caloriesKcal":0,"volumeMl":33.33})),
        ),
        // An id belongs to one tool.
        ("log_quick_add", food("porridge", json!({"caloriesKcal":1}))),
        (
            "log_quick_add",
            food(
                "both",
                json!({"caloriesKcal":1,"volumeMl":1,"volumeFlOz":1}),
            ),
        ),
        (
            "log_water",
            food("glass", json!({"volumeMl":250.04,"loggedMinute":30})),
        ),
        (
            "log_water",
            food("glass", json!({"volumeMl":250.04,"loggedMinute":30})),
        ),
        ("log_water", food("glass", json!({"volumeMl":300}))),
        ("log_water", food("ounces", json!({"volumeFlOz":16.9}))),
        ("log_water", food("empty", json!({}))),
        // One that was logged, and then removed on the website.
        ("log_water", food("gone", json!({"volumeMl":250}))),
        // An entry changes, also its day, and goes and comes back.
        (
            "update_food_entry",
            json!({"clientRequestId":"more","entryId":"ENTRY1","servingQuantity":2}),
        ),
        (
            "update_food_entry",
            json!({"clientRequestId":"more","entryId":"ENTRY1","servingQuantity":2}),
        ),
        (
            "update_food_entry",
            json!({"clientRequestId":"move","entryId":"ENTRY3","localDate":"2021-05-11","loggedHour":19,"name":"Supper","fatG":20}),
        ),
        (
            "update_food_entry",
            json!({"clientRequestId":"amount","entryId":"ENTRY3","servingQuantity":2}),
        ),
        (
            "update_food_entry",
            json!({"clientRequestId":"none","entryId":"ENTRY2"}),
        ),
        (
            "update_food_entry",
            json!({"clientRequestId":"dry","entryId":"ENTRY2","volumeMl":null}),
        ),
        (
            "update_food_entry",
            json!({"clientRequestId":"gone","entryId":"ENTRY4","name":"Back"}),
        ),
        (
            "delete_food_entry",
            json!({"clientRequestId":"delete","entryId":"ENTRY6"}),
        ),
        (
            "delete_food_entry",
            json!({"clientRequestId":"delete","entryId":"ENTRY6"}),
        ),
        (
            "delete_food_entry",
            json!({"clientRequestId":"delete again","entryId":"ENTRY6"}),
        ),
        (
            "restore_food_entry",
            json!({"clientRequestId":"restore","entryId":"ENTRY4"}),
        ),
        (
            "restore_food_entry",
            json!({"clientRequestId":"delete","entryId":"ENTRY6"}),
        ),
        (
            "set_nutrition_day_status",
            json!({"clientRequestId":"day","localDate":"2021-05-10","status":"fasting","notes":"Blood test"}),
        ),
        (
            "set_nutrition_day_status",
            json!({"clientRequestId":"day","localDate":"2021-05-10","status":"fasting","notes":"Blood test"}),
        ),
        (
            "set_nutrition_day_status",
            json!({"clientRequestId":"clear","localDate":"2021-05-11","status":"normal"}),
        ),
        (
            "set_nutrition_day_status",
            json!({"clientRequestId":"word","localDate":"2021-05-11","status":"feast"}),
        ),
        // A photo, as far as the address to send it to.
        ("request_food_photo_upload", photo),
        ("request_food_photo_upload", apart),
        ("request_food_photo_upload", removed),
        (
            "request_food_photo_upload",
            json!({"entryIds":["ENTRY1"],"contentType":"image/gif","sizeBytes":5000}),
        ),
        ("attach_food_photo", json!({"uploadId":"UPLOAD1"})),
        ("attach_food_photo", json!({"uploadId":"UPLOAD2"})),
        // Recipes.
        ("save_recipe", dish.clone()),
        ("save_recipe", dish),
        ("save_recipe", other),
        ("save_recipe", mine),
        ("save_recipe", bad),
        (
            "save_recipe_from_link",
            json!({"clientRequestId":"link","url":"http://127.0.0.1/soup"}),
        ),
        (
            "save_recipe_from_link",
            json!({"clientRequestId":"link","url":"https://a.b.c.d.e.example.test/"}),
        ),
        (
            "log_recipe",
            food("bake", json!({"recipeId":"RECIPE1","servings":1.5})),
        ),
        (
            "log_recipe",
            food("bake", json!({"recipeId":"RECIPE1","servings":1.5})),
        ),
        (
            "log_recipe",
            food(
                "stew",
                json!({"recipeId":"RECIPE21","grams":150,"loggedMinute":9}),
            ),
        ),
        (
            "log_recipe",
            food("kept", json!({"recipeId":"RECIPE22","servings":1})),
        ),
        (
            "log_recipe",
            food("many", json!({"recipeId":"RECIPE1","servings":51})),
        ),
        (
            "log_recipe",
            food("heavy", json!({"recipeId":"RECIPE1","grams":10_001})),
        ),
        (
            "log_recipe",
            food("weightless", json!({"recipeId":"RECIPE3","grams":10})),
        ),
        ("log_recipe", food("neither", json!({"recipeId":"RECIPE1"}))),
        ("edit_recipe", edit("empty edit", json!({}))),
        (
            "edit_recipe",
            edit(
                "old",
                json!({"version":"2021-05-01T01:00:00.000Z","name":"Too late"}),
            ),
        ),
        ("edit_recipe", changed.clone()),
        ("edit_recipe", changed),
        (
            "edit_recipe",
            edit("edit", json!({"name":"Wexford bake, more"})),
        ),
        ("edit_recipe", edit("late", json!({"name":"Too late"}))),
        (
            "edit_recipe",
            edit(
                "theirs",
                json!({"recipeId":"RECIPE21","version":"2021-05-02T21:00:00.000Z","name":"Mine now",
                    "ingredientChanges":[{"action":"change","id":"LINE210","grams":250}]}),
            ),
        ),
        (
            "edit_recipe",
            edit(
                "twice",
                json!({"recipeId":"RECIPE2","version":"2021-05-02T02:00:00.000Z","replaceSteps":["All new."],"stepChanges":[{"action":"add","text":"New."}]}),
            ),
        ),
        // A food of the friend's own.
        (
            "edit_recipe",
            edit(
                "their food",
                json!({"recipeId":"RECIPE2","version":"2021-05-02T02:00:00.000Z",
                    "ingredientChanges":[{"action":"add","text":"100 g stew","foodId":"FOOD2","grams":100}]}),
            ),
        ),
        (
            "edit_recipe",
            edit(
                "steps",
                json!({"recipeId":"RECIPE2","version":"2021-05-02T02:00:00.000Z","replaceSteps":["All new."]}),
            ),
        ),
    ];
    // Five links to one site in an hour, whatever comes of them. One is above.
    all.extend((2..=6).map(link));
    all
}

/// What the changes left.
fn after() -> Vec<Call> {
    let days = ["2021-05-10", "2021-05-11", "2021-05-12"];
    let mut all: Vec<Call> = days
        .map(|day| ("get_nutrition_day", json!({"localDate":day})))
        .into();
    all.push(("get_nutrition_day", json!({})));
    all.push(("list_recipes", json!({})));
    all.push(("list_recipes", json!({"scope":"friends"})));
    all.push(("get_recipe", json!({"recipeId":"RECIPE1"})));
    all
}

pub(super) fn ask(client: &Client, token: &str, tool: &str, sent: &Value) -> RequestBuilder {
    client
        .post(format!("{URL}/mcp"))
        .header("accept", "application/json, text/event-stream")
        .bearer_auth(token)
        .json(&json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":tool,"arguments":sent}}))
}
async fn connect(person: &Person<'_>) -> String {
    let sent = json!({"label":"Test assistant"});
    let made = person.send(Way::Web, Method::POST, "muse/token", sent);
    let made: Value = check(made, 201).await.json().await.unwrap();
    made["token"].as_str().unwrap().to_owned()
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn answers_stay_the_same() {
    STARTED.set(Utc::now()).unwrap();
    // A search asks the public food databases, and here it gets no answer.
    let (proxy, asked) = trap().await;
    let setup = Setup::behind(&proxy).await;
    let client = &setup.client;
    let owner = Person::sign_in(client, &setup.auth, "meals-owner", 1).await;
    let friend = Person::sign_in(client, &setup.auth, "meals-friend", 2).await;
    let other = Person::sign_in(client, &setup.auth, "meals-other", 3).await;
    let mut tokens = vec![];
    for person in [&owner, &friend, &other] {
        tokens.push((person.id, connect(person).await));
    }
    let day = ask(client, &tokens[0].1, "get_nutrition_day", &json!({}));
    let day: Value = check(day, 200).await.json().await.unwrap();
    let day = said(day["result"]["content"][0]["text"].as_str().unwrap());
    TODAY
        .set(day["data"]["day"]["date"].as_str().unwrap().into())
        .unwrap();

    // No time counts from a newest one here, as all are fixed or from the clock.
    let mut answers = Answers::new(client, &[], DateTime::<Utc>::MIN_UTC, &IDS, prepare);
    let name = "nobody get_nutrition_day";
    answers
        .add(
            name.into(),
            ask(client, "unknown", "get_nutrition_day", &json!({})),
        )
        .await;
    for (tool, sent) in reads().into_iter().chain(changes()).chain(after()) {
        let sent = fill(sent);
        for (who, token) in &tokens {
            let request = ask(client, token, tool, &sent);
            answers.add(format!("{who} {tool} {sent}"), request).await;
        }
    }
    answers.outside(&asked);
    answers.compare(
        "nutrition_tools",
        include_str!("nutrition_tools_answers.json"),
    );
}
