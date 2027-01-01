//! Every answer of recipes, and of the photos of meals and foods: the lists, a recipe as its
//! owner and a friend see it, a copy, the log, sharing, and each upload until the file is
//! sent. A shared recipe is for friends. Everybody here asks for the same and sends the same
//! changes: the owner, a friend, somebody the owner has blocked, and a stranger.
//!
//! No file is ever sent, because this server may not reach a store. That a sent photo is
//! attached and shown is in `nutrition_routes/rehearsal.rs`.
use super::{Answers, Setup, URL, Write};
use crate::{
    ORIGIN,
    direct_reads::trap,
    direct_sharing::{Person, Way},
};
use chrono::{DateTime, Duration, Utc};
use regex::{Captures, Regex};
use reqwest::Method;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{LazyLock, OnceLock},
};

/// An id of the fixture: a recipe (c), a line of one (1), a food (f), an entry (e), a file
/// (2), a photo of a meal (3), an upload (4), a product picture (5), or a new one (9).
fn id(kind: &str, number: u16) -> String {
    format!("{kind}1680000-0000-4000-8000-{number:012}")
}
/// All of them, which an answer shows as they are. The database makes up every other.
static IDS: LazyLock<String> = LazyLock::new(|| {
    let kinds = ["c", "1", "f", "e", "2", "3", "4", "5", "9"];
    let all = kinds.map(|kind| (0..320).map(move |n| id(kind, n)));
    all.into_iter().flatten().collect::<Vec<_>>().join(" ")
});
/// Put the id for a name such as `RECIPE7`.
fn fill(text: &str) -> String {
    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(RECIPE|LINE|FOOD|ENTRY|FILE|PHOTO|UPLOAD|PRODUCT|NEW)(\d+)").unwrap()
    });
    let put = |found: &Captures| {
        let kind = match &found[1] {
            "RECIPE" => "c",
            "LINE" => "1",
            "FOOD" => "f",
            "ENTRY" => "e",
            "FILE" => "2",
            "PHOTO" => "3",
            "UPLOAD" => "4",
            "PRODUCT" => "5",
            _ => "9",
        };
        id(kind, found[2].parse().unwrap())
    };
    NAME.replace_all(text, put).into_owned()
}
fn filled(sent: Value) -> Value {
    serde_json::from_str(&fill(&sent.to_string())).unwrap()
}

static STARTED: OnceLock<DateTime<Utc>> = OnceLock::new();

fn prepare(body: &mut Value) {
    match body {
        Value::String(text) => *text = named(text),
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
            // The website names the meals of an attached photo in no order.
            if fields.contains_key("replayed")
                && let Some(photo) = fields.get_mut("photo")
                && let Some(Value::Array(meals)) = photo.get_mut("entryIds")
            {
                meals.sort_by_key(Value::to_string);
            }
            // And the foods of recipes with the same name.
            if let Some(Value::Array(foods)) = fields.get_mut("foods") {
                for same in foods.chunk_by_mut(|a, b| a["name"] == b["name"]) {
                    if same.iter().all(|food| food["source"] == "recipe") {
                        // An id that the database made up is another one each time.
                        same.sort_by_key(|food| {
                            let recipe = food["externalId"].as_str().unwrap_or_default();
                            IDS.contains(recipe).then(|| recipe.to_owned())
                        });
                    }
                }
            }
            fields.values_mut().for_each(prepare);
        }
        _ => {}
    }
}

/// A text without what the clock and the signature of an address change. How long an
/// address works, and for which file and type, stays.
fn named(text: &str) -> String {
    static TIME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$").unwrap());
    static SIGNED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(X-Amz-(?:Date|Signature|Credential))=[^&'\s]+").unwrap());
    static DAY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"/\d{4}/\d\d/\d\d/").unwrap());
    if TIME.is_match(text) {
        let at: DateTime<Utc> = text.parse().unwrap();
        let wait = (at - Utc::now()).num_seconds();
        return if at < *STARTED.get().unwrap() || wait > 7200 {
            text.to_owned()
        } else if wait <= 0 {
            "<now>".into()
        } else {
            // Something that began a moment ago.
            format!("<now {:+} min>", (wait + 30) / 60)
        };
    }
    let text = SIGNED.replace_all(text, "$1=<it>");
    if !text.contains("https://storage.") {
        return text.into_owned();
    }
    DAY.replace_all(&text, "/<day>/").into_owned()
}

