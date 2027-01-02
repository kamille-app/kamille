//! What the app may log as eaten and change in it, at each limit and just beyond it, and
//! which food a barcode finds when more than one has it. Every date here is fixed.
use super::{
    direct_answers::Setup,
    direct_sharing::{Person, Way, body},
};
use reqwest::Method;
use serde_json::{Value, json};

const ENTRIES: &str = "nutrition/entries";
const DAY: &str = "nutrition/days/2021-04-06";

fn id(n: usize) -> String {
    format!("fe110000-0000-4000-8000-{n:012}")
}
fn food(n: u8) -> String {
    format!("fa110000-0000-4000-8000-0000000000{n}")
}
fn quick() -> Value {
    json!({"id":id(0),"kind":"quick_add","date":"2021-04-06","time":"07:45","name":"Tea",
        "nutrients":{"caloriesKcal":80}})
}
fn eaten() -> Value {
    json!({"id":id(1),"kind":"food","date":"2021-04-06","time":"07:45","foodId":food(10),
        "servingLabel":"Cup","quantity":2})
}
/// The same with one other field. The name of one inside another has a slash.
fn with(base: &Value, field: &str, value: Value) -> Value {
    let mut sent = base.clone();
    match field.split_once('/') {
        Some((outer, inner)) => sent[outer][inner] = value,
        None => sent[field] = value,
    }
    sent
}
fn without(base: &Value, field: &str) -> Value {
    let mut sent = base.clone();
    sent.as_object_mut().unwrap().remove(field).expect(field);
    sent
}

/// What no field of an entry may be. Each is refused for a new entry and for a change.
fn wrong() -> Vec<(&'static str, Vec<Value>)> {
    let long = |count: usize, end: &str| json!("🍊".repeat(count) + end);
    let amount = |beyond: f64| {
        let wrong = [json!(-0.01), json!(beyond), json!("1"), json!(true)];
        wrong.into_iter().chain([json!([1]), json!({})]).collect()
    };
    let mut all = vec![
        (
            "date",
            vec![
                json!("1899-12-31"),
                json!("2101-01-01"),
                json!("1900-02-29"),
                json!("2021-04-31"),
                json!("2021-4-06"),
                json!("2021-04-06T00:00:00Z"),
                json!(" 2021-04-06"),
                json!(""),
                json!(20210406),
                Value::Null,
            ],
        ),
        (
            "time",
            vec![
                json!("24:00"),
                json!("07:60"),
                json!("7:45"),
                json!("07:45:00"),
                json!("07-45"),
                json!("+7:45"),
                json!(""),
                json!(745),
                Value::Null,
            ],
        ),
        (
            "name",
            vec![long(60, "a"), json!("Tea\0"), json!(7), json!(["Tea"])],
        ),
        ("nutrients", vec![json!(80), json!([80]), Value::Null]),
        ("volumeMl", {
            let mut wrong: Vec<Value> = amount(5000.1);
            wrong.extend([json!(0), json!(0.09)]);
            wrong
        }),
        ("nutrients/caloriesKcal", {
            let mut wrong: Vec<Value> = amount(10000.01);
            wrong.push(Value::Null);
            wrong
        }),
    ];
    for field in ["proteinGrams", "carbsGrams", "fatGrams", "fiberGrams"] {
        let field: &str = format!("nutrients/{field}").leak();
        all.push((field, amount(1000.01)));
    }
    all
}
/// The same for the fields that only a food has.
fn wrong_food() -> Vec<(&'static str, Vec<Value>)> {
    vec![
        (
            "quantity",
            vec![
                json!(0),
                json!(0.009),
                json!(-1),
                json!(100.01),
                json!("1"),
                Value::Null,
            ],
        ),
        (
            "servingLabel",
            vec![
                json!("Barrel"),
                json!(" "),
                json!("🍊".repeat(501)),
                json!(1),
                Value::Null,
            ],
        ),
    ]
}

