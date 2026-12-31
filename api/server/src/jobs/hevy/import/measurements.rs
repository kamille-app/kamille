//! Measurements are keyed by calendar day. Only mapped measurements travel
//! in either direction. Never put local notes, photos or custom fields on Hevy.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

const SCALARS: [(&str, &str, &str, &str); 9] = [
    ("weight_kg", "Weight", "weight", "kg"),
    ("lean_mass_kg", "Lean mass", "weight", "kg"),
    ("fat_percent", "Body fat", "custom", "%"),
    ("neck_cm", "Neck", "length", "cm"),
    ("shoulder_cm", "Shoulders", "length", "cm"),
    ("chest_cm", "Chest", "length", "cm"),
    ("abdomen", "Abdomen", "length", "cm"),
    ("waist", "Waist", "length", "cm"),
    ("hips", "Hips", "length", "cm"),
];
const PAIRS: [(&str, &str, &str, &str, &str); 4] = [
    (
        "Biceps",
        "left_bicep_cm",
        "right_bicep_cm",
        "Left bicep",
        "Right bicep",
    ),
    (
        "Forearms",
        "left_forearm_cm",
        "right_forearm_cm",
        "Left forearm",
        "Right forearm",
    ),
    (
        "Thighs",
        "left_thigh",
        "right_thigh",
        "Left thigh",
        "Right thigh",
    ),
    (
        "Calves",
        "left_calf",
        "right_calf",
        "Left calf",
        "Right calf",
    ),
];
fn mapped() -> Vec<String> {
    SCALARS
        .iter()
        .map(|t| t.1)
        .chain(PAIRS.iter().flat_map(|t| [t.0, t.3, t.4]))
        .map(str::to_lowercase)
        .collect()
}
fn fields() -> impl Iterator<Item = &'static str> {
    SCALARS
        .iter()
        .map(|t| t.0)
        .chain(PAIRS.iter().flat_map(|t| [t.1, t.2]))
}
fn rounded(v: &Value) -> Option<f64> {
    v.as_f64().map(|x| (x * 100. + 0.5).floor() / 100.)
}
fn clean(raw: &Value) -> Value {
    let mut out = json!({});
    for k in fields() {
        if let Some(v) = rounded(&raw[k]) {
            out[k] = json!(v)
        }
    }
    out
}
fn local_values(items: &Value) -> Value {
    let get = |name: &str, kind: &str| {
        items
            .as_array()?
            .iter()
            .find(|i| {
                i["kind"] == kind
                    && i["name"]
                        .as_str()
                        .is_some_and(|n| n.trim().eq_ignore_ascii_case(name))
            })
            .and_then(|i| rounded(&i["value"]))
    };
    let mut data = json!({});
    for (k, n, kind, _) in SCALARS {
        if let Some(v) = get(n, kind) {
            data[k] = json!(v)
        }
    }
    for (combined, left, right, l, r) in PAIRS {
        for (k, n) in [(left, l), (right, r)] {
            if let Some(v) = get(n, "length").or_else(|| get(combined, "length")) {
                data[k] = json!(v)
            }
        }
    }
    data
}
fn to_rows(data: &Value) -> Vec<Value> {
    let mut out = vec![];
    let mut add = |k: &str, n: &str, kind: &str, u: &str| {
        if data[k].is_number() {
            out.push(json!({"name":n,"kind":kind,"unit":u,"value":data[k]}))
        }
    };
    for (k, n, kind, u) in SCALARS {
        add(k, n, kind, u)
    }
    for (combined, left, right, l, r) in PAIRS {
        if data[left] == data[right] {
            add(left, combined, "length", "cm")
        } else {
            add(left, l, "length", "cm");
            add(right, r, "length", "cm")
        }
    }
    out
}
fn merge(base: &Value, local: &Value, remote: &Value, local_wins: bool) -> Value {
    let mut data = json!({});
    for k in fields() {
        let take_local = local[k] != base[k] && (remote[k] == base[k] || local_wins);
        let v = if take_local { &local[k] } else { &remote[k] };
        if v.is_number() {
            data[k] = v.clone()
        }
    }
    data
}
fn day(v: &str) -> bool {
    v.len() == 10
        && v.parse::<chrono::NaiveDate>()
            .is_ok_and(|d| d.to_string() == v)
}
impl Sync<'_> {
    async fn measurements_day(
        &self,
        dt: &str,
        entry: &Value,
        remote: Option<&Value>,
        logged: bool,
        stats: &mut Stats,
    ) -> Result<()> {
        let new = entry.is_null();
        let local = local_values(&entry["items"]);
        if (new && logged) || (remote.is_none() && local == json!({})) {
            stats.skipped += 1;
            return Ok(());
        }
        let mut data = match remote {
            Some(row) if new => row.clone(),
            Some(row) if !logged => merge(
                &clean(&entry["base"]),
                &local,
                row,
                time(&entry["synced"])
                    .is_none_or(|s| time(&entry["updated"]).is_some_and(|u| u > s)),
            ),
            _ => local.clone(),
        };
        let push = remote != Some(&data);
        if (new || push) && data == json!({}) {
            stats.skipped += 1;
            return Ok(());
        }
        if !new && !push && local == data && entry["linked"] == true {
            stats.skipped += 1;
            return Ok(());
        }
        let mut input = json!({"id":entry["id"],"updated":entry["updated"],"body":{"date":dt}});
        let path = format!("/v1/body_measurements/{dt}");
        if push {
            if self.step("verify_body", &input).await? != true {
                return Err(Failure::Lost);
            }
            let mut put = remote.is_some();
            if !put {
                let mut post = data.clone();
                post["date"] = json!(dt);
                match self
                    .send(Method::POST, "/v1/body_measurements", Some(&post))
                    .await
                {
                    Ok(_) => (),
                    Err(Failure::Refused(409)) => {
                        if !logged {
                            let existing = self.send(Method::GET, &path, None).await?;
                            if existing["date"] != dt {
                                return Err(Failure::Unknown);
                            }
                            data = merge(&Value::Null, &local, &clean(&existing), true);
                        }
                        put = true;
                    }
                    Err(e) => return Err(e),
                }
            }
            if put {
                if self.step("verify_body", &input).await? != true {
                    return Err(Failure::Lost);
                }
                self.send(Method::PUT, &path, Some(&data)).await?;
            }
            stats.pushed += 1;
        }
        let changed = data != local || entry["linked"] != true;
        input["items"] = json!(to_rows(&data));
        input["mapped"] = json!(mapped());
        data["date"] = json!(dt);
        input["body"] = data;
        if self.step("save_body", &input).await? != true {
            return Err(Failure::Lost);
        }
        if new {
            stats.inserted += 1
        } else if changed {
            stats.updated += 1
        }
        Ok(())
    }
    pub(super) async fn measurements(&self, stats: &mut Stats) -> Result<()> {
        let mut remote = BTreeMap::new();
        loop {
            let (items, last) = self
                .page("body_measurements", stats.pages_fetched + 1)
                .await?;
            stats.pages_fetched += 1;
            for row in items {
                let dt = row["date"]
                    .as_str()
                    .filter(|v| day(v))
                    .ok_or(Failure::Unknown)?;
                remote.insert(dt.to_owned(), clean(&row));
            }
            if last {
                break;
            }
        }
        let local = self.step("measurements", &Value::Null).await?;
        let entries = local["entries"].as_object().ok_or(Failure::Database)?;
        let dates = remote.keys().chain(entries.keys()).collect::<BTreeSet<_>>();
        for dt in dates {
            if !day(dt) {
                stats.failed += 1;
                continue;
            }
            match self
                .measurements_day(
                    dt,
                    &local["entries"][dt],
                    remote.get(dt),
                    local["authoritative"] == true,
                    stats,
                )
                .await
            {
                Ok(()) => (),
                Err(Failure::Lost) => {
                    self.step("check", &Value::Null).await?;
                    stats.failed += 1
                }
                Err(_) => stats.failed += 1,
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn measurement_merge_filters_unknown_fields_and_preserves_distinct_sides() {
        let entries = json!([{"kind":"length","name":"Biceps","value":31},{"kind":"length","name":"Left bicep","value":30.2},
 {"kind":"custom","name":"Private","value":1}]);
        let local = local_values(&entries);
        assert_eq!(local, json!({"left_bicep_cm":30.2,"right_bicep_cm":31.0}));
        let base = clean(&json!({"left_bicep_cm":30,"right_bicep_cm":31}));
        let remote =
            clean(&json!({"left_bicep_cm":30,"right_bicep_cm":32,"weight_kg":70,"other":1}));
        let data = merge(&base, &local, &remote, false);
        assert_eq!(
            data,
            json!({"left_bicep_cm":30.2,"right_bicep_cm":32.0,"weight_kg":70.0})
        );
        assert_eq!(local_values(&json!(to_rows(&data))), data);
        assert!(!day("2024-01-01/.."));
        assert!(!day("2025-02-29"));
    }
}
