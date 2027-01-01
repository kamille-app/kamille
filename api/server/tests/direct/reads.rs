//! Asks for every GET route of the website and the phone app once, as an
//! account that has some of everything. `reads.txt` lists what each answers.
use super::{LOGIN, ORIGIN, URL, check, client, database, start_behind};
use reqwest::header;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    net::{IpAddr, UdpSocket},
    path::Path,
    process::Command,
    sync::{Arc, Mutex},
};
use tokio::{io::AsyncReadExt, net::TcpListener};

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

/// The other ends of a process's sockets that are not on this machine. An idle
/// connection to a provider stays open longer than this test takes.
fn elsewhere(process: u32) -> Vec<String> {
    let list = Command::new("lsof")
        .args(["-nP", "-a", "-i", "-F", "n", "-p", &process.to_string()])
        .output()
        .expect("this test needs lsof");
    let list = String::from_utf8(list.stdout).unwrap();
    assert!(!list.is_empty(), "lsof shows no socket of {process}");
    let ends = list.lines().filter_map(|line| line.split_once("->"));
    ends.map(|(_, end)| end)
        .filter(|end| {
            let host = end.rsplit_once(':').unwrap().0;
            let host: IpAddr = host.trim_matches(['[', ']']).parse().unwrap();
            !host.is_loopback()
        })
        .map(str::to_owned)
        .collect()
}

/// A proxy that passes nothing on. It notes what it was asked for and hangs up.
pub async fn trap() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(vec![]));
    let notes = asked.clone();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut start = [0; 1000];
            let length = socket.read(&mut start).await.unwrap_or(0);
            let start = String::from_utf8_lossy(&start[..length]);
            let line = start.lines().next().unwrap_or_default();
            notes.lock().unwrap().push(line.to_owned());
        }
    });
    (address, asked)
}

/// An exception names one status and why. A route that needs one of the refused
/// ones is a finding.
fn exception(text: &str) -> Result<u16, &'static str> {
    let (status, reason) = text.split_once(' ').unwrap_or((text, ""));
    match status.parse() {
        _ if reason.trim().is_empty() => Err("needs a reason"),
        Ok(200) => Err("is no exception"),
        Ok(401 | 429 | 500..) => Err("can not be an exception"),
        Ok(status @ 100..500) => Ok(status),
        _ => Err("needs one exact status"),
    }
}

/// The two imports of the account "reads", with what the first row found.
const IMPORTS: [(&str, &str, &str); 2] = [
    (
        "books/imports/c5030000-0000-4000-8000-000000000003/rows",
        "The Test Garden",
        "c5010000-0000-4000-8000-000000000001",
    ),
    (
        "watching/imports/c5030000-0000-4000-8000-000000000011/rows",
        "A Test Film",
        "",
    ),
];

/// What an import found is private: a friend and a stranger hear that there is none.
async fn only_the_owner_sees_an_import(client: &reqwest::Client) {
    for (email, status) in [
        ("reads@example.test", 200),
        ("reads-friend@example.test", 404),
        ("odd-eastern@example.test", 404),
    ] {
        let login = json!({"email":email,"password":"Café parity 42"});
        let app = check(client.post(format!("{URL}{LOGIN}")).json(&login), 200).await;
        let token = app.headers()["set-auth-token"].to_str().unwrap();
        for (rows, title, image) in IMPORTS {
            let request = client
                .get(format!("{URL}/api/v1/{rows}"))
                .bearer_auth(token);
            let body: Value = check(request, status).await.json().await.unwrap();
            if status == 404 {
                let missing = json!({"error":{"code":"not_found","message":"Import not found."}});
                assert_eq!(body, missing, "{email}");
                continue;
            }
            let [row] = body["items"].as_array().unwrap().as_slice() else {
                panic!("{body}");
            };
            assert_eq!(row["match"]["title"], title);
            assert_eq!(row["match"]["imageId"].as_str().unwrap_or(""), image);
        }
    }
}

