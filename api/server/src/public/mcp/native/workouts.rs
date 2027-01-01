use super::*;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, NaiveDate, NaiveDateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

pub(super) fn handles(name: &str) -> bool {
    matches!(
        name,
        "get_feed" | "list_workouts" | "get_workout" | "fitness_summary" | "log_activity"
    )
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    s: Option<String>,
    c: String,
    i: String,
}
impl Cursor {
    fn encode(&self) -> String {
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(self).unwrap())
    }
    fn parse(raw: &str) -> Option<Self> {
        let v: Self = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(raw).ok()?).ok()?;
        crate::feed_page::Position::canonical(v.s.clone(), v.c.clone(), &v.i)?;
        (v.encode() == raw).then_some(v)
    }
}

fn canonical(s: &str) -> Option<String> {
    if let Ok(t) = DateTime::parse_from_rfc3339(s) {
        return Some(
            t.with_timezone(&Utc)
                .to_rfc3339_opts(SecondsFormat::Millis, true),
        );
    }
    let dt = match s.len() {
        10 => s.parse::<NaiveDate>().ok()?.and_hms_opt(0, 0, 0)?,
        16 => NaiveDateTime::parse_from_str(s, "%FT%H:%M").ok()?,
        _ => NaiveDateTime::parse_from_str(s, "%FT%H:%M:%S%.f").ok()?,
    };
    Some(dt.format("%FT%T%.3f").to_string())
}

// Preserve existing JS receipts, including order and explicit default visibility.
fn receipt(args: &mut Value) -> Result<(), Value> {
    for key in ["startTime", "endTime"] {
        if let Some(s) = args[key].as_str() {
            args[key] = json!(canonical(s).ok_or_else(|| refused("Send an ISO date and time."))?);
        }
    }
    match args["visibility"].as_str() {
        None => args["visibility"] = json!("private"),
        Some("friends") => args["visibility"] = json!("followers"),
        _ => {}
    }
    let mut values: Vec<_> = args
        .as_object()
        .unwrap()
        .iter()
        .filter(|(k, _)| k.as_str() != "clientRequestId")
        .collect();
    values.sort_by_key(|(k, _)| *k);
    args["hash"] = json!(hex::encode(Sha256::digest(
        serde_json::to_vec(&values).unwrap()
    )));
    Ok(())
}

pub(super) fn units(n: &Value, imperial: bool, weight: bool) -> Value {
    let Some(n) = n.as_f64() else {
        return Value::Null;
    };
    let (scale, unit) = match (weight, imperial) {
        (true, true) => (2.20462262185, "lbs"),
        (true, false) => (1., "kg"),
        (false, true) => (1. / 1609.344, "mi"),
        (false, false) => (0.001, "km"),
    };
    json!(format!("{:.1} {unit}", n * scale))
}

fn displays(v: &mut Value, profile: &Value, summary: bool) {
    let weight = profile["weightUnit"] == "lbs";
    v["distance"] = units(&v["distanceM"], profile["distanceUnit"] == "mi", false);
    v["duration"] = match v["durationSec"].as_i64() {
        None => json!("-"),
        Some(t) if t >= 3600 => json!(format!("{}h {}m", t / 3600, t / 60 % 60)),
        Some(t) => json!(format!("{}m", t.max(0) / 60)),
    };
    if v.get("weightKg").is_some() {
        v["weight"] = units(&v["weightKg"], weight, true);
    } else {
        v["volume"] = if summary || v["volumeKg"].as_f64().is_some_and(|x| x > 0.) {
            units(&v["volumeKg"], weight, true)
        } else {
            Value::Null
        };
    }
    if let Some(Value::Array(sets)) = v.as_object_mut().unwrap().remove("sets") {
        let mut groups: Vec<Value> = vec![];
        let mut index = HashMap::new();
        v["setCount"] = json!(sets.len());
        for mut set in sets {
            let i = *index
                .entry(set["exercise"].as_str().unwrap_or_default().to_owned())
                .or_insert_with(|| {
                    groups.push(json!({"exercise":set["exercise"],"sets":[]}));
                    groups.len() - 1
                });
            let group = groups[i]["sets"].as_array_mut().unwrap();
            set["setNumber"] = json!(group.len() + 1);
            displays(&mut set, profile, false);
            group.push(set);
        }
        v["exercises"] = json!(groups);
    }
}

