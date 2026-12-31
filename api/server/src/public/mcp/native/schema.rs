//! Only schemas embedded in the server can reach this validator. Keep fields
//! from the schema exclusively, matching the connector's stripped objects.
use super::*;
use regex::Regex;
static PATTERNS: LazyLock<HashMap<String, Regex>> = LazyLock::new(|| {
    fn collect(v: &Value, out: &mut HashMap<String, Regex>) {
        if let Some(pattern) = v["pattern"].as_str() {
            out.entry(pattern.to_owned())
                .or_insert_with(|| Regex::new(&pattern.replace(r"\d", "[0-9]")).unwrap());
        }
        if let Some(o) = v.as_object() {
            for child in o.values() {
                collect(child, out)
            }
        }
        if let Some(a) = v.as_array() {
            for child in a {
                collect(child, out)
            }
        }
    }
    let mut patterns = HashMap::new();
    collect(&CATALOG, &mut patterns);
    patterns
});
fn size(d: &Value, n: usize, min: &str, max: &str) -> bool {
    n as u64 >= d[min].as_u64().unwrap_or_default()
        && n as u64 <= d[max].as_u64().unwrap_or(u64::MAX)
}
pub(super) fn input(d: &Value, v: &Value) -> Option<Value> {
    if let Some(any) = d["anyOf"].as_array() {
        return any.iter().find_map(|t| input(t, v));
    }
    if let Some(choices) = d["enum"].as_array() {
        return choices.contains(v).then(|| v.clone());
    }
    match d["type"].as_str()? {
        "object" => {
            let fields = v.as_object()?;
            if d["required"].as_array().is_some_and(|required| {
                required
                    .iter()
                    .any(|k| !fields.contains_key(k.as_str().unwrap()))
            }) {
                return None;
            }
            let mut out = json!({});
            for (k, child) in d["properties"].as_object()? {
                if let Some(value) = fields.get(k) {
                    out[k] = input(child, value)?;
                }
            }
            Some(out)
        }
        "array" => {
            let a = v.as_array()?;
            size(d, a.len(), "minItems", "maxItems").then_some(())?;
            a.iter()
                .map(|value| input(&d["items"], value))
                .collect::<Option<Vec<Value>>>()
                .map(Value::Array)
        }
        "integer" | "number" => {
            let n = v.as_f64()?;
            if d["minimum"].as_f64().is_some_and(|min| n < min)
                || d["exclusiveMinimum"].as_f64().is_some_and(|min| n <= min)
                || d["maximum"].as_f64().is_some_and(|max| n > max)
            {
                return None;
            }
            if d["type"] == "integer" {
                return (n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.)
                    .then(|| json!(n as i64));
            }
            Some(v.clone())
        }
        "string" => {
            let text = v.as_str()?;
            if d["format"] == "uuid" {
                crate::parse_uuid(text)?;
            }
            if let Some(p) = d["pattern"].as_str()
                && !PATTERNS.get(p)?.is_match(text)
            {
                return None;
            }
            size(d, text.encode_utf16().count(), "minLength", "maxLength").then(|| v.clone())
        }
        "null" if v.is_null() => Some(Value::Null),
        "boolean" if v.is_boolean() => Some(v.clone()),
        _ => None,
    }
}
