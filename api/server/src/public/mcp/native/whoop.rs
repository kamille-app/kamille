use super::*;
use chrono::{DateTime, FixedOffset, SecondsFormat};

fn num(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.trim().parse::<f64>().ok())
        .filter(|n| n.is_finite())
}
fn round(n: Option<f64>, scale: f64) -> Value {
    let Some(x) = n else { return Value::Null };
    let rounded = (x * scale + 0.5).floor() / scale;
    if rounded.fract() == 0. && rounded.abs() < 9.0e15 {
        json!(rounded as i64)
    } else {
        json!(rounded)
    }
}
fn minutes(v: &Value) -> Value {
    round(num(v).map(|n| n / 60000.), 1.)
}
fn calories(v: &Value) -> Value {
    round(num(v).map(|n| n / 4.184), 1.)
}
fn text(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}
fn time(v: &Value, offset: &FixedOffset) -> Option<String> {
    let raw = text(v)?;
    Some(
        DateTime::parse_from_rfc3339(raw)
            .map(|dt| {
                dt.with_timezone(offset)
                    .to_rfc3339_opts(SecondsFormat::Millis, true)
            })
            .unwrap_or_else(|_| raw.to_owned()),
    )
}
fn activities(v: &Value, offset: &FixedOffset, miles: bool, nap: bool) -> Vec<Value> {
    v.as_array().into_iter().flatten().filter_map(|item|{
        let start=time(&item["start"],offset)?;
        let mut result=json!({"start":start,"end":time(&item["end"],offset),"state":text(&item["scoreState"])});
        if nap{
            result["performance"]=round(num(&item["performance"]),10.);
        }else{
            result["sport"]=json!(text(&item["sportName"]).unwrap_or("workout"));
            result["strain"]=round(num(&item["strain"]),100.);
            result["avgHr"]=round(num(&item["averageHeartRate"]),1.);
            result["maxHr"]=round(num(&item["maxHeartRate"]),1.);
            result["energyKj"]=round(num(&item["kilojoule"]),1000.);
            result["caloriesBurnedKcal"]=calories(&result["energyKj"]);
            result["distanceM"]=round(num(&item["distanceMeter"]),10.);
            result["distance"]=workouts::units(&result["distanceM"],miles,false);
        }
        Some(result)
    }).collect()
}

fn cycle(c: &Value, detail: bool, miles: bool) -> Value {
    let offset = text(&c["timezone_offset"])
        .and_then(|v| v.parse::<FixedOffset>().ok())
        .unwrap_or_else(|| FixedOffset::east_opt(0).unwrap());
    let naps = activities(&c["naps"], &offset, miles, true);
    let workouts = activities(&c["workouts"], &offset, miles, false);
    let energy = round(num(&c["kilojoule"]), 1000.);
    let asleep = num(&c["in_bed_milli"])
        .zip(num(&c["awake_milli"]))
        .map(|(a, b)| (a - b).max(0.) / 60000.);
    let mut day = json!({
        "date":c["local_date"],"recoveryScore":c["recovery_score"],"recoveryState":c["recovery_state"],
        "hrvMs":round(num(&c["hrv_rmssd"]),10.),"restingHr":c["resting_hr"],"strain":round(num(&c["strain"]),100.),
        "energyKj":energy,"caloriesBurnedKcal":calories(&energy),"avgHr":c["avg_hr"],"maxHr":c["max_hr"],
        "steps":c["step_count"],"sleepStart":time(&c["sleep_start"],&offset),"sleepEnd":time(&c["sleep_end"],&offset),
        "timeAsleepMin":round(asleep,1.),"timeInBedMin":minutes(&c["in_bed_milli"]),
        "sleepPerformance":round(num(&c["performance"]),10.),"sleepEfficiency":round(num(&c["efficiency"]),10.),
        "sleepConsistency":round(num(&c["consistency"]),10.),"napCount":naps.len(),"workoutCount":workouts.len()
    });
    if detail {
        let needed = &c["sleep_needed"];
        let sleep=needed.is_object().then(||json!({
           "baselineMin":minutes(&needed["baseline_milli"]),"sleepDebtMin":minutes(&needed["need_from_sleep_debt_milli"]),
           "recentStrainMin":minutes(&needed["need_from_recent_strain_milli"]),"recentNapMin":minutes(&needed["need_from_recent_nap_milli"])
        }));
        let more = json!({
            "cycleStart":time(&c["start_time"],&offset),"cycleEnd":time(&c["end_time"],&offset),
            "timezoneOffset":c["timezone_offset"],"strainState":c["strain_state"],"sleepState":c["sleep_state"],
            "respiratoryRate":round(num(&c["respiratory_rate"]),10.),"disturbanceCount":c["disturbance_count"],"sleepCycleCount":c["sleep_cycle_count"],
            "awakeMin":minutes(&c["awake_milli"]),"lightMin":minutes(&c["light_milli"]),"slowWaveMin":minutes(&c["slow_wave_milli"]),
            "remMin":minutes(&c["rem_milli"]),"noDataMin":minutes(&c["no_data_milli"]),"sleepNeeded":sleep,
            "spo2":round(num(&c["spo2"]),10.),"skinTempC":round(num(&c["skin_temp_c"]),100.),
            "calibrating":c["user_calibrating"],"naps":naps,"workouts":workouts
        });
        day.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
    }
    day
}
pub(super) async fn run(db: &PgPool, hash: &str, account: &Account, args: Value) -> Value {
    let detail = args["date"].is_string();
    let limit = args["limit"].as_u64().unwrap_or(14) as usize;
    let data = sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_connector_whoop($1,$2)")
        .bind(hash)
        .bind(&args)
        .persistent(*crate::database::PREPARE)
        .fetch_one(db)
        .await;
    let mut data = match data {
        Ok(data) => data,
        Err(e) if state(&e).as_deref() == Some(BUSY) => return Repeat::Safe.tool(),
        Err(_) => return refused("Check the WHOOP date or date range."),
    };
    if let Some(err) = data["error"].as_str() {
        return refused(err);
    }
    let zone = data.as_object_mut().unwrap().remove("zone").unwrap();
    let cycles = data.as_object_mut().unwrap().remove("cycles").unwrap();
    localize(db, zone.as_str().unwrap(), &mut data).await;
    let rows = cycles.as_array().unwrap();
    let miles = account.profile["distanceUnit"] == "mi";
    let days: Vec<_> = rows
        .iter()
        .take(if detail { rows.len() } else { limit })
        .map(|c| cycle(c, detail, miles))
        .collect();
    let msg = if days.is_empty() && data["connected"] == false {
        "WHOOP is disconnected. No saved cycles for this range."
    } else {
        "Stored WHOOP cycles."
    };
    if detail {
        data["date"] = args["date"].clone();
        data["cycles"] = Value::Array(days);
        data["distanceUnit"] = account.profile["distanceUnit"].clone();
    } else {
        data["hasMore"] = json!(rows.len() > limit);
        let mut averages = json!({});
        for key in [
            "recoveryScore",
            "hrvMs",
            "restingHr",
            "strain",
            "timeAsleepMin",
            "steps",
            "caloriesBurnedKcal",
        ] {
            let values: Vec<_> = days.iter().filter_map(|d| num(&d[key])).collect();
            averages[key] = round(
                (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64),
                10.,
            );
        }
        data["days"] = Value::Array(days);
        data["averages"] = averages;
    }
    tool(msg.into(), &data)
}
