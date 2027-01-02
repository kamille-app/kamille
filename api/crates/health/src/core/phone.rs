//! What the phone sends from Apple Health.
//!
//! Validate samples independently. Only fixed messages and UUIDs may be
//! echoed to a client. Never put the submitted values into a log or queue.
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

/// The phone of an account.
pub(crate) struct Connection {
    pub id: Uuid,
    pub connected: DateTime<Utc>,
    pub last_batch: Option<DateTime<Utc>>,
    pub samples: i64,
    pub bytes: i64,
    pub types: Value,
}
/// What the website shows of it.
pub(crate) struct Summary {
    pub last_batch: Option<DateTime<Utc>>,
    pub samples: i64,
}
/// What a step of the job erased.
pub(crate) struct Erased {
    pub samples: i32,
    pub connections: i32,
    /// The database kept some of it.
    pub failed: bool,
}

// APPLE_HEALTH_LIMITS.bytesPerAccount in web/src/lib/limits.ts.
const MAX_STORED_BYTES: i64 = 2 * 1024 * 1024 * 1024;

pub(crate) fn app_status(phone: Option<Connection>) -> Value {
    let row = phone.as_ref();
    json!({
        "isConnected": row.is_some(),
        "connectionId": row.map(|c| c.id),
        "connectedAt": row.map(|c| iso(c.connected)),
        "lastBatchAt": row.and_then(|c| c.last_batch).map(iso),
        "sampleCount": row.map_or(0, |c| c.samples),
        "storedBytes": row.map_or(0, |c| c.bytes),
        "maxStoredBytes": MAX_STORED_BYTES,
        "types": phone.map_or_else(|| json!([]), |c| c.types),
    })
}
pub(crate) fn web_status(phone: Option<Summary>) -> Value {
    json!({
        "isConnected": phone.is_some(),
        "lastBatchAt": phone.as_ref().and_then(|p| p.last_batch).map(iso),
        "sampleCount": phone.map_or(0, |p| p.samples),
    })
}

/// A time as JavaScript writes it.
fn iso(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Millis, true)
}

type Fields = Map<String, Value>;
type Problem = (&'static str, &'static str);
type Checked<T> = Result<T, Problem>;
const DEVICE: [&str; 6] = [
    "name",
    "manufacturer",
    "model",
    "hardwareVersion",
    "firmwareVersion",
    "softwareVersion",
];
const SOURCE: [&str; 5] = [
    "name",
    "bundleId",
    "version",
    "productType",
    "operatingSystem",
];

