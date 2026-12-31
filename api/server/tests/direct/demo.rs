//! The pages of an account that `kamille demo-seed` filled, over HTTP. What the
//! app works out by itself has to fit what the command added and what other
//! pages show. At the end, the account is deleted as a person would do it.
use super::{LOGIN, ORIGIN, URL, check, client, database, start};
use reqwest::header;
use serde_json::{Value, json};
use std::{collections::HashMap, env, fs};

const EMAIL: &str = "demo-seed@example.test";
const PASSWORD: &str = "Café parity 42";

fn list(value: &Value) -> &Vec<Value> {
    value.as_array().unwrap_or_else(|| panic!("{value}"))
}
fn number(value: &Value) -> f64 {
    match value {
        Value::String(text) => text.parse().unwrap(),
        value => value.as_f64().unwrap_or_else(|| panic!("{value}")),
    }
}
fn total<'a>(values: impl IntoIterator<Item = &'a Value>) -> f64 {
    values.into_iter().map(number).sum()
}
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.06
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn demo_pages_agree_and_the_account_can_be_deleted() {
    // What the command said that it added.
    let output = fs::read_to_string(env::var("PARITY_DEMO_OUTPUT").unwrap()).unwrap();
    let added = output
        .lines()
        .filter(|line| line.starts_with("  "))
        .map(|line| line.trim().split_once(' ').unwrap())
        .map(|(n, area)| (area, n.parse().unwrap()))
        .collect::<HashMap<_, f64>>();
    assert_eq!(added.len(), 20, "{output}");

    let client = client();
    let server = start(&client, &database("auth", "AUTH_PARITY_DB_PASSWORD"), false).await;
    let login = || {
        client
            .post(format!("{URL}{LOGIN}"))
            .header("origin", ORIGIN)
            .json(&json!({"email":EMAIL,"password":PASSWORD}))
    };
    let browser = check(login(), 200).await;
    let cookie = browser
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .next_back();
    let cookie = cookie.unwrap().to_str().unwrap().split(';').next().unwrap();
    let get = async |path: &str| {
        let request = client.get(format!("{URL}{path}")).header("cookie", cookie);
        check(request, 200).await.json::<Value>().await.unwrap()
    };

    // The streak is as long as the days in it, which follow each other.
    let streak = get("/api/streak").await;
    let days = list(&streak["days"])
        .iter()
        .map(|day| day.as_str().unwrap().parse::<chrono::NaiveDate>().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(days.len(), 23);
    assert!(days.windows(2).all(|d| d[0].succ_opt() == Some(d[1])));
    for field in ["current", "longest", "total"] {
        assert_eq!(streak[field], days.len(), "{field}");
    }

    // The weekly goals count what each week's page shows, day by day.
    let goals = get("/api/weekly-goals").await["goals"].clone();
    let weeks = list(&goals["food"]["weeks"]);
    assert_eq!(weeks.len(), 12);
    let mut calories = HashMap::new();
    for (i, week) in weeks.iter().enumerate() {
        let monday = week["week"].as_str().unwrap();
        let page = get(&format!("/api/training-week?week={monday}")).await;
        let days = list(&page["days"]);
        assert_eq!(days.len(), 7);
        let count = |found: &dyn Fn(&Value) -> bool| days.iter().filter(|d| found(d)).count();
        let trained = |day: &Value| {
            !list(&day["cardio"]["activities"]).is_empty()
                || !list(&day["lifting"]["workouts"]).is_empty()
        };
        let done = total(days.iter().map(|day| &day["tasks"]["completed"]));
        assert_eq!(
            week["count"],
            count(&|day| day["nutrition"]["logged"] == true)
        );
        assert_eq!(goals["workouts"]["weeks"][i]["count"], count(&trained));
        assert_eq!(number(&goals["tasks"]["weeks"][i]["count"]), done);
        for goal in ["food", "workouts", "tasks"] {
            let week = &goals[goal]["weeks"][i];
            assert_eq!(week["week"], monday);
            let reached = number(&week["count"]) >= number(&week["target"]);
            assert!(reached || week["state"] != "hit", "{goal} {week}");
        }
        for day in days {
            let eaten = number(&day["nutrition"]["caloriesKcal"]);
            calories.insert(day["date"].as_str().unwrap().to_owned(), eaten);
        }
    }

    // A day's page adds up to its number on the week's page.
    let yesterday = days.last().unwrap().to_string();
    let day = get(&format!("/api/nutrition/day?date={yesterday}")).await;
    let eaten = total(list(&day["entries"]).iter().map(|e| &e["caloriesKcal"]));
    assert!(
        eaten > 1000.0 && close(eaten, calories[&yesterday]),
        "{eaten}"
    );
    let fluid = &day["fluid"];
    let water = total(list(&fluid["water"]).iter().map(|w| &w["volumeMl"]));
    assert!(close(water, number(&fluid["waterMl"])));
    assert!(close(
        water + number(&fluid["drinksMl"]),
        number(&fluid["totalMl"])
    ));

    // Films: the numbers of this year come from the diary and the episodes.
    let stats = get("/api/watching/stats").await;
    let diary = get("/api/watching/diary").await;
    let diary = list(&diary["logs"]);
    assert_eq!(diary.len() as f64, added["film diary entries"]);
    let year = stats["year"].to_string();
    let films = diary
        .iter()
        .filter(|log| log["watchedOn"].as_str().unwrap().starts_with(&year))
        .collect::<Vec<_>>();
    assert_eq!(stats["filmsWatched"], films.len());
    let ratings = total(films.iter().map(|log| &log["rating"]));
    if !films.is_empty() {
        let average = ratings / films.len() as f64;
        assert!(close(number(&stats["averageRating"]), average));
    }
    assert_eq!(
        total(stats["statusCounts"].as_object().unwrap().values()),
        added["films and shows"]
    );
    let shelf = get("/api/watching/entries").await;
    let shelf = list(&shelf["entries"]);
    assert_eq!(shelf.len() as f64, added["films and shows"]);
    let show = shelf.iter().find(|entry| entry["kind"] == "tv").unwrap();
    let watched = number(&show["progress"]["watched"]);
    assert_eq!(watched, added["episodes"]);
    assert_eq!(
        show["nextEpisode"]["episodeNumber"],
        (watched as i64) % 6 + 1
    );

    // Lists are as long as the command said.
    let workouts = get("/api/fitness/summary").await;
    assert_eq!(
        number(&workouts["pagination"]["totalCount"]),
        added["workouts and activities"]
    );
    let checks = get("/api/fitness/progress").await;
    assert_eq!(
        number(&checks["pagination"]["totalCount"]),
        added["body check-ins"]
    );
    let books = get("/api/reading/entries").await;
    assert_eq!(list(&books["entries"]).len() as f64, added["books"]);
    let recipes = get("/api/recipes").await;
    assert_eq!(list(&recipes["recipes"]).len() as f64, added["recipes"]);
    let friends = get("/api/social/friends").await;
    assert_eq!(number(&friends["total"]), added["friends"]);
    // A workout counts its sets and their volume without the warm-up.
    let lift = list(&workouts["items"])
        .iter()
        .find(|w| w["sport"] == "strength");
    let lift = lift.unwrap();
    let sets = get(&format!(
        "/api/fitness/workouts/{}",
        lift["id"].as_str().unwrap()
    ))
    .await;
    let work = list(&sets["sets"])
        .iter()
        .filter(|s| s["setType"] != "warmup");
    assert_eq!(number(&lift["setCount"]), work.clone().count() as f64);
    let volume = work
        .filter(|s| !s["weightKg"].is_null() && !s["reps"].is_null())
        .map(|s| number(&s["weightKg"]) * number(&s["reps"]));
    assert!(close(number(&lift["volume"]), volume.sum()));

    // Recovery and music show, and nothing claims to have been synced.
    let whoop = get("/api/health/whoop").await;
    assert_eq!(whoop["connected"], true);
    assert!(!list(&whoop["cycles"]).is_empty());
    let music = get("/api/integrations/spotify/data").await;
    assert!(!list(&music["plays"]).is_empty());
    let accounts = get("/api/integrations/accounts").await;
    let accounts = list(&accounts["accounts"]);
    assert_eq!(accounts.len(), 2);
    for account in accounts {
        assert!(["whoop", "spotify"].contains(&account["providerSlug"].as_str().unwrap()));
        assert_eq!(account["status"], "connected");
        assert_eq!(account["lastSyncedAt"], Value::Null);
        assert_eq!(account["lastError"], Value::Null);
    }

    let erase = client
        .post(format!("{URL}/api/account/delete"))
        .header("origin", ORIGIN)
        .header("cookie", cookie)
        .json(&json!({"confirmUsername":"demo_seed","password":PASSWORD}));
    let erased = check(erase, 200).await.json::<Value>().await.unwrap();
    assert_eq!(erased, json!({"deleted":true}));
    check(login(), 401).await;
    drop(server);
}
