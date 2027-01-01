use super::*;
use std::collections::HashSet;

fn prepare(d: &mut Value) -> Option<()> {
    let mut seen = HashSet::new();
    let mut raw = vec![];
    let mut measurements = vec![];
    for m in d["measurements"].as_array()? {
        let name = m["name"].as_str()?.trim();
        if !seen.insert(name.to_lowercase()) {
            return None;
        }
        let kind = m["kind"].as_str()?;
        let unit = m["unit"].as_str()?.trim();
        let value = m["value"].as_f64()?;
        let mut item = json!({"kind":kind,"name":name,"unit":unit,"value":value});
        measurements.push(crate::public::fitness::progress::canonical(&item)?);
        if value.fract() == 0. {
            item["value"] = json!(value as i64)
        }
        raw.push((format!("{name}\0{kind}\0{unit}\0{value}"), item));
    }
    let collator = icu_collator::Collator::try_new(Default::default(), Default::default()).ok()?;
    raw.sort_by(|a, b| collator.compare(&a.0, &b.0));
    let sorted = raw.into_iter().map(|(_, m)| m).collect::<Vec<_>>();
    let notes = d["notes"].as_str().map(str::trim).filter(|s| !s.is_empty());
    // SQL appends the calendar date under the per-request lock. Keep the
    // original input units for the digest and normalized values for storage.
    let prefix = format!(
        r#"{{"measurements":{},"notes":{},"recordedOn":""#,
        json!(sorted),
        json!(notes)
    );
    d["notes"] = json!(notes);
    d["hashPrefix"] = json!(prefix);
    d["measurements"] = json!(measurements);
    Some(())
}

fn display(item: &mut Value, imperial: bool) {
    let n = item["value"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or_default();
    let (v, u) = match (item["kind"].as_str(), imperial) {
        (Some("weight"), true) => (n * 2.20462, json!("lbs")),
        (Some("length"), true) => (n / 2.54, json!("in")),
        _ => (n, item["unit"].clone()),
    };
    item["displayValue"] = json!(format!("{v:.1}"));
    item["displayUnit"] = u;
}
fn decorate(entry: &mut Value, imperial: bool) {
    if let Some(items) = entry["measurements"].as_array_mut() {
        for m in items {
            display(m, imperial)
        }
    }
}
pub(super) async fn run(
    db: &PgPool,
    hash: &str,
    account: &Account,
    name: &str,
    mut args: Value,
) -> Value {
    let log = name == "log_measurements";
    if log && prepare(&mut args).is_none() {
        return refused("Check the measurement values, units and names. Send each name once.");
    }
    let data = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_connector_measurements($1,$2,$3)",
    )
    .bind(hash)
    .bind(name)
    .bind(args)
    .persistent(*crate::database::PREPARE)
    .fetch_one(db)
    .await;
    let mut data = match data {
        Ok(data) => data,
        // One statement, and a clientRequestId saves a check-in only once.
        Err(e) if state(&e).as_deref() == Some(BUSY) => return Repeat::Safe.tool(),
        Err(_) => return refused("Check the date and measurement values."),
    };
    if let Some(err) = data["error"].as_str() {
        return reported(err);
    }
    let imperial = account.profile["weightUnit"] == "lbs";
    let msg = if log {
        decorate(&mut data["checkIn"], imperial);
        if data["replayed"] == true {
            "Previously logged check-in."
        } else {
            "Check-in saved."
        }
    } else {
        data["weightUnit"] = account.profile["weightUnit"].clone();
        data["lengthUnit"] = json!(if imperial { "in" } else { "cm" });
        for entry in data["checkIns"].as_array_mut().unwrap() {
            decorate(entry, imperial)
        }
        let latest = data["latest"].as_array_mut().unwrap();
        for m in latest.iter_mut() {
            display(m, imperial)
        }
        if let Ok(collator) =
            icu_collator::Collator::try_new(Default::default(), Default::default())
        {
            latest.sort_by(|a, b| {
                collator.compare(
                    a["name"].as_str().unwrap_or_default(),
                    b["name"].as_str().unwrap_or_default(),
                )
            });
        }
        "Measurements, latest by name and recent check-ins."
    };
    tool(msg.into(), &data)
}
