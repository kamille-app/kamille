use super::*;
use kamille_platform::outside;

/// Read the older weeks from Todoist in the background. `false` if that has failed lately.
pub(in crate::public::week) fn start(
    reader: PgPool,
    writer: PgPool,
    user: String,
    zone: String,
    stats: Value,
) -> bool {
    static FILLS: OnceLock<Mutex<HashMap<String, Option<Instant>>>> = OnceLock::new();
    let fills = FILLS.get_or_init(Mutex::default);
    let Ok(mut state) = fills.lock() else {
        return false;
    };
    state.retain(|_, at| at.is_none_or(|t| t.elapsed() < Duration::from_secs(600)));
    if let Some(entry) = state.get(&user) {
        return entry.is_none();
    }
    if state.len() >= 1000 {
        return false;
    }
    state.insert(user.clone(), None);
    tokio::spawn(async move {
        let result = fill(&reader, &writer, &user, &zone, &stats).await;
        if let Ok(mut state) = fills.lock() {
            if result.is_ok() {
                state.remove(&user);
            } else {
                state.insert(user, Some(Instant::now()));
            }
        }
    });
    true
}

async fn fill(
    reader: &PgPool,
    writer: &PgPool,
    user: &str,
    zone: &str,
    saved: &Value,
) -> Result<(), Error> {
    let mut token = Token::load(writer, user, None).await?;
    let weeks = items(&saved["weekLog"]["weeks"]);
    let parse = |v: &Value| {
        v.as_str()
            .and_then(|s| s.parse::<NaiveDate>().ok())
            .ok_or(Error::Unreachable)
    };
    let oldest = parse(&weeks[0]["week"])?;
    let mut from = parse(&weeks[weeks.len() - 1]["week"])? - Days::new(77);
    let first = items(&saved["weeks"])
        .last()
        .and_then(|w| parse(&w["from"]).ok())
        .unwrap_or(oldest);
    if let Some(days) = token.activity_days {
        let today = sqlx::query_scalar::<_, NaiveDate>("SELECT (now() AT TIME ZONE $1)::date")
            .bind(zone)
            .persistent(*PREPARE)
            .fetch_one(reader)
            .await?;
        while from < today - Days::new((days - 1) as u64) {
            from = from + Days::new(7);
        }
    }
    let mut counts: BTreeMap<NaiveDate, i64> = BTreeMap::new();
    if from < oldest {
        let mut qs = vec![
            ("limit", "100".to_string()),
            (
                "object_event_types",
                r#"["item:completed","item:uncompleted"]"#.to_string(),
            ),
            ("date_from", (from - Days::new(4)).to_string()),
            ("date_to", (oldest + Days::new(4)).to_string()),
        ];
        let mut last = None;
        for n in 0..30 {
            let page = token
                .request(writer, user, |c| {
                    c.get(outside::service(
                        "https://api.todoist.com/api/v1/activities",
                    ))
                    .query(&qs)
                })
                .await?;
            let events = page["results"].as_array().ok_or(Error::Unreachable)?;
            let mut stamps = Vec::new();
            let mut signs = Vec::new();
            for event in events {
                if event["object_type"] != "item" || event["object_id"].is_null() {
                    continue;
                }
                let Some(at) = event["event_date"]
                    .as_str()
                    .and_then(|s| s.parse::<chrono::DateTime<chrono::Utc>>().ok())
                else {
                    continue;
                };
                let sign = match event["event_type"].as_str() {
                    Some("completed") => 1,
                    Some("uncompleted") => -1,
                    _ => continue,
                };
                stamps.push(at);
                signs.push(sign);
            }
            let days = sqlx::query_scalar::<_, NaiveDate>(
                "SELECT (t AT TIME ZONE $1)::date FROM unnest($2::timestamptz[]) t",
            )
            .bind(zone)
            .bind(stamps)
            .persistent(*PREPARE)
            .fetch_all(reader)
            .await?;
            for (day, sign) in days.into_iter().zip(signs) {
                last = Some(day);
                let offset = (day - first).num_days().div_euclid(7);
                let Some(boundary) = first.checked_add_signed(chrono::TimeDelta::weeks(offset))
                else {
                    continue;
                };
                *counts.entry(stats::monday(boundary)).or_default() += sign;
            }
            let Some(next) = page["next_cursor"].as_str().filter(|s| !s.is_empty()) else {
                break;
            };
            qs.truncate(4);
            qs.push(("cursor", next.to_owned()));
            if n == 29
                && let Some(day) = last
            {
                while from <= day + Days::new(4) {
                    from = from + Days::new(7);
                }
            }
        }
    }
    stats::save(writer,user,token.id,|prior|{
        let mut log=stats::merge(&prior["weekLog"],prior);
        let mut older=Vec::new();
        let mut day=from;
        while day<oldest{
            older.push(json!({"week":day,"goal":prior["goals"]["weeklyGoal"],"completed":counts.get(&day).copied().unwrap_or(0).max(0)}));
            day=day+Days::new(7);
        }
        older.extend_from_slice(items(&log["weeks"]));
        log["weeks"]=Value::Array(older);
        log["filled"]=json!(true);
        json!({"weekLog":stats::merge(&log,&Value::Null)})
    }).await?;
    Ok(())
}
