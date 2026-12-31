//! Asks for every GET route of the website and the phone app once, as an
//! account that has some of everything. `reads.txt` lists what each answers.
use super::{LOGIN, ORIGIN, URL, check, client, database, start};
use reqwest::header;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

/// The segments of a route or address. A parameter is `None`.
fn segments(route: &str) -> Vec<Option<&str>> {
    route
        .split('/')
        .map(|part| (!part.starts_with([':', '{'])).then_some(part))
        .collect()
}

/// The GET routes of the website and the phone app. The inventory has a list
/// of routes in each group, or an object with a route as each key.
fn inventory() -> Vec<String> {
    let groups: Value = serde_json::from_str(include_str!("../../../routes.json")).unwrap();
    let mut found = vec![];
    for group in ["web", "v1"] {
        let routes: Vec<&str> = match &groups[group] {
            Value::Array(routes) => routes.iter().map(|r| r.as_str().unwrap()).collect(),
            Value::Object(routes) => routes.keys().map(String::as_str).collect(),
            _ => panic!("No {group} routes in api/routes.json"),
        };
        let reads = routes.iter().filter_map(|r| r.strip_prefix("GET "));
        found.extend(reads.map(str::to_owned));
    }
    assert!(found.len() > 200);
    found
}

/// The route that serves an address. Names win over parameters, from the left.
fn route_of<'a>(routes: &'a [String], address: &str) -> Option<&'a str> {
    let path: Vec<_> = address.split('?').next().unwrap().split('/').collect();
    let fits = |route: &&String| {
        let route = segments(route);
        route.len() == path.len()
            && route
                .iter()
                .zip(&path)
                .all(|(a, b)| a.is_none_or(|a| a == *b))
    };
    let parameters =
        |route: &&String| -> Vec<bool> { segments(route).iter().map(Option::is_none).collect() };
    let route = routes.iter().filter(fits).min_by_key(parameters);
    route.map(String::as_str)
}

/// The top-level fields of the first JSON example below the heading of each
/// GET route in `docs/api-v1`.
fn examples(routes: &[String]) -> BTreeMap<&str, BTreeSet<String>> {
    let mut found = BTreeMap::new();
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/api-v1");
    for file in fs::read_dir(folder).unwrap() {
        let text = fs::read_to_string(file.unwrap().path()).unwrap();
        // The parts between fences are prose and code in turn.
        let mut heading = vec![];
        for (i, part) in text.split("\n```").enumerate() {
            if i % 2 == 0 {
                if let Some(line) = part.lines().rfind(|line| line.starts_with('#')) {
                    heading = line
                        .split("GET ")
                        .skip(1)
                        .filter_map(|rest| route_of(routes, rest.split(['`', ' ', '?']).next()?))
                        .collect();
                }
            } else if let Some(json) = part.strip_prefix("json\n")
                && let Ok(Value::Object(example)) = serde_json::from_str(json)
            {
                for route in heading.drain(..) {
                    found
                        .entry(route)
                        .or_insert_with(|| example.keys().cloned().collect());
                }
            }
        }
    }
    found
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn every_get_route_answers() {
    let routes = inventory();
    let examples = examples(&routes);
    let client = client();
    let _server = start(&client, &database("auth", "AUTH_PARITY_DB_PASSWORD"), false).await;
    let login = || {
        client
            .post(format!("{URL}{LOGIN}"))
            .json(&json!({"email":"reads@example.test","password":"Café parity 42"}))
    };
    let browser = check(login().header("origin", ORIGIN), 200).await;
    let cookie = browser.headers().get_all(header::SET_COOKIE).iter();
    let cookie = cookie.last().unwrap().to_str().unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let app = check(login(), 200).await;
    let token = app.headers()["set-auth-token"].to_str().unwrap();

    let mut asked = BTreeSet::new();
    let mut wrong = vec![];
    let lines = include_str!("reads.txt").lines();
    for line in lines.filter(|line| !line.starts_with('#')) {
        let (address, answer) = line.split_once(' ').unwrap();
        let Some(route) = route_of(&routes, address) else {
            wrong.push(format!("{address} is not in api/routes.json"));
            continue;
        };
        if !asked.insert(route) {
            wrong.push(format!("{route} is listed twice"));
        }
        let request = client.get(format!("{URL}{address}"));
        let request = if route.starts_with("/api/v1/") {
            request.bearer_auth(token)
        } else {
            request.header("cookie", cookie)
        };
        let response = request.send().await.unwrap();
        let status = response.status().as_u16();
        if let Some(expected) = answer.strip_prefix("! ") {
            if !expected.starts_with(&format!("{status} ")) {
                wrong.push(format!("{address} answers {status}, not {expected}"));
            }
            continue;
        }
        let text = response.text().await.unwrap();
        let fields = match serde_json::from_str(&text) {
            Ok(Value::Object(body)) if status == 200 => body.into_iter().map(|(k, _)| k).collect(),
            Ok(Value::Array(_)) if status == 200 => BTreeSet::from(["[]".to_owned()]),
            _ => {
                wrong.push(format!("{address} answers {status}: {text}"));
                continue;
            }
        };
        let expected = match answer.strip_prefix("= ").unwrap() {
            "docs" => match examples.get(route) {
                Some(example) => example.clone(),
                None => {
                    wrong.push(format!("{route} has no example in docs/api-v1"));
                    continue;
                }
            },
            fields => fields.split(' ').map(str::to_owned).collect(),
        };
        if fields != expected {
            wrong.push(format!("{address} has {fields:?}, not {expected:?}"));
        }
    }
    let missing = routes.iter().filter(|r| !asked.contains(r.as_str()));
    wrong.extend(missing.map(|r| format!("{r} is not in api/server/tests/direct/reads.txt")));
    assert!(wrong.is_empty(), "{wrong:#?}");
}
