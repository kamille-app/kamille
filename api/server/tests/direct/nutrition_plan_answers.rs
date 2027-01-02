//! Every answer about the plan that looks at the clock, whole: the plan, the expenditure and
//! the weekly check-in of the app, and the setup of the website without a day. Dates are
//! stored as a distance to today. What the website asks for a day that it names itself is
//! in `nutrition_answers.rs`.
use super::{
    super::{ORIGIN, database},
    Answers, Setup, URL,
};
use crate::direct_sharing::{Person, Way};
use chrono::{DateTime, Datelike, Days, NaiveDate, Utc};
use regex::{Captures, Regex};
use reqwest::{Method, RequestBuilder};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use std::{
    sync::{LazyLock, Mutex},
    time::Duration,
};

/// The day from which the answers count.
static TODAY: Mutex<NaiveDate> = Mutex::new(NaiveDate::MIN);
/// A time that is newer than the start of this test comes from the clock. Only the noon at
/// which the app stores a weight counts from today, as it can be still to come.
static STARTED: LazyLock<DateTime<Utc>> = LazyLock::new(Utc::now);
const WEEKDAYS: [&str; 7] = [
    "sunday",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
];

fn today() -> NaiveDate {
    *TODAY.lock().unwrap()
}

fn prepare(body: &mut Value) {
    static DAY: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b\d{4}-\d\d-\d\d(T\d\d:\d\d:\d\d\.\d{3}Z)?\b").unwrap());
    let today = today();
    match body {
        Value::String(text) => {
            *text = DAY
                .replace_all(text, |found: &Captures| {
                    if let Ok(at) = found[0].parse::<DateTime<Utc>>()
                        && at >= *STARTED
                        && !found[0].ends_with("T12:00:00.000Z")
                    {
                        return "<now>".into();
                    }
                    let (day, time) = found[0].split_at(10);
                    let day: NaiveDate = day.parse().unwrap();
                    format!("<today {:+}>{time}", (day - today).num_days())
                })
                .into_owned();
        }
        Value::Array(items) => items.iter_mut().for_each(prepare),
        Value::Object(fields) => named(fields, today),
        _ => {}
    }
}
/// The day of the week and the year of birth are numbers or words, and count from today too.
/// The text of an error names days that are no one's.
fn named(fields: &mut Map<String, Value>, today: NaiveDate) {
    for (name, value) in fields {
        let weekday = match (name.as_str(), &mut *value) {
            ("checkInWeekday", Value::String(word)) => WEEKDAYS.iter().position(|day| day == word),
            ("checkinDayOfWeek", Value::Number(day)) => day.as_u64().map(|day| day as usize),
            ("birthYear", Value::Number(year)) => {
                let years = year.as_i64().unwrap() - i64::from(today.year());
                *value = json!(format!("<this year {years:+}>"));
                continue;
            }
            ("points", Value::Array(days)) => {
                for day in days {
                    prepare(day);
                    *day = json!(day.to_string().replace('"', ""));
                }
                continue;
            }
            ("error" | "message", Value::String(_)) => continue,
            _ => None,
        };
        if let Some(day) = weekday {
            let ahead = (day + 7 - today.weekday().num_days_from_sunday() as usize) % 7;
            *value = json!(format!("<weekday of today {ahead:+}>"));
        } else {
            prepare(value);
        }
    }
}

/// The two zones of the fixture. In the second one it is tomorrow.
struct Zones {
    here: String,
    ahead: String,
}
impl Zones {
    /// Put the real value for a name such as `{today-3}` or `{ahead}`.
    fn fill(&self, text: &str) -> String {
        static NAME: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"\{(here|ahead|weekday|today(-\d+)?)\}").unwrap());
        let put = |found: &Captures| match &found[1] {
            // Both are only for addresses, where a plus would be a space.
            "here" => self.here.replace('+', "%2B"),
            "ahead" => self.ahead.replace('+', "%2B"),
            "weekday" => WEEKDAYS[today().weekday().num_days_from_sunday() as usize].into(),
            _ => {
                let back = found
                    .get(2)
                    .map_or(0, |days| days.as_str()[1..].parse().unwrap());
                (today() - Days::new(back)).to_string()
            }
        };
        NAME.replace_all(text, put).into_owned()
    }
}