/// The reads of the website, then those of the app.
const READS: [(Way, &str); 62] = [
    (Way::Web, "recipes"),
    (Way::Web, "recipes?scope=friends"),
    (Way::Web, "recipes?scope=all"),
    (Way::Web, "recipes?q=%20soup%20"),
    (Way::Web, "recipes?scope=friends&q=SOUP"),
    (Way::Web, "recipes?q=100%25%20rye_bread"),
    (Way::Web, "recipes?q=%25"),
    (Way::Web, "recipes/RECIPE1"),
    (Way::Web, "recipes/RECIPE2"),
    (Way::Web, "recipes/RECIPE3"),
    (Way::Web, "recipes/RECIPE4"),
    (Way::Web, "recipes/RECIPE6"),
    (Way::Web, "recipes/RECIPE7"),
    (Way::Web, "recipes/RECIPE8"),
    (Way::Web, "recipes/RECIPE22"),
    (Way::Web, "recipes/RECIPE23"),
    (Way::Web, "recipes/RECIPE31"),
    (Way::Web, "recipes/RECIPE99"),
    (Way::Web, "recipes/none"),
    (Way::Web, "recipes/RECIPE1/photo"),
    (Way::Web, "recipes/RECIPE1/photo?variant=medium"),
    (Way::Web, "recipes/RECIPE3/photo?variant=medium"),
    (Way::Web, "recipes/RECIPE2/photo"),
    (Way::Web, "recipes/RECIPE22/photo?variant=large"),
    (Way::Web, "recipes/none/photo"),
    (Way::Web, "recipes/sharing"),
    (Way::Web, "nutrition/foods/recipes"),
    (Way::Web, "nutrition/day?date=2021-04-07"),
    (Way::Web, "nutrition/day?date=2021-04-06"),
    (Way::Web, "files/FILE1/view"),
    (Way::Web, "files/FILE11/view?variant=medium"),
    (Way::Web, "files/FILE6/view"),
    (
        Way::Web,
        "nutrition/food-pictures/search?q=marrow%20cola&key=marrow%20cola",
    ),
    (
        Way::Web,
        "nutrition/food-pictures/search?q=m&key=marrow%20tea",
    ),
    (
        Way::Web,
        "nutrition/food-pictures/search?q=marrow&key=Marrow%20Tea",
    ),
    (
        Way::Web,
        "nutrition/food-pictures/search?q=marrow&key=unknown",
    ),
    (Way::Web, "nutrition/food-pictures/search"),
    (Way::App, "nutrition/recipes"),
    (Way::App, "nutrition/recipes?scope=friends"),
    (Way::App, "nutrition/recipes?q=soup&limit=2"),
    (Way::App, "nutrition/recipes?q=_bread"),
    (Way::App, "nutrition/recipes?limit=4"),
    (Way::App, "nutrition/recipes?limit=0&scope=all&cursor=none"),
    (Way::App, "nutrition/recipes/RECIPE1"),
    (Way::App, "nutrition/recipes/RECIPE2"),
    (Way::App, "nutrition/recipes/RECIPE3"),
    (Way::App, "nutrition/recipes/RECIPE4"),
    (Way::App, "nutrition/recipes/RECIPE6"),
    (Way::App, "nutrition/recipes/RECIPE7"),
    (Way::App, "nutrition/recipes/RECIPE8"),
    (Way::App, "nutrition/recipes/RECIPE22"),
    (Way::App, "nutrition/recipes/RECIPE23"),
    (Way::App, "nutrition/recipes/RECIPE31"),
    (Way::App, "nutrition/recipes/RECIPE99"),
    (Way::App, "nutrition/recipes/none"),
    (Way::App, "nutrition/days/2021-04-07"),
    (Way::App, "nutrition/days/2021-04-06"),
    (Way::App, "nutrition/photo-uploads"),
    (
        Way::App,
        "nutrition/entries/ENTRY2/picture-candidates?q=marrow%20tonic",
    ),
    (Way::App, "nutrition/entries/ENTRY2/picture-candidates?q=m"),
    (
        Way::App,
        "nutrition/entries/ENTRY14/picture-candidates?q=marrow",
    ),
    (
        Way::App,
        "nutrition/entries/none/picture-candidates?q=marrow",
    ),
];