fn uuid(v: &Value) -> Option<Uuid> {
    let t = v.as_str()?;
    (t.len() == 36).then(|| Uuid::parse_str(t).ok()).flatten()
}
fn integer(v: &Value) -> bool {
    v.as_f64().is_some_and(|n| n.fract() == 0.)
}
fn valid_type(v: &Value) -> bool {
    v.as_str().is_some_and(|s| {
        s.len() <= 128
            && s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_'))
    })
}
fn unit(v: &Value) -> bool {
    v.as_str()
        .is_some_and(|s| (1..=64).contains(&s.encode_utf16().count()))
}
fn instant(v: &Value, field: &'static str) -> Checked<String> {
    let bad = (field, "Invalid ISO datetime");
    let s = v.as_str().ok_or(bad)?;
    let time = s.strip_suffix('Z').ok_or(bad)?;
    let (base, frac) = match time.split_once('.') {
        Some((b, f)) if !f.is_empty() && f.bytes().all(|c| c.is_ascii_digit()) => {
            (b, &f[..f.len().min(6)])
        }
        Some(_) => return Err(bad),
        None => (time, ""),
    };
    if base.len() != 19
        || !base.is_ascii()
        || &base[17..] >= "60"
        || chrono::NaiveDateTime::parse_from_str(base, "%Y-%m-%dT%H:%M:%S").is_err()
    {
        return Err(bad);
    }
    if base < "1900" {
        return Err((field, "must not be before the year 1900"));
    }
    Ok(if frac.is_empty() {
        s.to_string()
    } else {
        format!("{base}.{frac}Z")
    })
}
fn source_text(v: &Value) -> Value {
    let Some(s) = v.as_str() else {
        return Value::Null;
    };
    let mut n = 0;
    Value::String(
        s.chars()
            .take_while(|c| {
                n += c.len_utf16();
                n <= 500
            })
            .collect(),
    )
}
fn source(v: &Value) -> Option<(Value, Value)> {
    v["name"].as_str()?;
    v["bundleId"].as_str()?;
    let fields = |v: &Value, k: &[&str]| {
        Value::Object(
            k.iter()
                .map(|&key| (key.into(), source_text(&v[key])))
                .collect(),
        )
    };
    let d = &v["device"];
    let device = if DEVICE.iter().any(|&k| !d[k].is_null()) {
        fields(d, &DEVICE)
    } else {
        Value::Null
    };
    Some((fields(v, &SOURCE), device))
}
fn selected(v: &Value, keys: &[&str]) -> Value {
    Value::Object(
        keys.iter()
            .filter_map(|&key| v.get(key).map(|x| (key.into(), x.clone())))
            .collect(),
    )
}
fn meta_item(v: &Value) -> Option<Value> {
    if v.is_boolean() || v.is_number() || v.is_string() {
        Some(v.clone())
    } else if v["value"].is_number() && unit(&v["unit"]) {
        Some(selected(v, &["value", "unit"]))
    } else {
        None
    }
}
fn statistic(v: &Value) -> Option<Value> {
    if !valid_type(&v["type"])
        || !unit(&v["unit"])
        || ["sum", "average", "minimum", "maximum"]
            .iter()
            .any(|&k| !(v[k].is_null() || v[k].is_number()))
    {
        return None;
    }
    Some(selected(
        v,
        &["type", "unit", "sum", "average", "minimum", "maximum"],
    ))
}
fn summary(v: &Value) -> bool {
    integer(&v["activityType"])
        && v["activityType"].as_f64().is_some_and(|n| n >= 0.)
        && v["durationSeconds"].is_number()
}
fn component(v: &Value, activity: bool) -> Option<Value> {
    let mut out = if activity {
        if uuid(&v["uuid"]).is_none() || !summary(v) {
            return None;
        }
        selected(
            v,
            &["uuid", "activityType", "durationSeconds", "statistics"],
        )
    } else {
        if !integer(&v["type"]) {
            return None;
        }
        selected(v, &["type"])
    };
    out["start"] = instant(&v["start"], "start").ok()?.into();
    out["end"] = if activity && v["end"].is_null() {
        Value::Null
    } else {
        instant(&v["end"], "end").ok()?.into()
    };
    if let Some(m) = v.get("metadata") {
        out["metadata"] = if m.is_null() {
            Value::Null
        } else {
            Value::Object(
                m.as_object()?
                    .iter()
                    .map(|(k, item)| Some((k.clone(), meta_item(item)?)))
                    .collect::<Option<Fields>>()?,
            )
        };
    }
    Some(out)
}
#[derive(Default)]
struct Parts(Vec<Problem>);
impl Parts {
    fn list(
        &mut self,
        v: &Value,
        path: &'static str,
        parse: fn(&Value) -> Option<Value>,
    ) -> Vec<Value> {
        let Some(list) = v.as_array() else {
            if !v.is_null() {
                self.0.push((path, "must be a list"))
            }
            return vec![];
        };
        let items: Vec<_> = list.iter().filter_map(parse).collect();
        if items.len() != list.len() && !self.0.iter().any(|(p, _)| *p == path) {
            self.0.push((path, "had invalid entries"))
        }
        items
    }
    fn metadata(&mut self, v: &Value) -> Option<Value> {
        if v.is_null() {
            return None;
        }
        let Some(m) = v.as_object() else {
            self.0.push(("metadata", "must be an object"));
            return None;
        };
        let mut items: Vec<_> = m
            .iter()
            .filter_map(|(k, val)| {
                let x = meta_item(val)?;
                let size = json!(k).to_string().encode_utf16().count()
                    + x.to_string().encode_utf16().count()
                    + 2;
                Some((size, k.clone(), x))
            })
            .collect();
        if items.len() < m.len() {
            self.0
                .push(("metadata", "had values of a kind that is not stored"))
        }
        items.sort_by_key(|t| t.0);
        let mut total = 0;
        let mut out = Fields::new();
        for (size, k, x) in items {
            total += size;
            if total > 4000 {
                self.0
                    .push(("metadata", "was longer than 4000 characters of JSON"));
                break;
            }
            out.insert(k, x);
        }
        (!out.is_empty()).then_some(Value::Object(out))
    }
    fn workout(&mut self, v: &Value) -> Value {
        let mut w = selected(v, &["activityType", "durationSeconds"]);
        w["statistics"] = self
            .list(&v["statistics"], "workout.statistics", statistic)
            .into();
        w["events"] = self
            .list(&v["events"], "workout.events", |v| component(v, false))
            .into();
        let mut acts = self.list(&v["activities"], "workout.activities", |v| {
            component(v, true)
        });
        for a in &mut acts {
            a["statistics"] = self
                .list(&a["statistics"], "workout.activities.statistics", statistic)
                .into();
        }
        w["activities"] = acts.into();
        for (k, path) in [
            ("events", "workout.events"),
            ("activities", "workout.activities"),
            ("statistics", "workout.statistics"),
        ] {
            if w.to_string().encode_utf16().count() <= 120000 {
                break;
            }
            self.0.push((
                path,
                "made the workout longer than 120000 characters of JSON",
            ));
            w[k] = json!([]);
        }
        w
    }
}