/// What is allowed, and what the entry then has. A number is rounded to two places.
const LIMITS: [(&str, &str, &str); 24] = [
    ("date", r#""1900-01-01""#, r#""1900-01-01""#),
    ("date", r#""2100-12-31""#, r#""2100-12-31""#),
    ("date", r#""2000-02-29""#, r#""2000-02-29""#),
    ("time", r#""00:00""#, r#""00:00""#),
    ("time", r#""23:59""#, r#""23:59""#),
    ("name", r#"" \ufeffTea\u00a0""#, r#""Tea""#),
    ("name", r#""  ""#, r#""Quick add""#),
    ("name", "null", r#""Quick add""#),
    ("volumeMl", "0.1", "0.1"),
    ("volumeMl", "5000", "5000"),
    ("volumeMl", "0.16", "0.2"),
    ("volumeMl", "null", "null"),
    ("nutrients/caloriesKcal", "0", "0"),
    ("nutrients/caloriesKcal", "10000", "10000"),
    ("nutrients/caloriesKcal", "0.126", "0.13"),
    ("nutrients/proteinGrams", "1000", "1000"),
    ("nutrients/proteinGrams", "0.126", "0.13"),
    ("nutrients/proteinGrams", "null", "0"),
    ("nutrients/carbsGrams", "1000", "1000"),
    ("nutrients/carbsGrams", "null", "0"),
    ("nutrients/fatGrams", "1000", "1000"),
    ("nutrients/fatGrams", "null", "0"),
    ("nutrients/fiberGrams", "1000", "1000"),
    ("nutrients/fiberGrams", "null", "0"),
];

fn same(found: &Value, expected: &Value) -> bool {
    match (found.as_f64(), expected.as_f64()) {
        (Some(found), Some(expected)) => found == expected,
        _ => found == expected,
    }
}
fn shows(entry: &Value, field: &str, expected: &Value) {
    let found = entry.pointer(&format!("/{field}")).unwrap();
    assert!(same(found, expected), "{field}: {found}, not {expected}");
}

async fn refused(person: &Person<'_>, method: Method, path: &str, sent: Value) {
    println!("{method} {path} {sent}");
    let reply = body(person.send(Way::App, method, path, sent), 422).await;
    assert_eq!(reply["error"]["code"], "invalid_request");
    assert!(!reply["error"]["issues"].as_array().unwrap().is_empty());
}

/// The first two changes of each account, one entry of each kind, and the day with them.
async fn begin(person: &Person<'_>, first: usize) -> ([String; 2], Value) {
    let ids = [id(first), id(first + 1)];
    for (sent, id) in [quick(), eaten()].iter().zip(&ids) {
        let sent = with(sent, "id", json!(id));
        body(person.send(Way::App, Method::POST, ENTRIES, sent), 201).await;
    }
    let day = body(person.get(Way::App, DAY), 200).await;
    assert_eq!(day["entries"].as_array().unwrap().len(), 2);
    (ids.map(|id| format!("{ENTRIES}/{id}")), day)
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn entries_and_barcodes_have_limits() {
    let setup = Setup::new().await;
    let sign_in = |id| Person::sign_in(&setup.client, &setup.auth, id, 0);
    let person = sign_in("food-limits-1").await;
    new_entries(&person).await;
    barcodes(&person).await;
    changes(&sign_in("food-limits-2").await).await;
    allowed(&sign_in("food-limits-3").await).await;
}

async fn new_entries(person: &Person<'_>) {
    let refused = |sent| refused(person, Method::POST, ENTRIES, sent);
    let (_, before) = begin(person, 100).await;
    let (quick, eaten) = (quick(), eaten());
    for (field, values) in wrong() {
        for value in values {
            refused(with(&quick, field, value)).await;
        }
    }
    for (field, values) in wrong_food() {
        for value in values {
            refused(with(&eaten, field, value)).await;
        }
    }
    let other = [
        json!("fe110000-0000-1000-8000-000000000002"),
        json!("fe110000-0000-4000-c000-000000000002"),
        json!("fe110000000040008000000000000002"),
        json!("tea"),
        Value::Null,
    ];
    for value in other {
        refused(with(&quick, "id", value)).await;
    }
    for value in [json!("recipe"), json!("Food"), Value::Null] {
        refused(with(&quick, "kind", value)).await;
    }
    for value in [json!(10), Value::Null] {
        refused(with(&eaten, "foodId", value)).await;
    }
    // Text that can be no food names none, as for the food of a recipe.
    for value in ["tea", "example:1", "usda:", "usda:tea", "USDA:1"] {
        let sent = with(&eaten, "foodId", json!(value));
        let reply = body(person.send(Way::App, Method::POST, ENTRIES, sent), 404).await;
        assert_eq!(reply["error"]["code"], "not_found");
    }
    for field in ["id", "kind", "date", "time", "nutrients"] {
        refused(without(&quick, field)).await;
    }
    for field in ["foodId", "servingLabel", "quantity"] {
        refused(without(&eaten, field)).await;
    }
    refused(with(&quick, "nutrients", json!({"proteinGrams":1}))).await;
    assert_eq!(body(person.get(Way::App, DAY), 200).await, before);
}

async fn changes(person: &Person<'_>) {
    let ([quick, eaten], before) = begin(person, 200).await;
    let change = |path, sent| refused(person, Method::PATCH, path, sent);
    let one = |field: &str, value| {
        let base = json!({"nutrients":{}});
        let sent = with(&base, field, value);
        if field.starts_with("nutrients") {
            sent
        } else {
            without(&sent, "nutrients")
        }
    };
    for (field, values) in wrong() {
        for value in values {
            change(&quick, one(field, value)).await;
        }
    }
    for (field, values) in wrong_food() {
        for value in values {
            change(&eaten, one(field, value)).await;
        }
    }
    // Each kind has fields of its own, and nothing is no change.
    for sent in [json!({"quantity":1}), json!({"servingLabel":"Cup"})] {
        change(&quick, sent).await;
    }
    for sent in [
        json!({"name":"Tea"}),
        json!({"nutrients":{"caloriesKcal":1}}),
        json!({"name":"Tea","quantity":1}),
    ] {
        change(&eaten, sent).await;
    }
    for sent in [json!({}), json!({"nutrients":{}}), json!({"sortOrder":1})] {
        change(&quick, sent).await;
    }
    assert_eq!(body(person.get(Way::App, DAY), 200).await, before);
}

async fn allowed(person: &Person<'_>) {
    let add = |sent| person.send(Way::App, Method::POST, ENTRIES, sent);
    // A new entry for each, and then the same as a change of one.
    let ([changed, portion], _) = begin(person, 300).await;
    let (quick, eaten) = (quick(), eaten());
    let long = "🍊".repeat(60);
    let long = ("name", json!(long), json!(long));
    let limits = LIMITS.map(|(field, sent, shown)| {
        let [sent, shown] = [sent, shown].map(|text| serde_json::from_str(text).unwrap());
        (field, sent, shown)
    });
    for (n, (field, sent, shown)) in limits.into_iter().chain([long]).enumerate() {
        println!("{field} {sent}");
        let new = with(&with(&quick, "id", json!(id(310 + n))), field, sent.clone());
        shows(&body(add(new), 201).await, field, &shown);
        let new = match field.split_once('/') {
            Some((_, inner)) => json!({"nutrients":{inner:sent}}),
            None => json!({field:sent}),
        };
        let request = person.send(Way::App, Method::PATCH, &changed, new);
        shows(&body(request, 200).await, field, &shown);
    }
    // A name is not needed, and the amounts that are left out are zero.
    let bare = with(&without(&quick, "name"), "id", json!(id(302)));
    let bare = body(add(bare), 201).await;
    assert_eq!(bare["name"], "Quick add");
    assert!(same(&bare["nutrients"]["fiberGrams"], &json!(0)));

    for (n, (sent, shown, kcal)) in [(0.01, 0.01, 0.5), (100., 100., 5000.), (1.126, 1.13, 56.5)]
        .into_iter()
        .enumerate()
    {
        let new = with(
            &with(&eaten, "id", json!(id(303 + n))),
            "quantity",
            json!(sent),
        );
        let request = person.send(
            Way::App,
            Method::PATCH,
            &portion,
            json!({"quantity":sent,"servingLabel":" cup "}),
        );
        for entry in [body(add(new), 201).await, body(request, 200).await] {
            shows(&entry, "quantity", &json!(shown));
            shows(&entry, "servingLabel", &json!("Cup"));
            shows(&entry, "nutrients/caloriesKcal", &json!(kcal));
        }
    }
}

/// The own food comes first, then the code as it is on the package, then the lower id.
async fn barcodes(person: &Person<'_>) {
    for (code, found) in [("40600018", 11), ("40600032", 31), ("40600049", 42)] {
        let path = format!("nutrition/foods/barcode/{code}");
        let app = body(person.get(Way::App, &path), 200).await;
        assert_eq!(app["id"], food(found), "{code}");
        let web = body(person.get(Way::Web, &path), 200).await;
        assert_eq!(web["food"]["id"], food(found), "{code}");
    }
}