pub(super) async fn run(
    db: &PgPool,
    hash: &str,
    account: &Account,
    name: &str,
    mut args: Value,
) -> Result<Value, Value> {
    if let Some(raw) = args["cursor"].as_str() {
        let cursor = Cursor::parse(raw)
            .ok_or_else(|| refused("Invalid feed cursor. Restart from the first page."))?;
        args["i"] = json!(cursor.i);
        args["c"] = json!(cursor.c);
        args["s"] = json!(cursor.s);
    }
    if name == "log_activity" {
        receipt(&mut args)?
    }
    for k in ["from", "to"] {
        if let Some(raw) = args[k].as_str()
            && (raw.len() == 10 && raw.parse::<NaiveDate>().is_err())
        {
            return Err(refused("Invalid date."));
        }
    }
    let mut data =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_connector_workouts($1,$2,$3)")
            .bind(hash)
            .bind(name)
            .bind(args)
            .persistent(*crate::database::PREPARE)
            .fetch_one(db)
            .await
            .map_err(|e| {
                let state = state(&e);
                // `log_activity` has a `clientRequestId`.
                if state.as_deref() == Some(BUSY) {
                    return Repeat::Safe.tool();
                }
                refused(match state.as_deref() {
                    Some("K0011") => "No time zone is saved. Send dates with times and offsets.",
                    Some("K0012") => "The local time does not exist. Check the clock change.",
                    _ => "Could not process the workout. Check the fields, dates and times.",
                })
            })?;
    if let Some(err) = data["error"].as_str() {
        return Err(reported(err));
    }
    let zone = data["timeZone"].as_str().unwrap_or("UTC").to_owned();
    let mut rows = data["rows"].take();
    localize(db, &zone, &mut rows).await;
    let mut result = json!({"timeZone":zone});
    let mut msg = if name == "fitness_summary" {
        displays(&mut rows, &account.profile, true);
        rows["weightUnit"] = account.profile["weightUnit"].clone();
        rows["distanceUnit"] = account.profile["distanceUnit"].clone();
        rows["timeZone"] = json!(zone);
        result = rows;
        format!("{} workouts.", result["workouts"])
    } else {
        let list = rows.as_array_mut().unwrap();
        let limit = data["limit"].as_u64().unwrap() as usize;
        let more = list.len() > limit;
        list.truncate(limit);
        for item in list.iter_mut() {
            displays(item, &account.profile, false);
        }
        match name {
            "get_feed" => {
                result["hasMore"] = json!(more);
                result["nextCursor"] = Value::Null;
                for item in list.iter_mut() {
                    let s = item["s"].as_str().map(str::to_owned);
                    let c = item["c"].as_str().unwrap().to_owned();
                    let i = item["id"].as_str().unwrap().to_owned();
                    if more {
                        result["nextCursor"] = json!(Cursor { s, c, i }.encode());
                    }
                    let map = item.as_object_mut().unwrap();
                    map.remove("s");
                    map.remove("c");
                }
                result["items"] = rows;
                "Activity feed, newest first.".to_owned()
            }
            "list_workouts" => {
                result["workouts"] = rows;
                "Workouts, newest first.".into()
            }
            _ => {
                let workout = list.pop().ok_or_else(|| refused("Workout not found."))?;
                if name == "log_activity" {
                    result["activity"] = workout;
                    result["replayed"] = data["replayed"].clone();
                    if data["replayed"] == true {
                        "Previously logged activity.".into()
                    } else {
                        "Activity logged.".into()
                    }
                } else {
                    result["workout"] = workout;
                    "Workout details.".into()
                }
            }
        }
    };
    if data["saved"] == false {
        msg.push_str(" No time zone is saved. Times are UTC.")
    }
    Ok(tool(msg, &result))
}