/// One request of one person, under a name that is the same on every day. `key` is the last
/// digits of its `Idempotency-Key`.
struct Ask<'a, 'b> {
    answers: Answers<'a>,
    zones: &'b Zones,
}
impl Ask<'_, '_> {
    async fn get(&mut self, person: &Person<'_>, paths: &[&str]) {
        for path in paths {
            let filled = self.zones.fill(path);
            let request = person.get(Way::App, &filled);
            let name = format!("{} GET /api/v1/{path}", person.id);
            self.answers.add(name, request).await;
        }
    }
    async fn send(
        &mut self,
        person: &Person<'_>,
        method: Method,
        path: &str,
        key: u8,
        sent: Value,
    ) {
        let filled = self.zones.fill(&sent.to_string());
        let filled = serde_json::from_str(&filled).unwrap();
        let request = keyed(person, method.clone(), &self.zones.fill(path), key, filled);
        let mut sent = sent;
        prepare(&mut sent);
        let name = format!("{} {method} /api/v1/{path} {sent} (key {key})", person.id);
        self.answers.add(name, request).await;
    }
    async fn patch(&mut self, person: &Person<'_>, key: u8, sent: Value) {
        let path = "nutrition/plan?timeZone={here}";
        self.send(person, Method::PATCH, path, key, sent).await;
    }
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL fixture in api/parity/ci.sh"]
async fn answers_stay_the_same() {
    let _ = *STARTED;
    let setup = Setup::new().await;
    let client = &setup.client;
    let reader = database("reader", "READER_PARITY_DB_PASSWORD");
    let reader = PgPool::connect(&reader).await.unwrap();
    let zones = "SELECT here.zone,ahead.zone,(now() AT TIME ZONE here.zone)::date
        FROM (SELECT preferences->>'timezone' AS zone FROM user_preferences WHERE user_id='plan-coached') here,
             (SELECT preferences->>'timezone' AS zone FROM user_preferences WHERE user_id='plan-manual') ahead";
    let (here, ahead, day): (String, String, NaiveDate) =
        sqlx::query_as(zones).fetch_one(&reader).await.unwrap();
    *TODAY.lock().unwrap() = day;
    let zones = Zones { here, ahead };

    let coached = Person::sign_in(client, &setup.auth, "plan-coached", 1).await;
    let manual = Person::sign_in(client, &setup.auth, "plan-manual", 2).await;
    let none = Person::sign_in(client, &setup.auth, "plan-none", 3).await;
    let heights = Person::sign_in(client, &setup.auth, "plan-heights", 4).await;
    let holding = Person::sign_in(client, &setup.auth, "plan-holding", 5).await;
    let nowhere = Person::sign_in(client, &setup.auth, "plan-nowhere", 6).await;
    let zero = Person::sign_in(client, &setup.auth, "plan-zero", 7).await;
    let ties = Person::sign_in(client, &setup.auth, "plan-ties", 8).await;
    let early = Person::sign_in(client, &setup.auth, "plan-early", 9).await;
    let small = Person::sign_in(client, &setup.auth, "plan-small", 10).await;
    let people = [
        &coached, &manual, &none, &heights, &holding, &nowhere, &zero, &ties, &early, &small,
    ];
    let fixture = include_str!("nutrition_plan_answers.sql");
    // No time counts from a newest one here, as all count from today or from the clock.
    let answers = Answers::new(client, &people, DateTime::<Utc>::MIN_UTC, fixture, prepare);
    let mut ask = Ask {
        answers,
        zones: &zones,
    };

    for (method, path) in [
        (Method::GET, "nutrition/plan"),
        (Method::PATCH, "nutrition/plan"),
        (Method::GET, "nutrition/expenditure"),
        (
            Method::POST,
            "nutrition/check-ins/71670000-0000-4000-8000-000000000001/decision",
        ),
    ] {
        let request = client.request(method.clone(), format!("{URL}/api/v1/{path}"));
        let request = request.header("origin", ORIGIN).json(&json!({}));
        let name = format!("nobody {method} /api/v1/{path}");
        ask.answers.add(name, request).await;
    }

    // A check-in that is due, where too little was logged for other targets, and then one
    // with enough.
    ask.get(&holding, &["nutrition/plan"]).await;
    ask.get(
        &coached,
        &[
            "nutrition/plan",
            "nutrition/expenditure",
            "nutrition/expenditure?from={today-3}",
            "nutrition/expenditure?from={today-3}&timeZone={ahead}",
            "nutrition/expenditure?from=soon",
            "nutrition/expenditure?timeZone=Example/Nowhere",
            "nutrition/statistics?interval=day&from={today-6}",
            "nutrition/statistics?interval=day&from={today-6}&timeZone={ahead}",
        ],
    )
    .await;
    // The website has the same numbers.
    let path = "nutrition/strategy?today={today}";
    for person in [&holding, &coached] {
        let request = person.get(Way::Web, &zones.fill(path));
        let name = format!("{} GET /api/{path}", person.id);
        ask.answers.add(name, request).await;
    }
    ask.get(&coached, &["nutrition/plan"]).await;
    ask.patch(&coached, 9, json!({"currentWeightKg":80.9}))
        .await;

    // With this weight the check-in cannot be saved (see the fixture). The weight is, and
    // the answer says so. Sent again, it is not saved twice.
    let weight = json!({"currentWeightKg":66.6});
    ask.patch(&holding, 1, weight.clone()).await;
    ask.patch(&holding, 1, weight).await;
    let saved = holding.get(Way::Web, "nutrition/profile");
    let name = "plan-holding GET /api/nutrition/profile".into();
    ask.answers.add(name, saved).await;

    // The new weight changed what is proposed.
    let request = coached.get(Way::Web, &zones.fill(path));
    let plan: Value = request.send().await.unwrap().json().await.unwrap();
    let (check, new) = (&plan["checkIn"], &plan["checkIn"]["proposedTargets"]);
    let path = format!(
        "nutrition/check-ins/{}/decision",
        check["id"].as_str().unwrap()
    );
    let accept = json!({"decision":"accepted","date":"{today}","proposedTargets":{"caloriesKcal":new["caloriesKcal"],
        "proteinGrams":new["proteinG"],"carbsGrams":new["carbsG"],"fatGrams":new["fatG"],"fiberGrams":new["fiberG"]}});
    let mut older = accept.clone();
    let shown = older["proposedTargets"]["caloriesKcal"].as_i64().unwrap();
    older["proposedTargets"]["caloriesKcal"] = json!(shown + 1);
    let mut yesterday = accept.clone();
    yesterday["date"] = json!("{today-1}");
    let mut unsure = accept.clone();
    unsure["decision"] = json!("maybe");
    for (person, key, sent) in [
        (&manual, 1, &accept),
        (&none, 1, &accept),
        (&coached, 1, &unsure),
        (&coached, 2, &older),
        (&coached, 3, &yesterday),
        (&coached, 4, &accept),
        (&coached, 4, &accept),
        (&coached, 4, &older),
        (&coached, 5, &accept),
    ] {
        // The id is a new one, so the name of the request can not have it.
        let filled = zones.fill(&sent.to_string());
        let filled = serde_json::from_str(&filled).unwrap();
        let request = keyed(person, Method::POST, &path, key, filled);
        let name = format!(
            "{} POST /api/v1/nutrition/check-ins/due/decision {sent} (key {key})",
            person.id
        );
        ask.answers.add(name, request).await;
    }
    ask.get(
        &coached,
        &[
            "nutrition/plan",
            "nutrition/plan?timeZone=Example/Nowhere",
            "nutrition/check-ins",
        ],
    )
    .await;

    // A plan that started today. In the zone of the account today is already over.
    ask.get(
        &manual,
        &[
            "nutrition/plan?timeZone={here}",
            "nutrition/plan",
            "nutrition/expenditure?timeZone={here}&from={today-2}",
        ],
    )
    .await;
    // So on the website too, where today's food already counts.
    let path = "nutrition/strategy?today={today}";
    let request = manual.get(Way::Web, &zones.fill(path));
    let name = format!("plan-manual GET /api/{path}");
    ask.answers.add(name, request).await;
    // When each of these goals would be reached, or why no day is foreseen.
    let goal = |kind: &str, rate: f64, target: Value| json!({"goal":{"type":kind,"ratePercentPerWeek":rate,"targetWeightKg":target}});
    for (key, sent) in [
        (10, goal("maintain", 0., Value::Null)),
        (11, goal("lose", 0.5, Value::Null)),
        (12, goal("lose", 0.5, json!(90))),
        (13, goal("gain", 0.25, json!(70))),
        (14, goal("lose", 0.01, json!(40))),
        (15, goal("lose", 0.5, json!(57.126))),
    ] {
        ask.patch(&manual, key, sent).await;
    }
    let mut steep = goal("lose", 1., json!(45));
    steep["program"] = json!({"mode":"coached","proteinLevel":"extra_high","macroSplit":"keto"});
    ask.patch(&manual, 16, steep.clone()).await;
    ask.patch(&manual, 16, steep).await;
    ask.patch(&manual, 16, goal("maintain", 0., Value::Null))
        .await;
    ask.patch(&manual, 17, json!({"currentWeightKg":59.005}))
        .await;
    let year = today().year();
    let profile = json!({"sex":"female","birthYear":year-30,"heightCm":165,"activityLevel":"very_active",
        "startingExpenditureKcal":null,"minimumDayKcal":700,"checkInWeekday":"{weekday}","dayStartHour":5,"dayEndHour":20});
    ask.patch(&manual, 18, json!({"profile":profile})).await;
    let targets = json!({"caloriesKcal":2200,"proteinGrams":120,"carbsGrams":250,"fatGrams":75});
    let by_hand =
        json!({"mode":"manual","proteinLevel":"low","macroSplit":"low_fat","targets":targets});
    ask.patch(&manual, 19, json!({"program":by_hand})).await;
    for (key, sent) in [
        (20, json!({})),
        (21, json!({"currentWeightKg":19})),
        (22, json!({"program":{"mode":"automatic"}})),
        (23, json!({"profile":{"sex":"female"}})),
    ] {
        ask.patch(&manual, key, sent).await;
    }

    // No plan yet. The first setup needs every part of it, and a weight.
    ask.get(&none, &["nutrition/plan", "nutrition/expenditure"])
        .await;
    ask.patch(&none, 30, goal("maintain", 0., Value::Null))
        .await;
    let mut first = goal("gain", 0.4, json!(80.5));
    first["profile"] = json!({"sex":"male","birthYear":year-22,"heightCm":172.5,"activityLevel":"moderate","checkInWeekday":"{weekday}"});
    first["program"] = json!({"mode":"coached","proteinLevel":"moderate","macroSplit":"low_carb"});
    ask.patch(&none, 31, first.clone()).await;
    first["currentWeightKg"] = json!(68.4);
    ask.patch(&none, 32, first).await;
    ask.get(&none, &["nutrition/plan", "nutrition/expenditure"])
        .await;

    ask.get(&heights, &["nutrition/plan"]).await;
    // A zone that nobody knows, and then a goal that no plan has. The phone names a real
    // zone, and the change is saved.
    for person in [&nowhere, &zero] {
        let path = "nutrition/strategy?today={today}";
        let request = person.get(Way::Web, &zones.fill(path));
        let name = format!("{} GET /api/{path}", person.id);
        ask.answers.add(name, request).await;
        let paths = [
            "nutrition/plan",
            "nutrition/plan?timeZone={here}",
            "nutrition/expenditure?timeZone={here}&from={today-1}",
        ];
        ask.get(person, &paths).await;
        let weight = json!({"currentWeightKg":70.5});
        ask.patch(person, 1, weight.clone()).await;
        ask.patch(person, 1, weight.clone()).await;
        let path = "nutrition/plan";
        ask.send(person, Method::PATCH, path, 2, weight).await;
        let path = "nutrition/statistics?interval=day&from={today}&to={today}";
        ask.get(person, &[path]).await;
        let saved = person.get(Way::Web, "nutrition/profile");
        let name = format!("{} GET /api/nutrition/profile", person.id);
        ask.answers.add(name, saved).await;
    }
    // Two goals and two weights of one moment.
    let paths = ["nutrition/plan", "nutrition/expenditure?from={today-9}"];
    ask.get(&ties, &paths).await;
    let path = "nutrition/strategy?today={today}";
    let request = ties.get(Way::Web, &zones.fill(path));
    let name = format!("plan-ties GET /api/{path}");
    ask.answers.add(name, request).await;
    // A weigh-in from before 1900, and one that is too low for the height and the age. Each
    // stays in the list of measurements.
    for person in [&early, &small] {
        let path = "nutrition/strategy?today={today}";
        let request = person.get(Way::Web, &zones.fill(path));
        let name = format!("{} GET /api/{path}", person.id);
        ask.answers.add(name, request).await;
        let path = "nutrition/strategy?today={today}&range=all";
        let request = person.get(Way::Web, &zones.fill(path));
        let name = format!("{} GET /api/{path}", person.id);
        ask.answers.add(name, request).await;
        let paths = ["nutrition/plan", "nutrition/expenditure?from={today-9}"];
        ask.get(person, &paths).await;
        let weight = json!({"currentWeightKg":40});
        ask.patch(person, 1, weight.clone()).await;
        ask.patch(person, 1, weight).await;
        ask.get(person, &["nutrition/plan"]).await;
        let list = person.get(Way::Web, "fitness/progress");
        let name = format!("{} GET /api/fitness/progress", person.id);
        ask.answers.add(name, list).await;
    }
    // The website names no day here, and then it is the one of UTC. So that day must not end
    // before the answer.
    let left = 86_400 - Utc::now().timestamp() % 86_400;
    if left < 10 {
        tokio::time::sleep(Duration::from_secs(left as u64 + 1)).await;
    }
    *TODAY.lock().unwrap() = Utc::now().date_naive();
    let setup = json!({"sex":"female","birthYear":today().year()-50,"heightCm":181,"activityLevel":"light","currentWeightKg":74,
        "checkinDayOfWeek":today().weekday().num_days_from_sunday(),
        "goal":{"goalType":"maintain"},"program":{"mode":"coached","proteinLevel":"high","macroSplit":"balanced"}});
    let request = heights.send(Way::Web, Method::PUT, "nutrition/profile", setup.clone());
    let mut named = setup;
    prepare(&mut named);
    let name = format!("plan-heights PUT /api/nutrition/profile {named}");
    ask.answers.add(name, request).await;
    let stored = include_str!("nutrition_plan_answers.json");
    ask.answers.compare("nutrition_plan", stored);
}

/// `Person::send` makes up a key, and a repeated request needs the same one.
fn keyed(person: &Person<'_>, method: Method, path: &str, key: u8, sent: Value) -> RequestBuilder {
    let request = person.send(Way::App, method, path, sent);
    let mut request = request.build().unwrap();
    let key = format!("91670000-0000-4000-8000-0000000000{key:02}");
    let key = key.parse().unwrap();
    request.headers_mut().insert("idempotency-key", key);
    RequestBuilder::from_parts(person.client.clone(), request)
}