/// What the changes of the website change, and then those of the app.
const AFTER: [(Way, &str); 17] = [
    (Way::Web, "recipes"),
    (Way::Web, "recipes?scope=friends"),
    (Way::Web, "recipes/RECIPE1"),
    (Way::Web, "recipes/RECIPE3"),
    (Way::Web, "recipes/sharing"),
    (Way::Web, "nutrition/foods/recipes"),
    (Way::Web, "nutrition/day?date=2021-04-07"),
    (Way::Web, "nutrition/day?date=2021-04-09"),
    (Way::App, "nutrition/recipes"),
    (Way::App, "nutrition/recipes?scope=friends"),
    (Way::App, "nutrition/recipes/NEW1"),
    (Way::App, "nutrition/recipes/RECIPE5"),
    (Way::App, "nutrition/recipes/RECIPE8"),
    (Way::App, "nutrition/days/2021-04-07"),
    (Way::App, "nutrition/days/2021-04-10"),
    (Way::App, "nutrition/photo-uploads"),
    (Way::Web, "nutrition/foods/recipes"),
];

fn web() -> Vec<Write> {
    use Method as M;
    let send = |method, path: &str, sent| -> Write {
        (Way::Web, method, fill(path).leak(), None, filled(sent))
    };
    let facts =
        |kcal: f64| json!({"caloriesKcal":kcal,"proteinG":1.005,"carbsG":20,"fatG":0.5,"fiberG":2});
    let line = |text: &str, food: Value, grams: f64| {
        json!({"text":text,"match":{"foodId":food,"foodName":"Chosen","foodSource":"custom",
            "per100g":facts(99.995),"grams":grams,"gramsSource":"manual"}})
    };
    let draft = json!({"name":"  New dish ","description":" Warm ","sourceUrl":"https://recipes.example.test/new","servings":3,
        "prepMinutes":5,"cookMinutes":null,"cookedWeightG":620.555,"steps":[" Cut. ","Cook."],"visibility":"followers",
        "ingredients":[line("2 cups lentils, rinsed",json!("FOOD11"),240.0),line("1 (400 g) can beans",json!("FOOD31"),400.0),
            {"text":"Salt","match":null}]});
    let changed = |fields: Value| {
        let mut body = draft.clone();
        let fields = fields.as_object().unwrap().clone();
        body.as_object_mut().unwrap().extend(fields);
        body
    };
    let log = |recipe: &str, sent: Value| {
        let mut body =
            json!({"unit":"servings","amount":1.5,"localDate":"2021-04-09","loggedHour":12});
        body.as_object_mut()
            .unwrap()
            .extend(sent.as_object().unwrap().clone());
        send(M::POST, &format!("recipes/{recipe}/log"), body)
    };
    let photo = json!({"contentType":"image/PNG","sizeBytes":2048});
    let with = |fields: Value| {
        let mut body = photo.clone();
        body.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        body
    };
    let meal = |entries: Value| {
        send(
            M::POST,
            "nutrition/photos/uploads",
            with(json!({"entryIds":entries})),
        )
    };
    let own = |fields: Value| send(M::POST, "nutrition/food-pictures/own-upload", with(fields));
    vec![
        // A new recipe. A food of somebody else is only its name and its numbers.
        send(M::POST, "recipes", draft.clone()),
        send(M::POST, "recipes", changed(json!({"visibility":null}))),
        send(
            M::POST,
            "recipes",
            json!({"name":"Short","servings":1,"steps":[],"ingredients":[line("1 bowl rice",json!("FOOD21"),150.0),
                {"text":"500 g flour","match":null}]}),
        ),
        send(M::POST, "recipes", changed(json!({"name":" "}))),
        send(M::POST, "recipes", changed(json!({"servings":101}))),
        send(
            M::POST,
            "recipes",
            changed(json!({"sourceUrl":"ftp://recipes.example.test"})),
        ),
        send(
            M::POST,
            "recipes",
            changed(json!({"ingredients":[line("Air",Value::Null,0.0)]})),
        ),
        // All of it changes. The version that was logged stays as a food.
        send(
            M::PUT,
            "recipes/RECIPE1",
            changed(json!({"name":"Lentil soup changed","visibility":"private"})),
        ),
        send(
            M::PUT,
            "recipes/RECIPE8",
            changed(json!({"ingredients":[line("1 slice of pie",json!("FOOD13"),90.0)]})),
        ),
        send(M::PUT, "recipes/RECIPE3", changed(json!({"steps":"Knead"}))),
        send(M::PUT, "recipes/none", draft.clone()),
        send(
            M::PATCH,
            "recipes/RECIPE1",
            json!({"visibility":"followers"}),
        ),
        send(
            M::PATCH,
            "recipes/RECIPE22",
            json!({"visibility":"private"}),
        ),
        send(
            M::PATCH,
            "recipes/RECIPE22",
            json!({"visibility":"followers"}),
        ),
        send(M::PATCH, "recipes/RECIPE1", json!({"visibility":"public"})),
        // A copy of one's own, of a shared one, and of one that is kept. Written weights
        // count again where not every line did. There is no store for the photo.
        send(M::POST, "recipes/RECIPE21/copy", Value::Null),
        send(M::POST, "recipes/RECIPE22/copy", Value::Null),
        send(M::POST, "recipes/RECIPE23/copy", Value::Null),
        send(M::POST, "recipes/RECIPE3/copy", Value::Null),
        send(M::POST, "recipes/RECIPE31/copy", Value::Null),
        send(M::POST, "recipes/none/copy", Value::Null),
        // In the diary. A friend eats it too, without the food of the owner.
        log("RECIPE1", json!({})),
        log(
            "RECIPE1",
            json!({"unit":"grams","amount":333.3,"loggedMinute":59}),
        ),
        log("RECIPE21", json!({"loggedMinute":7})),
        log("RECIPE22", json!({"unit":"grams","amount":50})),
        log("RECIPE4", json!({"amount":1})),
        log("RECIPE4", json!({"unit":"grams","amount":10})),
        log("RECIPE5", json!({"amount":50.5})),
        log("RECIPE5", json!({"amount":0})),
        log("RECIPE1", json!({"unit":"grams","amount":10_001})),
        log("RECIPE5", json!({"loggedHour":24})),
        log("RECIPE23", json!({})),
        // Who sees recipes, from now on and for those there are.
        send(
            M::PUT,
            "recipes/sharing",
            json!({"defaultVisibility":"private"}),
        ),
        send(
            M::PUT,
            "recipes/sharing",
            json!({"defaultVisibility":"everybody"}),
        ),
        send(
            M::PUT,
            "recipes/sharing",
            json!({"defaultVisibility":"followers","applyToExisting":1}),
        ),
        // What a link and a line of text say. No page is asked for.
        send(M::POST, "recipes/import", json!({"url":"recipe"})),
        send(
            M::POST,
            "recipes/import",
            json!({"url":"http://127.0.0.1/soup"}),
        ),
        send(
            M::POST,
            "recipes/match",
            json!({"text":"1 1/2 cups Tamsin lentils"}),
        ),
        send(
            M::POST,
            "recipes/match",
            json!({"text":"2 medium tamsin carrots, raw (sliced)"}),
        ),
        send(
            M::POST,
            "recipes/match",
            json!({"text":"200-300 g lentil soup changed"}),
        ),
        send(
            M::POST,
            "recipes/match",
            json!({"text":"200-300 g lentil soup changed","recipeId":"RECIPE1"}),
        ),
        send(
            M::POST,
            "recipes/match",
            json!({"text":"2-3 tbsp tamsin lentils"}),
        ),
        send(M::POST, "recipes/match", json!({"text":""})),
        // Old addresses of an app in a browser that was not loaded again.
        send(M::PUT, "recipes/RECIPE1/photo", Value::Null),
        send(M::PUT, "nutrition/food-pictures/own", Value::Null),
        // A photo of a recipe.
        send(M::POST, "recipes/RECIPE1/photo-upload", photo.clone()),
        send(
            M::POST,
            "recipes/RECIPE22/photo-upload",
            with(json!({"contentType":"image/webp"})),
        ),
        send(
            M::POST,
            "recipes/RECIPE1/photo-upload",
            with(json!({"contentType":"image/gif"})),
        ),
        send(
            M::POST,
            "recipes/RECIPE1/photo-upload",
            with(json!({"sizeBytes":10_485_761})),
        ),
        send(
            M::POST,
            "recipes/RECIPE1/photo",
            json!({"uploadId":"FILE26"}),
        ),
        send(
            M::POST,
            "recipes/RECIPE1/photo",
            json!({"uploadId":"FILE27"}),
        ),
        send(
            M::POST,
            "recipes/RECIPE1/photo",
            json!({"uploadId":"FILE28"}),
        ),
        send(M::POST, "recipes/RECIPE1/photo", json!({})),
        send(M::DELETE, "recipes/RECIPE1/photo", Value::Null),
        send(M::DELETE, "recipes/RECIPE1/photo", Value::Null),
        send(M::DELETE, "recipes/RECIPE22/photo", Value::Null),
        // A photo of a meal.
        meal(json!(["ENTRY1", "ENTRY12", "ENTRY1"])),
        meal(json!(["ENTRY1", "ENTRY13"])),
        meal(json!(["ENTRY1", "ENTRY15"])),
        meal(json!(["ENTRY14"])),
        meal(json!(["ENTRY31"])),
        meal(json!([])),
        send(
            M::POST,
            "nutrition/photos/uploads",
            with(json!({"entryIds":["ENTRY1"],"sizeBytes":10_485_761})),
        ),
        send(
            M::POST,
            "nutrition/photos/uploads/UPLOAD21/attach",
            Value::Null,
        ),
        send(
            M::POST,
            "nutrition/photos/uploads/UPLOAD22/attach",
            Value::Null,
        ),
        send(
            M::POST,
            "nutrition/photos/uploads/UPLOAD23/attach",
            Value::Null,
        ),
        send(M::POST, "nutrition/photos/uploads/none/attach", Value::Null),
        send(
            M::DELETE,
            "nutrition/photos/PHOTO11?entryId=ENTRY12",
            Value::Null,
        ),
        send(M::DELETE, "nutrition/photos/PHOTO12", Value::Null),
        send(M::DELETE, "nutrition/photos/PHOTO12", Value::Null),
        send(
            M::DELETE,
            "nutrition/photos/PHOTO18?entryId=none",
            Value::Null,
        ),
        // A picture of a food.
        own(json!({"key":"marrow pie"})),
        own(json!({"key":"unknown"})),
        own(json!({})),
        send(
            M::POST,
            "nutrition/food-pictures/own",
            json!({"key":"marrow pie","uploadId":"FILE28"}),
        ),
        send(
            M::PUT,
            "nutrition/food-pictures",
            json!({"key":"marrow rice","code":"01668001"}),
        ),
        send(
            M::PUT,
            "nutrition/food-pictures",
            json!({"key":"marrow cola","code":"01668009"}),
        ),
        send(
            M::PUT,
            "nutrition/food-pictures",
            json!({"key":"marrow cola","code":"1668"}),
        ),
        send(
            M::PUT,
            "nutrition/food-pictures",
            json!({"key":"marrow cola","code":"16x8"}),
        ),
        send(
            M::DELETE,
            "nutrition/food-pictures?key=quillon%20oats",
            Value::Null,
        ),
        send(M::DELETE, "nutrition/food-pictures?key=dinner", Value::Null),
        send(M::DELETE, "nutrition/food-pictures", Value::Null),
        // And away.
        send(M::DELETE, "recipes/RECIPE6", Value::Null),
        send(M::DELETE, "recipes/RECIPE6", Value::Null),
        send(M::DELETE, "recipes/RECIPE3", Value::Null),
        send(M::DELETE, "recipes/none", Value::Null),
    ]
}