/// A server that cannot save still shows what an import found, without the picture of a file,
/// because it cannot sign the address. The film has no poster.
pub async fn imports_while_read_only(client: &reqwest::Client, auth: &sqlx::PgPool) {
    // It cannot clean old ones.
    let new: i64 = sqlx::query_scalar("SELECT reads_test.imports_from_now()")
        .fetch_one(auth)
        .await
        .unwrap();
    assert!(new > 1);
    only_the_owner_sees_an_import(client).await;
    let login = json!({"email":"reads@example.test","password":"Café parity 42"});
    let app = check(client.post(format!("{URL}{LOGIN}")).json(&login), 200).await;
    let token = app.headers()["set-auth-token"].to_str().unwrap();
    for (rows, ..) in IMPORTS {
        let request = client
            .get(format!("{URL}/api/v1/{rows}"))
            .bearer_auth(token);
        let body: Value = check(request, 200).await.json().await.unwrap();
        assert!(body["items"][0]["match"]["imageUrl"].is_null());
    }
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn every_get_route_answers() {
    assert_eq!(exception("404 Not set up"), Ok(404));
    for text in [
        "404",
        "404 ",
        "4xx Any",
        "20 Short",
        "200 Fine",
        "401 Signed out",
        "429 Too many",
        "500 Broken",
        "503 Busy",
    ] {
        assert!(exception(text).is_err(), "{text}");
    }
    let routes = inventory();
    let examples = examples(&routes);
    let client = client();
    // Nothing may ask an outside service. Most clients use this proxy, which
    // passes nothing on. The last check finds a connection that went past it.
    let (proxy, asked_outside) = trap().await;
    let auth = database("auth", "AUTH_PARITY_DB_PASSWORD");
    let server = start_behind(&client, &auth, false, Some(&proxy)).await;
    let login = || {
        client
            .post(format!("{URL}{LOGIN}"))
            .json(&json!({"email":"reads@example.test","password":"Café parity 42"}))
    };
    let browser = check(login().header("origin", ORIGIN), 200).await;
    let mut cookies = browser.headers().get_all(header::SET_COOKIE).iter();
    let cookie = cookies.next_back().unwrap().to_str().unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let app = check(login(), 200).await;
    let token = app.headers()["set-auth-token"].to_str().unwrap();

    only_the_owner_sees_an_import(&client).await;

    let mut asked = BTreeSet::new();
    let mut wrong = vec![];
    let lines = include_str!("reads.txt").lines();
    for line in lines.filter(|line| !line.is_empty() && !line.starts_with('#')) {
        let (address, answer) = line.split_once(' ').unwrap();
        let Some(route) = route_of(&routes, address) else {
            wrong.push(format!("{address} is not in api/routes.json"));
            continue;
        };
        if !asked.insert(route) {
            wrong.push(format!("{route} is listed twice"));
        }
        // The one client on these routes that uses no proxy. It asks for two
        // letters or more.
        let searched = address.split_once("q=").map_or("", |(_, q)| q);
        if route.ends_with("/places") && searched.len() > 1 {
            wrong.push(format!("{address} would ask the place search"));
            continue;
        }
        let request = client.get(format!("{URL}{address}"));
        let request = if route.starts_with("/api/v1/") {
            request.bearer_auth(token)
        } else {
            request.header("cookie", cookie)
        };
        let response = request.send().await.unwrap();
        for asked in asked_outside.lock().unwrap().drain(..) {
            wrong.push(format!("{address} asks an outside service: {asked}"));
        }
        let status = response.status().as_u16();
        if let Some(text) = answer.strip_prefix("! ") {
            match exception(text) {
                Ok(expected) if expected == status => {}
                Ok(_) => wrong.push(format!("{address} answers {status}, not {text}")),
                Err(why) => wrong.push(format!("{address}: the exception `{text}` {why}")),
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
    wrong.extend(
        elsewhere(server.0.id())
            .into_iter()
            .map(|end| format!("The server has a connection to {end}")),
    );
    // Show that such a connection is seen. This one sends nothing.
    let socket = UdpSocket::bind("0.0.0.0:0").unwrap();
    socket.connect("192.0.2.1:9").unwrap();
    assert_eq!(elsewhere(std::process::id()), ["192.0.2.1:9"]);
    let missing = routes.iter().filter(|r| !asked.contains(r.as_str()));
    wrong.extend(missing.map(|r| format!("{r} is not in api/server/tests/direct/reads.txt")));
    assert!(wrong.is_empty(), "{wrong:#?}");
}