struct Sample<'a> {
    row: Value,
    source: usize,
    kind: &'a str,
    name: &'a Value,
    unit: &'a Value,
    zone: &'a Value,
    parts: Parts,
}
fn sample<'a>(v: &'a Value, src: &[Option<(Value, Value)>]) -> Checked<Sample<'a>> {
    if !v.is_object() {
        return Err(("", "A sample must be an object"));
    }
    let kind = v["kind"].as_str().unwrap_or_default();
    if !matches!(kind, "quantity" | "category" | "correlation" | "workout") {
        return Err((
            "kind",
            "must be one of quantity, category, correlation, workout",
        ));
    }
    let id = uuid(&v["uuid"]).ok_or(("uuid", "must be a UUID"))?;
    if !valid_type(&v["type"]) {
        return Err(("type", "must be the name Apple gives the type"));
    }
    let start = instant(&v["start"], "start")?;
    let end = if v["end"].is_null() {
        None
    } else {
        Some(instant(&v["end"], "end")?)
    };
    if let Some(e) = &end
        && chrono::DateTime::parse_from_rfc3339(e).map_err(|_| ("end", "Invalid ISO datetime"))?
            < chrono::DateTime::parse_from_rfc3339(&start)
                .map_err(|_| ("start", "Invalid ISO datetime"))?
    {
        return Err(("end", "must not be before start"));
    }
    let index = v["source"]
        .as_f64()
        .filter(|n| *n >= 0. && n.fract() == 0.)
        .ok_or(("source", "must be a non-negative integer"))? as usize;
    if src
        .get(index)
        .ok_or(("source", "must be an index in sources"))?
        .is_none()
    {
        return Err(("source", "is one without a name or bundleId"));
    }
    let mut row = json!({"uuid":id,"start_at":start,"end_at":end});
    let mut details = Fields::new();
    let mut parts = Parts::default();
    if let Some(meta) = parts.metadata(&v["metadata"]) {
        details.insert("metadata".into(), meta);
    }
    let mut u = &Value::Null;
    match kind {
        "quantity" => {
            if v.get("unit").is_none() {
                return Err(("unit", "must be a string (was missing)"));
            }
            if !unit(&v["unit"]) {
                return Err(("unit", "must contain 1 to 64 characters"));
            }
            if !v["value"].is_number() {
                return Err(("value", "must be a finite number"));
            }
            row["value"] = v["value"].clone();
            u = &v["unit"];
            for k in ["count", "minimum", "maximum"] {
                if v[k].is_null() {
                    continue;
                }
                if k == "count" && (!integer(&v[k]) || v[k].as_f64().unwrap_or_default() < 1.) {
                    parts.0.push((k, "must be a positive integer"))
                } else if !v[k].is_number() {
                    parts.0.push((k, "must be a finite number"))
                } else if k != "count" || v[k].as_f64() != Some(1.) {
                    details.insert(k.into(), v[k].clone());
                }
            }
            if !v["series"].is_null() {
                if let Some(points) = v["series"].as_array().filter(|p| {
                    p.len() <= 10000
                        && p.iter().all(|pt| {
                            pt.as_array().is_some_and(|a| {
                                a.len() == 3
                                    && a.iter().all(Value::is_number)
                                    && a[1].as_f64().is_some_and(|n| n >= 0.)
                            })
                        })
                }) {
                    if !points.is_empty() {
                        row["series"] = v["series"].clone()
                    }
                } else {
                    parts.0.push((
                        "series",
                        "must be at most 10000 of [seconds after start, seconds long, value]",
                    ))
                }
            }
        }
        "category" => {
            if !integer(&v["value"]) {
                return Err(("value", "must be an integer"));
            }
            row["value"] = v["value"].clone();
        }
        "workout" => {
            let w = &v["workout"];
            if !w.is_object() {
                return Err(("workout", "must be an object"));
            }
            if !integer(&w["activityType"]) || w["activityType"].as_f64().is_some_and(|n| n < 0.) {
                return Err(("workout.activityType", "must be a non-negative integer"));
            }
            if !w["durationSeconds"].is_number() {
                return Err(("workout.durationSeconds", "must be a finite number"));
            }

            details.insert("workout".into(), parts.workout(&v["workout"]));
        }
        _ => {
            let mut members = parts.list(&v["members"], "members", |v| uuid(v).map(|_| v.clone()));
            if members.len() > 500 {
                members.truncate(500);
                parts.0.push(("members", "had more than 500"))
            }
            details.insert("members".into(), members.into());
        }
    }
    let mut zone = &v["timeZone"];
    if !zone.is_null()
        && !zone.as_str().is_some_and(|s| {
            (1..=64).contains(&s.len())
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_+-/:".contains(&c))
        })
    {
        zone = &Value::Null;
        parts
            .0
            .push(("timeZone", "must be the name of a time zone"));
    }
    if !parts.0.is_empty() {
        let mut names = Vec::new();
        for (k, _) in &parts.0 {
            if !names.contains(k) {
                names.push(*k)
            }
        }
        details.insert("trimmed".into(), json!(names));
    }
    if !details.is_empty() {
        row["details"] = Value::Object(details)
    }
    Ok(Sample {
        row,
        kind,
        name: &v["type"],
        unit: u,
        zone,
        source: index,
        parts,
    })
}
fn issue(i: usize, id: &Value, (path, message): Problem) -> Value {
    let message = if path.is_empty() {
        message.to_string()
    } else {
        format!("{path} {message}")
    };
    json!({"index":i,"uuid":uuid(id).map(|_|id),"path":path,"message":message})
}
pub(crate) struct Batch {
    pub connection: Uuid,
    pub data: Value,
    pub rejected: Vec<Value>,
    pub trimmed: Vec<Value>,
}
pub(crate) fn prepare(fields: &Fields) -> Result<Batch, Problem> {
    let connection = fields
        .get("connectionId")
        .and_then(uuid)
        .ok_or(("connectionId", "must be a UUID"))?;
    let list = |k, max| {
        fields
            .get(k)
            .and_then(Value::as_array)
            .filter(|a| a.len() <= max)
            .ok_or((k, "must be a list within the batch limit"))
    };
    let sources: Vec<_> = list("sources", 200)?.iter().map(source).collect();
    let mut rejected = vec![];
    let mut trimmed = vec![];
    let mut rows = BTreeMap::new();
    for (i, v) in list("samples", 1000)?.iter().enumerate() {
        match sample(v, &sources) {
            Err(p) => {
                let mut err = issue(i, &v["uuid"], p);
                err["list"] = "samples".into();
                rejected.push(err)
            }
            Ok(s) => {
                trimmed.extend(s.parts.0.iter().map(|p| issue(i, &v["uuid"], *p)));
                rows.insert(uuid(&v["uuid"]).unwrap(), s);
            }
        }
    }
    let mut deleted = vec![];
    for (i, v) in list("deleted", 5000)?.iter().enumerate() {
        if let Some(id) = uuid(v) {
            deleted.push(id)
        } else {
            rejected.push(json!({"list":"deleted","index":i,"uuid":null,"path":"","message":"must be a UUID"}))
        }
    }
    let mut streams = vec![];
    let mut samples = vec![];
    let mut ids = BTreeMap::new();
    for mut s in rows.into_values() {
        let (src, dev) = sources[s.source].as_ref().unwrap();
        // Preserve the exact ordered JSON tuple used by existing devices.
        let mut parts = vec![
            json!(s.kind),
            s.name.clone(),
            s.unit.clone(),
            s.zone.clone(),
        ];
        parts.extend(SOURCE.map(|k| src[k].clone()));
        if !dev.is_null() {
            parts.extend(DEVICE.map(|k| dev[k].clone()))
        }
        let key = serde_json::to_string(&parts).unwrap();
        let index=ids.entry(key.clone()).or_insert_with(||{
    let id=streams.len();
    streams.push(json!({"identity_json":key,"kind":s.kind,"type":s.name,"unit":s.unit,"time_zone":s.zone,"source":src,"device":dev}));
    id
   });
        s.row["stream"] = json!(*index);
        samples.push(s.row);
    }
    Ok(Batch {
        connection,
        data: json!({"streams":streams,"samples":samples,"deleted":deleted}),
        rejected,
        trimmed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn documentation_batch_retains_all_four_kinds_and_exact_stream_identity() {
        let doc = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../docs/api-v1/apple-health.md"
        ))
        .unwrap();
        let example = |key: &str| -> Value {
            let section = doc
                .split_once(&format!("<!-- example: {key} -->"))
                .unwrap()
                .1;
            serde_json::from_str(
                section
                    .split_once("```json")
                    .unwrap()
                    .1
                    .split_once("```")
                    .unwrap()
                    .0,
            )
            .unwrap()
        };
        let b = prepare(example("apple-health-batch-request").as_object().unwrap()).unwrap();
        let expected = example("apple-health-batch");
        assert_eq!(
            b.data["samples"].as_array().unwrap().len(),
            expected["added"].as_u64().unwrap() as usize
        );
        assert_eq!(json!(b.rejected), expected["rejected"]);
        assert!(b.trimmed.is_empty());
        let streams = b.data["streams"].as_array().unwrap();
        for kind in ["quantity", "category", "correlation", "workout"] {
            assert!(streams.iter().any(|s| s["kind"] == kind))
        }
        assert_eq!(
            streams[0]["identity_json"],
            r#"["quantity","HKQuantityTypeIdentifierHeartRate","count/min",null,"Sam’s Apple Watch","com.apple.health.7D1E0C52","12.1","Watch7,1","12.1.0","Apple Watch","Apple Inc.","Watch","Watch7,1",null,"12.1"]"#
        );
    }
    #[test]
    fn invalid_samples_are_not_echoed_and_newest_valid_value_wins() {
        let id = "0C0E6B0F-0B57-FF44-FE0B-7A2B1D0F6E03";
        let v = json!({"uuid":id,"kind":"quantity","type":"Test","source":0,"unit":"m","value":12,"start":"2024-02-29T00:00:00.123456789Z","timeZone":"bad zone","series":[[0,-1,2]]});
        let mut newer = v.clone();
        newer["value"] = json!(23);
        let mut bad = v.clone();
        bad["uuid"] = json!("private");
        let body = json!({"connectionId":id,"samples":[v,newer,bad],"sources":[{"name":"name","bundleId":"id"}],"deleted":[]});
        let b = prepare(body.as_object().unwrap()).unwrap();
        assert_eq!(b.data["samples"].as_array().unwrap().len(), 1);
        assert_eq!(
            b.data["samples"][0]["start_at"],
            "2024-02-29T00:00:00.123456Z"
        );
        assert_eq!(b.data["samples"][0]["value"], 23);
        assert_eq!(
            b.data["samples"][0]["details"]["trimmed"],
            json!(["series", "timeZone"])
        );
        assert_eq!(b.rejected[0]["uuid"], Value::Null);
        assert!(!json!(b.rejected).to_string().contains("private"));
    }
}
