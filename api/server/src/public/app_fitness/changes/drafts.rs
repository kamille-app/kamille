//! What the drafts of several areas have in common. Only submit canonical fields
//! understood by the restricted write functions.
use super::*;

pub(super) fn new_id(fields: &Value) -> Option<Uuid> {
    parse_uuid(fields["id"].as_str()?).filter(|id| id.get_version_num() == 4)
}

pub(super) fn text(raw: &Value) -> Option<Value> {
    if raw.is_null() {
        return Some(Value::Null);
    }
    let trimmed = js_trim(raw.as_str()?);
    Some(if trimmed.is_empty() {
        Value::Null
    } else {
        json!(trimmed)
    })
}

pub(super) fn nullable<'a>(object: &'a Value, key: &str, create: bool) -> Option<&'a Value> {
    if create {
        Some(&object[key])
    } else {
        object.get(key)
    }
}

pub(super) fn number(v: &Value) -> Option<Value> {
    if v.is_null() {
        return Some(Value::Null);
    }
    let n = v.as_f64()?;
    (n.fract() == 0. && (0.0..=500000.0).contains(&n)).then(|| json!(n as u32))
}

pub(super) fn set(value: &Value, create: bool) -> Option<Value> {
    let kind = match value["kind"].as_str()? {
        "working" => Value::Null,
        v @ ("warmup" | "dropset" | "failure") => json!(v),
        _ => return None,
    };
    let weight = nullable(value, "weightKg", create)?;
    let kg = if weight.is_null() {
        None
    } else {
        let n = weight.as_f64()?;
        if !(0.0..=1000.0).contains(&n) {
            return None;
        }
        Some(decimal(n)?)
    };
    let range = nullable(value, "repRange", create)?;
    let (min, max) = if range.is_null() {
        (Value::Null, Value::Null)
    } else {
        range["min"].as_f64()?;
        range["max"].as_f64()?;
        (number(&range["min"])?, number(&range["max"])?)
    };
    Some(json!({
        "setType":kind,"weightKg":kg,"repRangeStart":min,"repRangeEnd":max,
        "reps":number(nullable(value,"reps",create)?)?,
        "durationSec":number(nullable(value,"durationSeconds",create)?)?,
        "distanceM":number(nullable(value,"distanceMeters",create)?)?
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "51b3e281-09e9-41e3-bfea-d28358f35e03";

    #[test]
    fn new_things_take_only_random_ids() {
        let new = |id: &str| new_id(&json!({"id":id}));
        assert_eq!(new(ID), parse_uuid(ID));
        let derived = ID.replace("-41e3", "-51e3");
        for bad in [&*derived, "", &Uuid::nil().to_string()] {
            assert!(new(bad).is_none());
        }
        assert!(new_id(&json!({})).is_none());
    }
}