fn app() -> Vec<Write> {
    use Method as M;
    let send = |method, path: &str, key: u8, sent| -> Write {
        let key = format!("91680000-0000-4000-8000-0000000001{key:02}");
        let key: &str = key.leak();
        (Way::App, method, fill(path).leak(), Some(key), filled(sent))
    };
    // These two save nothing, and need no key.
    let ask =
        |path: &str, sent| -> Write { (Way::App, M::POST, fill(path).leak(), None, filled(sent)) };
    let line = |text: &str, food: Value, grams: Value, how: Value| json!({"text":text,"foodId":food,"grams":grams,"gramsSource":how});
    let draft = json!({"id":"NEW1","name":" App dish ","description":null,"sourceUrl":null,"servings":2,"prepMinutes":1,"cookMinutes":2,
        "cookedWeightGrams":null,"steps":["Mix."],"visibility":"friends","ingredients":[
            line("2 tbsp stock",json!("FOOD32"),json!(30.5),json!("serving")),
            line("1 carrot",json!("usda:168031"),json!(61),Value::Null),
            line("Salt",Value::Null,Value::Null,Value::Null)]});
    let changed = |fields: Value| {
        let mut body = draft.clone();
        body.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        body
    };
    // The line that is there keeps its numbers, though its food has others.
    let mut edit = json!({"updatedAt":"2021-04-02T05:00:00.000Z","name":"Rye bread","description":"","sourceUrl":null,"servings":4,
        "prepMinutes":null,"cookMinutes":30,"cookedWeightGrams":95.5,"steps":[],"ingredients":[
            {"id":"LINE58","text":"75 g rye","foodId":null,"grams":75,"gramsSource":"weight"},
            {"id":null,"text":"100 g carrots","foodId":"FOOD31","grams":100,"gramsSource":"weight"}]});
    let first = edit.clone();
    edit["updatedAt"] = json!("2021-04-02T05:00:00.001Z");
    let stale = edit.clone();
    // And this one gets a line with a food.
    let pie = json!({"updatedAt":"2021-04-02T08:00:00.000Z","name":"Pie","description":"Of carrots","sourceUrl":null,"servings":8,
        "prepMinutes":null,"cookMinutes":90,"cookedWeightGrams":1200,"steps":["Bake."],
        "ingredients":[line("2 carrots",json!("FOOD31"),json!(122),json!("serving"))]});
    let mut itself = pie.clone();
    itself["ingredients"][0]["foodId"] = json!("FOOD13");
    let log = |recipe: &str, key, id: &str, sent: Value| {
        let mut body =
            json!({"id":id,"date":"2021-04-10","time":"18:45","unit":"servings","amount":0.5});
        body.as_object_mut()
            .unwrap()
            .extend(sent.as_object().unwrap().clone());
        send(
            M::POST,
            &format!("nutrition/recipes/{recipe}/log"),
            key,
            body,
        )
    };
    let photo = json!({"contentType":"image/jpeg","sizeBytes":4096});
    let with = |fields: Value| {
        let mut body = photo.clone();
        body.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        body
    };
    let used = |id: &str| json!({"uploadId":id});
    vec![
        send(M::POST, "nutrition/recipes", 1, draft.clone()),
        send(M::POST, "nutrition/recipes", 1, draft.clone()),
        send(
            M::POST,
            "nutrition/recipes",
            1,
            changed(json!({"name":"Another"})),
        ),
        send(M::POST, "nutrition/recipes", 2, draft.clone()),
        send(
            M::POST,
            "nutrition/recipes",
            3,
            changed(
                json!({"id":"NEW2","ingredients":[line("Rice",json!("FOOD21"),json!(1),Value::Null)]}),
            ),
        ),
        send(
            M::POST,
            "nutrition/recipes",
            4,
            changed(
                json!({"id":"NEW3","ingredients":[line("Rice",json!("FOOD31"),Value::Null,Value::Null)]}),
            ),
        ),
        send(
            M::POST,
            "nutrition/recipes",
            5,
            changed(json!({"id":"NEW4","visibility":"followers"})),
        ),
        send(
            M::POST,
            "nutrition/recipes",
            6,
            changed(json!({"id":"NEW5","visibility":null,"cookedWeightGrams":200})),
        ),
        send(M::PUT, "nutrition/recipes/RECIPE5", 7, stale),
        send(M::PUT, "nutrition/recipes/RECIPE5", 8, first.clone()),
        send(M::PUT, "nutrition/recipes/RECIPE5", 8, first.clone()),
        send(M::PUT, "nutrition/recipes/RECIPE5", 9, first),
        // A recipe cannot be made of itself.
        send(M::PUT, "nutrition/recipes/RECIPE8", 49, itself),
        send(M::PUT, "nutrition/recipes/RECIPE8", 50, pie.clone()),
        send(M::PUT, "nutrition/recipes/RECIPE8", 50, pie),
        send(
            M::PATCH,
            "nutrition/recipes/RECIPE4",
            10,
            json!({"visibility":"private"}),
        ),
        send(
            M::PATCH,
            "nutrition/recipes/RECIPE4",
            11,
            json!({"visibility":"followers"}),
        ),
        send(
            M::POST,
            "nutrition/recipes/RECIPE22/copy",
            12,
            json!({"id":"NEW6"}),
        ),
        send(
            M::POST,
            "nutrition/recipes/RECIPE22/copy",
            12,
            json!({"id":"NEW6"}),
        ),
        send(
            M::POST,
            "nutrition/recipes/RECIPE21/copy",
            13,
            json!({"id":"NEW7"}),
        ),
        send(
            M::POST,
            "nutrition/recipes/RECIPE23/copy",
            14,
            json!({"id":"NEW8"}),
        ),
        send(
            M::POST,
            "nutrition/recipes/RECIPE21/copy",
            15,
            json!({"id":"RECIPE21"}),
        ),
        // Not every line of this one has a food.
        send(
            M::POST,
            "nutrition/recipes/NEW1/copy",
            51,
            json!({"id":"NEW15"}),
        ),
        send(
            M::POST,
            "nutrition/recipes/NEW1/copy",
            51,
            json!({"id":"NEW15"}),
        ),
        log("RECIPE21", 16, "NEW9", json!({})),
        log("RECIPE21", 16, "NEW9", json!({})),
        log(
            "RECIPE5",
            17,
            "NEW10",
            json!({"unit":"grams","amount":120.4}),
        ),
        log("RECIPE4", 18, "NEW11", json!({"unit":"grams","amount":10})),
        log("RECIPE21", 19, "NEW12", json!({"amount":51})),
        log("RECIPE23", 20, "NEW13", json!({})),
        log(
            "RECIPE5",
            48,
            "NEW14",
            json!({"unit":"grams","amount":10_001}),
        ),
        ask(
            "nutrition/recipes/import",
            json!({"url":"http://[::1]/soup"}),
        ),
        ask(
            "nutrition/recipes/match-ingredient",
            json!({"text":"2 tbsp tamsin stock","query":null,"recipeId":null}),
        ),
        ask(
            "nutrition/recipes/match-ingredient",
            json!({"text":"2 tbsp","query":"tamsin carrots raw"}),
        ),
        send(
            M::POST,
            "nutrition/recipes/RECIPE5/photo-uploads",
            21,
            photo.clone(),
        ),
        send(
            M::POST,
            "nutrition/recipes/RECIPE5/photo-uploads",
            21,
            photo.clone(),
        ),
        send(
            M::POST,
            "nutrition/recipes/RECIPE5/photo-uploads",
            22,
            with(json!({"sizeBytes":0})),
        ),
        send(
            M::PUT,
            "nutrition/recipes/RECIPE5/photo",
            23,
            used("FILE26"),
        ),
        send(
            M::PUT,
            "nutrition/recipes/RECIPE5/photo",
            24,
            used("FILE27"),
        ),
        send(M::PUT, "nutrition/recipes/RECIPE5/photo", 25, used("none")),
        send(
            M::DELETE,
            "nutrition/recipes/RECIPE22/photo",
            26,
            Value::Null,
        ),
        send(
            M::DELETE,
            "nutrition/recipes/RECIPE22/photo",
            26,
            Value::Null,
        ),
        send(
            M::POST,
            "nutrition/photo-uploads",
            27,
            with(json!({"entryIds":["ENTRY10","ENTRY2"]})),
        ),
        send(
            M::POST,
            "nutrition/photo-uploads",
            27,
            with(json!({"entryIds":["ENTRY10","ENTRY2"]})),
        ),
        send(
            M::POST,
            "nutrition/photo-uploads",
            28,
            with(json!({"entryIds":["ENTRY13"]})),
        ),
        send(
            M::POST,
            "nutrition/photo-uploads",
            29,
            with(json!({"entryIds":["ENTRY1","ENTRY15"]})),
        ),
        send(
            M::POST,
            "nutrition/photo-uploads",
            30,
            with(json!({"entryIds":["ENTRY31"]})),
        ),
        send(
            M::DELETE,
            "nutrition/photo-uploads/UPLOAD21",
            31,
            Value::Null,
        ),
        send(
            M::DELETE,
            "nutrition/photo-uploads/UPLOAD21",
            32,
            Value::Null,
        ),
        send(
            M::DELETE,
            "nutrition/photo-uploads/UPLOAD24",
            33,
            Value::Null,
        ),
        send(
            M::POST,
            "nutrition/photo-uploads/UPLOAD22/attach",
            34,
            Value::Null,
        ),
        send(
            M::POST,
            "nutrition/photo-uploads/UPLOAD22/attach",
            34,
            Value::Null,
        ),
        send(
            M::POST,
            "nutrition/photo-uploads/UPLOAD23/attach",
            35,
            Value::Null,
        ),
        send(
            M::POST,
            "nutrition/photo-uploads/UPLOAD25/attach",
            36,
            Value::Null,
        ),
        send(
            M::DELETE,
            "nutrition/photos/PHOTO13?entryId=ENTRY13",
            37,
            Value::Null,
        ),
        send(M::DELETE, "nutrition/photos/PHOTO11", 38, Value::Null),
        send(M::DELETE, "nutrition/photos/PHOTO11", 38, Value::Null),
        send(
            M::POST,
            "nutrition/entries/ENTRY8/picture-uploads",
            39,
            photo.clone(),
        ),
        send(
            M::POST,
            "nutrition/entries/ENTRY14/picture-uploads",
            40,
            photo,
        ),
        send(
            M::PUT,
            "nutrition/entries/ENTRY8/picture",
            41,
            json!({"productCode":"01668003"}),
        ),
        send(
            M::PUT,
            "nutrition/entries/ENTRY8/picture",
            42,
            json!({"productCode":"166"}),
        ),
        send(
            M::PUT,
            "nutrition/entries/ENTRY8/picture",
            43,
            used("FILE28"),
        ),
        send(
            M::DELETE,
            "nutrition/entries/ENTRY2/picture",
            44,
            Value::Null,
        ),
        send(
            M::DELETE,
            "nutrition/entries/ENTRY14/picture",
            45,
            Value::Null,
        ),
        send(M::DELETE, "nutrition/recipes/RECIPE7", 46, Value::Null),
        send(M::DELETE, "nutrition/recipes/RECIPE7", 46, Value::Null),
        send(M::DELETE, "nutrition/recipes/RECIPE22", 47, Value::Null),
    ]
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn answers_stay_the_same() {
    STARTED.set(Utc::now()).unwrap();
    // A search for a food or a picture asks a public database, and a sent photo is looked
    // for in the store. Here nobody answers.
    let (proxy, asked) = trap().await;
    let setup = Setup::behind(&proxy).await;
    let client = &setup.client;
    let owner = Person::sign_in(client, &setup.auth, "recipe-owner", 1).await;
    let friend = Person::sign_in(client, &setup.auth, "recipe-friend", 2).await;
    let blocked = Person::sign_in(client, &setup.auth, "recipe-blocked", 3).await;
    let other = Person::sign_in(client, &setup.auth, "recipe-other", 4).await;
    let people = [&owner, &friend, &blocked, &other];
    let open = owner.get(Way::App, "nutrition/photo-uploads").send().await;
    let open: Value = open.unwrap().json().await.unwrap();
    let until: DateTime<Utc> = open["items"][0]["putExpiresAt"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    let mut answers = Answers::new(
        client,
        &people,
        until - Duration::minutes(10),
        &IDS,
        prepare,
    );
    answers.reads(&READS, fill).await;
    // The next page, for the one it belongs to and for everybody else.
    let list = "nutrition/recipes?limit=4";
    let page = owner.get(Way::App, list).send().await.unwrap();
    let page: Value = page.json().await.unwrap();
    let next = format!("{list}&cursor={}", page["nextCursor"].as_str().unwrap());
    for person in people {
        let name = format!("{} GET /api/v1/{list}&cursor=NEXT", person.id);
        answers.add(name, person.get(Way::App, &next)).await;
    }
    // A server counts requests, and a new one starts at zero.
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
        let method = method.parse().unwrap();
        let request = setup.client.request(method, format!("{URL}{url}"));
        let request = request.header("origin", ORIGIN).json(&json!({}));
        let name = format!("nobody {url}");
        answers.add(name, request).await;
    }
    let (after_web, after_app) = AFTER.split_at(8);
    answers.writes(&web).await;
    answers.reads(after_web, fill).await;
    drop(setup._server);
    let setup = Setup::behind(&proxy).await;
    answers.writes(&app).await;
    answers.reads(after_app, fill).await;
    drop(setup);
    answers.outside(&asked);
    // An address in a header is signed too, and the answer is kept as long as that works.
    let left = Regex::new("max-age=[1-9][0-9]*").unwrap();
    for answer in &mut answers.found {
        if let Some(address) = answer.pointer_mut("/headers/location") {
            prepare(address);
            let cache = answer.pointer_mut("/headers/cache-control").unwrap();
            *cache = json!(left.replace(cache.as_str().unwrap(), "max-age=<left>"));
        }
    }
    answers.compare("recipes", include_str!("recipes_answers.json"));
}
