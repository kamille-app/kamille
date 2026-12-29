use chrono::{DateTime, Datelike, Days, NaiveDate, SecondsFormat, Utc};
use serde_json::{Value, json};
use std::collections::BTreeMap;
pub fn items(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn day(v: &Value) -> Option<NaiveDate> {
    let d = v.as_str()?.get(..10)?.parse::<NaiveDate>().ok()?;
    (d.year() >= 100).then_some(d)
}
pub fn monday(d: NaiveDate) -> NaiveDate {
    let middle = d + Days::new(3);
    middle - Days::new(middle.weekday().num_days_from_monday() as u64)
}
fn rounded(v: &Value) -> i64 {
    (v.as_f64().unwrap_or_default() + 0.5).floor() as i64
}
fn count(v: &Value) -> i64 {
    rounded(v).max(0)
}
fn codes(v: &Value) -> Vec<i64> {
    items(v).iter().filter_map(Value::as_i64).collect()
}
fn timestamp(v: &Value) -> Option<String> {
    let s = v.as_str()?;
    let time = DateTime::parse_from_rfc3339(s)
        .or_else(|_| {
            DateTime::parse_from_str(s.get(4..).unwrap_or_default(), "%d %b %Y %H:%M:%S %z")
        })
        .ok()?;
    Some(
        time.with_timezone(&Utc)
            .to_rfc3339_opts(SecondsFormat::Millis, true),
    )
}
fn periods(input: &Value, weekly: bool) -> Vec<Value> {
    let mut list: Vec<Value> = items(input)
        .iter()
        .filter_map(|row| {
            let by_project: Vec<_> = items(&row["items"])
                .iter()
                .filter_map(|p| {
                    let id = match &p["id"] {
                        Value::String(s) if !s.is_empty() => s.to_owned(),
                        Value::Number(n) => n.to_string(),
                        _ => return None,
                    };
                    let n = count(&p["completed"]);
                    (n > 0).then(|| json!({"remoteProjectId":id,"completed":n}))
                })
                .collect();
            let mut result =
                json!({"completed":count(&row["total_completed"]),"byProject":by_project});
            if weekly {
                result["from"] = json!(day(&row["from"])?);
                result["to"] = json!(day(&row["to"])?);
            } else {
                result["date"] = json!(day(&row["date"])?);
            }
            Some(result)
        })
        .collect();
    let key = if weekly { "from" } else { "date" };
    list.sort_by(|a, b| a[key].as_str().cmp(&b[key].as_str()));
    list
}

pub fn parse(row: &Value) -> Option<Value> {
    row["karma"].as_f64()?;
    let goals = &row["goals"];
    let mut off = codes(&goals["ignore_days"]);
    off.retain(|d| (1..=7).contains(d));
    off.sort_unstable();
    let flag = |key: &str| goals[key] == true || goals[key] == 1;
    let streak = |key: &str| {
        let v = &goals[key];
        json!({"count":count(&v["count"]),"start":day(&v["start"]),"end":day(&v["end"])})
    };
    let mut graph: Vec<_> = items(&row["karma_graph_data"])
        .iter()
        .filter_map(|v| {
            v["karma_avg"].as_f64()?;
            Some(json!({"date":day(&v["date"])?,"karma":rounded(&v["karma_avg"])}))
        })
        .collect();
    graph.sort_by(|a, b| a["date"].as_str().cmp(&b["date"].as_str()));
    let mut updates:Vec<_>=items(&row["karma_update_reasons"]).iter().filter(|v|v.is_object()).map(|v|json!({
        "at":timestamp(&v["time"]),"newKarma":rounded(&v["new_karma"]),
        "gained":count(&v["positive_karma"]),"lost":rounded(&v["negative_karma"]).unsigned_abs(),
        "gainReasons":codes(&v["positive_karma_reasons"]),"lossReasons":codes(&v["negative_karma_reasons"])
    })).collect();
    updates.sort_by(|a, b| b["at"].as_str().cmp(&a["at"].as_str()));
    Some(
        json!({"karma":rounded(&row["karma"]),"karmaGraph":graph,"karmaUpdates":updates,
        "karmaTrend":row["karma_trend"].as_str().filter(|s|matches!(*s,"up"|"down")).unwrap_or("none"),
        "karmaLastUpdate":rounded(&row["karma_last_update"]),"completedCount":count(&row["completed_count"]),
        "days":periods(&row["days_items"],false),"weeks":periods(&row["week_items"],true),
        "goals":{"dailyGoal":count(&goals["daily_goal"]),"weeklyGoal":count(&goals["weekly_goal"]),
            "daysOff":off,"vacationMode":flag("vacation_mode"),"karmaDisabled":flag("karma_disabled"),
            "currentDailyStreak":streak("current_daily_streak"),"lastDailyStreak":streak("last_daily_streak"),"maxDailyStreak":streak("max_daily_streak"),
            "currentWeeklyStreak":streak("current_weekly_streak"),"lastWeeklyStreak":streak("last_weekly_streak"),"maxWeeklyStreak":streak("max_weekly_streak")
        }}),
    )
}

pub fn merge(before: &Value, stats: &Value) -> Value {
    let mut weeks: BTreeMap<_, _> = items(&before["weeks"])
        .iter()
        .filter_map(|w| Some((day(&w["week"])?, w.clone())))
        .collect();
    let current = &stats["goals"]["weeklyGoal"];
    let rows = items(&stats["weeks"]);
    for (i, w) in rows.iter().enumerate() {
        let Some(date) = day(&w["from"]).map(monday) else {
            continue;
        };
        let goal = if i + 1 == rows.len() {
            current
        } else {
            weeks.get(&date).map(|old| &old["goal"]).unwrap_or(current)
        };
        weeks.insert(
            date,
            json!({"week":date,"goal":goal,"completed":w["completed"]}),
        );
    }
    let skip = weeks.len().saturating_sub(160);
    json!({"weeks":weeks.into_values().skip(skip).collect::<Vec<_>>(),"filled":before["filled"]==true})
}

pub fn reached(stats: &Value, week: NaiveDate) -> bool {
    ["currentWeeklyStreak", "lastWeeklyStreak", "maxWeeklyStreak"]
        .into_iter()
        .any(|key| {
            let s = &stats["goals"][key];
            count(&s["count"]) > 0
                && day(&s["start"]).is_some_and(|d| monday(d) <= week)
                && day(&s["end"]).is_some_and(|d| monday(d - Days::new(6)) >= week)
        })
}
