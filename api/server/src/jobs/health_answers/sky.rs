//! The weather. What the job does with an answer that its service does not give, such as
//! one for a place where nobody lives now, is asked of the database directly.
use super::*;

pub(super) const GROUP: Group = Group {
    name: "weather",
    stored: include_str!("weather.txt"),
    service: None,
    tables: &["weather_days", "weather_locations"],
    scenarios: SCENARIOS,
};

/// Answers in the form that `kamille_health::forecast` gives.
pub(super) async fn store(db: &PgPool) -> Result<Value, ()> {
    let now = Utc::now();
    let noon = 12 * 3600 - i64::from(now.num_seconds_from_midnight());
    let (_, hours) = zone(now);
    let mut done = vec![];
    for (lat, lon, offset, from, high) in [
        // It is noon of today there, so only yesterday is over.
        (604, 1, noon, -1, 1.5),
        // A day that is over keeps its reading, and the others get a new one.
        (604, 1, noon, -1, 2.5),
        (FAR, -1, hours * 3600, -1, 1.5),
        // Nobody lives here now, and the last one does not begin with yesterday.
        (1, 1, 0, -1, 1.5),
        (604, 1, 0, -3, 1.5),
    ] {
        let day = |n| now.date_naive() + Duration::days(n);
        let days: Vec<Value> = (from..from + 3)
            .map(|n| json!({"day":day(n),"high":high,"low":-1,"mm":null,"code":n + 1}))
            .collect();
        let answer = json!({"start":day(from),"end":day(from + 7),"lat":lat,"lon":lon,"at":now.naive_utc(),"offset":offset,"days":days});
        let stored =
            kamille_platform::database::command("SELECT public.kamille_worker_weather_store($1)");
        done.push(stored.bind(answer).execute(db).await.is_ok());
    }
    Ok(json!(done))
}

/// The latitude of a place whose day is not that of UTC. Which of its days are over
/// depends on the hour of the run, so a line says whether that is right.
const FAR: i64 = -338;
pub(super) fn far(row: &mut Map<String, Value>, times: &Times) {
    if row.get("latitude_tenths") == Some(&json!(FAR))
        && let Some(over) = row.remove("final")
    {
        let day: NaiveDate = row["date"].as_str().unwrap().parse().unwrap();
        row.insert("right".into(), json!(over == json!(day < times.local)));
    }
}

/// Two people live in one place, where one of them moved to. Another place has its final
/// reading of yesterday, and one has a forecast that is old.
const PLACES: &str = "INSERT INTO \"user\"(id,name,email,created_at,updated_at)
      SELECT id,id,id||'@example.test',now(),now() FROM unnest(ARRAY['twin','third','fourth']) id;
    INSERT INTO weather_locations(user_id,effective_from,name,latitude_tenths,longitude_tenths,created_at,updated_at) VALUES
      ('me',current_date-90,'Before',1,1,current_date-90,current_date-90),
      ('me',current_date-30,'Hill',604,1,current_date-30,current_date-30),
      ('twin',current_date-60,'Another name',604,1,current_date-60,current_date-60),
      ('third',current_date-60,'South',-338,-1,current_date-60,current_date-60),
      ('fourth',current_date-60,'East',0,0,current_date-60,current_date-60);
    INSERT INTO weather_days(latitude_tenths,longitude_tenths,date,temperature_max_c,temperature_min_c,weather_code,final,fetched_at)
      SELECT x,y,(now() AT TIME ZONE 'UTC'+y*interval '24 seconds')::date-1,1,0,3,final,(now() AT TIME ZONE 'UTC')-age
      FROM (VALUES(-338,-1,true,interval '2 days'),(0,0,false,interval '2 hours'),(1,1,false,interval '2 days')) v(x,y,final,age)";
/// The readings are due again only after an hour.
const NEW: &str = "UPDATE weather_days SET fetched_at=(now() AT TIME ZONE 'UTC')-interval '30 minutes' WHERE NOT final AND date=current_date-1";

/// Another hour has passed.
const OLD: &str = "UPDATE weather_days SET fetched_at=(now() AT TIME ZONE 'UTC')-interval '2 hours' WHERE NOT final AND date=current_date-1";

/// It is noon of today in every place, and a day more on both ends than was asked for. The
/// numbers show the place. On the equator nobody measured how warm yesterday was.
fn forecast(ask: &Ask) -> Value {
    let number = |name| ask.query(name).parse::<f64>().unwrap();
    let (lat, lon) = (number("latitude"), number("longitude"));
    let day = |name| ask.query(name).parse::<NaiveDate>().unwrap();
    let days = (day("start_date") - Days::new(1)).iter_days();
    let days: Vec<_> = days
        .take_while(|d| *d <= day("end_date") + Days::new(1))
        .collect();
    let each =
        |value: &dyn Fn(usize) -> Value| -> Vec<Value> { (0..days.len()).map(value).collect() };
    let warm = |n| (n != 1 || lat != 0.).then_some(lat + n as f64);
    json!({
        "latitude": 1, "longitude": 2,
        "utc_offset_seconds": 12 * 3600 - i64::from(Utc::now().num_seconds_from_midnight()),
        "daily": {
            "time": days,
            "weather_code": each(&|n| json!(n as f64 + 0.4)),
            "temperature_2m_max": each(&|n| json!(warm(n))),
            "temperature_2m_min": each(&|n| json!(lon - n as f64)),
            "precipitation_sum": each(&|n| json!(n as f64 / 4.)),
        },
    })
}
/// The place on the equator comes first.
fn first(ask: &Ask) -> bool {
    ask.query("latitude") == "0.0"
}

const SCENARIOS: &[Scenario] = &[
    Scenario {
        name: "nobody has a place",
        setup: "",
        jobs: &[(Job::Weather, "")],
        answer: |_| None,
    },
    Scenario {
        name: "places whose reading is due, and others",
        setup: PLACES,
        jobs: &[(Job::Weather, ""), (Job::Weather, NEW), (Job::Weather, OLD)],
        answer: |ask| Some(Data(forecast(ask))),
    },
    Scenario {
        name: "the service refuses, or its answer makes no sense",
        setup: PLACES,
        jobs: &[(Job::Weather, ""), (Job::Weather, NEW)],
        answer: |ask| Some(if first(ask) { Broken } else { Status(429) }),
    },
    Scenario {
        name: "no day in the answer, and one that leads somewhere else",
        setup: PLACES,
        jobs: &[(Job::Weather, "")],
        answer: |ask| {
            Some(if first(ask) {
                Data(json!({"daily":{"time":[ask.day(30)],"temperature_2m_max":[1]}}))
            } else {
                Moved("https://elsewhere.example.test/")
            })
        },
    },
    Scenario {
        name: "a slow answer, and then the next place",
        setup: PLACES,
        jobs: &[(Job::Weather, "")],
        answer: |ask| {
            Some(if first(ask) {
                Late(forecast(ask))
            } else {
                Data(forecast(ask))
            })
        },
    },
    Scenario {
        name: "answers of the service",
        setup: PLACES,
        jobs: &[(Job::WeatherStore, "")],
        answer: |_| None,
    },
];
