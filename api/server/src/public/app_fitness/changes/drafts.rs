//! Only submit canonical fields understood by the restricted write functions.
//! Other shapes are handled by the original domain validators before a change.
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

pub(super) fn exercise(op: Change, fields: &Value) -> Option<Value> {
    if op == RemoveExercise {
        return Some(json!({}));
    }
    let mut data = json!({"name":js_trim(fields["name"].as_str()?),"trackingType":fields["trackingType"].as_str()?,
        "equipment":fields["equipment"],"instructions":text(&fields["instructions"])?});
    if op == CreateExercise {
        data["id"] = json!(new_id(fields)?);
    } else {
        fields.get("equipment")?;
        fields.get("instructions")?;
    }
    let mut seen = std::collections::HashSet::new();
    for name in ["primaryMuscles", "secondaryMuscles"] {
        let muscles = fields[name].as_array()?;
        if muscles.len() > 8 {
            return None;
        }
        let mut kept = Vec::new();
        for muscle in muscles {
            let muscle = muscle.as_str()?;
            if seen.insert(muscle) {
                kept.push(muscle)
            }
        }
        data[name] = json!(kept)
    }
    Some(data)
}

pub(super) fn check(op: Change, fields: &Value) -> Option<Value> {
    if op == RemoveCheck {
        return Some(json!({}));
    }
    let mut data = json!({});
    if op == PostCheck {
        data["id"] = json!(new_id(fields)?);
        fields.get("date")?;
        fields.get("measurements")?;
    }
    // Supplying an empty photo list on PATCH removes the current photos.
    if let Some(files) = fields.get("photoIds") {
        let files = files.as_array()?;
        if files.len() > 6 {
            return None;
        }
        data["photos"] = json!(
            files
                .iter()
                .map(|item| parse_uuid(item.as_str()?))
                .collect::<Option<Vec<_>>>()?
        );
    }
    if let Some(day) = fields.get("date") {
        data["date"] = day.clone()
    }
    if op == PostCheck || fields.get("notes").is_some() {
        data["notes"] = text(&fields["notes"])?
    }
    if let Some(rows) = fields.get("measurements") {
        let rows = rows.as_array()?;
        if rows.len() > 20 {
            return None;
        }
        let mut values = Vec::new();
        let mut names = std::collections::HashSet::new();
        for row in rows {
            if !names.insert(js_trim(row["name"].as_str()?).to_lowercase()) {
                return None;
            }
            let value = row["value"].as_f64()?;
            if !(0.01..=99999.99).contains(&value) {
                return None;
            }
            values.push(json!({"name":js_trim(row["name"].as_str()?),"value":decimal(value)?,"kind":row["kind"].as_str()?,"unit":js_trim(row["unit"].as_str()?)}))
        }
        data["measurements"] = json!(values)
    }
    Some(data)
}

fn nullable<'a>(object: &'a Value, key: &str, create: bool) -> Option<&'a Value> {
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

pub(super) fn routine(op: Change, fields: &Value, params: &Value) -> Option<Value> {
    let create = op == CreateRoutine;
    let id = if create {
        new_id(fields)?
    } else {
        parse_uuid(params["id"].as_str()?)?
    };
    let mut exercises = Vec::new();
    for row in fields["exercises"].as_array()? {
        let sets = row["sets"]
            .as_array()?
            .iter()
            .map(|v| set(v, create))
            .collect::<Option<Vec<_>>>()?;
        exercises.push(
            json!({"exerciseId":parse_uuid(row["exerciseId"].as_str()?)?,
            "notes":text(nullable(row,"notes",create)?)?,
            "restSeconds":number(nullable(row,"restSeconds",create)?)?,
            "supersetId":number(nullable(row,"supersetGroup",create)?)?,
            "sets":sets}),
        );
    }
    let data = json!({"id":id,"name":js_trim(fields["name"].as_str()?),
        "notes":text(nullable(fields,"notes",create)?)?,"exercises":exercises});
    crate::routine_editor::draft(data.to_string().as_bytes())?;
    Some(data)
}

pub(super) fn workout(op: Change, fields: &Value, params: &Value) -> Option<Value> {
    let create = op == Log;
    let id = if create {
        new_id(fields)?
    } else {
        parse_uuid(params["id"].as_str()?)?
    };
    let stamp = fields["startedAt"].as_str()?;
    if !crate::workout_log::instant(stamp) {
        return None;
    }
    let title = js_trim(fields["title"].as_str()?);
    let notes = text(nullable(fields, "notes", create)?)?;
    if !create && (fields["notes"] != notes || fields["title"] != title) {
        return None;
    }
    let visibility = match fields["visibility"].as_str()? {
        "friends" => "followers",
        value @ ("private" | "public") => value,
        _ => return None,
    };
    let mut exercises = Vec::new();
    for exercise in fields["exercises"].as_array()? {
        let mut sets = Vec::new();
        for row in exercise["sets"].as_array()? {
            // Routine-only fields have no meaning on a logged set.
            let mut normalized = row.as_object()?.clone();
            normalized.insert("repRange".into(), Value::Null);
            let mut saved = set(&Value::Object(normalized), create)?;
            let item = saved.as_object_mut()?;
            item.remove("repRangeStart");
            item.remove("repRangeEnd");
            sets.push(saved);
        }
        exercises
            .push(json!({"exerciseId":parse_uuid(exercise["exerciseId"].as_str()?)?,"sets":sets}));
    }
    let duration = number(&fields["durationSeconds"])?;
    duration.as_u64()?;
    let workout = json!({"id":id,"title":title,"notes":notes,"visibility":visibility,
        "sport":fields["sport"].as_str()?,"startTime":stamp,"durationSec":duration,
        "distanceM":number(nullable(fields,"distanceMeters",create)?)?,
        "avgHr":number(nullable(fields,"averageHeartRateBpm",create)?)?,
        "exercises":exercises,"live":null});
    crate::workout_log::draft(
        if create { "create" } else { "update" },
        (!create).then_some(id),
        workout.to_string().as_bytes(),
    )?;
    let mut extras = json!({});
    for (name, key, min, max) in [
        ("elevationGainMeters", "elevationGainM", 0, 50000),
        ("caloriesKcal", "caloriesKcal", 0, 50000),
        ("maxHeartRateBpm", "maxHr", 1, 250),
        ("perceivedExertion", "rpe", 1, 10),
    ] {
        if let Some(raw) = fields.get(name) {
            let n = number(raw)?;
            if n.as_u64().is_some_and(|n| !(min..=max).contains(&n)) {
                return None;
            }
            extras[key] = n;
        }
    }
    Some(json!({"workout":workout,"extras":extras}))
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "51b3e281-09e9-41e3-bfea-d28358f35e03";

    #[test]
    fn workout_shape_preserves_visibility_and_explicit_nulls() {
        let mut body = json!({"id":ID,"title":"Test","sport":"walk","visibility":"friends","durationSeconds":120,
            "exercises":[],"startedAt":"2025-12-01T12:00:00.123Z","caloriesKcal":null,"maxHeartRateBpm":161});
        let draft = workout(Log, &body, &json!({})).unwrap();
        assert_eq!(draft["workout"]["visibility"], "followers");
        assert_eq!(draft["extras"], json!({"caloriesKcal":null,"maxHr":161}));
        assert!(workout(Edit, &body, &json!({"id":ID})).is_none());
        body["visibility"] = json!("followers");
        assert!(workout(Log, &body, &json!({})).is_none());
    }
    #[test]
    fn a_new_and_a_changed_workout_round_their_weights() {
        for op in [Log, Edit] {
            let set = json!({"kind":"working","weightKg":82.125,"reps":5,"durationSeconds":null,"distanceMeters":null});
            let body = json!({"id":ID,"title":"Lift","notes":null,"sport":"strength","visibility":"private",
                "durationSeconds":120,"distanceMeters":null,"averageHeartRateBpm":null,
                "exercises":[{"exerciseId":ID,"sets":[set]}],"startedAt":"2025-12-01T12:00:00.123Z"});
            let saved = workout(op, &body, &json!({"id":ID})).unwrap();
            let stored = &saved["workout"]["exercises"][0]["sets"][0]["weightKg"];
            assert_eq!(stored, "82.13", "{op:?}");
        }
    }
    #[test]
    fn a_new_and_a_changed_workout_keep_the_limits_of_the_extras() {
        let body = json!({"id":ID,"title":"Test","notes":null,"sport":"walk","visibility":"private",
            "durationSeconds":120,"distanceMeters":null,"averageHeartRateBpm":null,"exercises":[],
            "startedAt":"2025-12-01T12:00:00.123Z"});
        for op in [Log, Edit] {
            let with = |name: &str, value: Value| {
                let mut body = body.clone();
                body[name] = value;
                workout(op, &body, &json!({"id":ID}))
            };
            for (name, stored, low, high) in [
                ("elevationGainMeters", "elevationGainM", 0, 50_000),
                ("caloriesKcal", "caloriesKcal", 0, 50_000),
                ("maxHeartRateBpm", "maxHr", 1, 250),
                ("perceivedExertion", "rpe", 1, 10),
            ] {
                for value in [json!(low), json!(high), Value::Null] {
                    let saved = with(name, value.clone()).unwrap();
                    assert_eq!(saved["extras"], json!({stored:value}));
                }
                for value in [json!(low - 1), json!(high + 1), json!(1.5), json!("1")] {
                    assert!(with(name, value).is_none(), "{name}");
                }
            }
            assert!(with("durationSeconds", Value::Null).is_none());
        }
    }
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
    #[test]
    fn exercise_ownership_fields_are_never_forwarded() {
        let input = json!({"id":ID,"userId":"another","name":" Test ","trackingType":"duration",
            "primaryMuscles":["neck","neck"],"secondaryMuscles":["neck","back"],"instructions":"  "});
        let data = exercise(CreateExercise, &input).unwrap();
        assert_eq!(
            data,
            json!({"name":"Test","id":ID,"trackingType":"duration","equipment":null,"instructions":null,
            "primaryMuscles":["neck"],"secondaryMuscles":["back"]})
        );
        assert!(exercise(EditExercise, &input).is_none());
    }
    #[test]
    fn checkin_units_and_photo_edit_semantics() {
        let data = json!({"measurements":[{"kind":"weight","value":64.125,"unit":"kg","name":" Weight "}],"notes":"   "});
        let saved = check(PatchCheck, &data).unwrap();
        assert_eq!(saved["measurements"][0]["value"], "64.13");
        assert_eq!(saved["notes"], Value::Null);
        assert!(saved.get("date").is_none());
        assert_eq!(
            check(PatchCheck, &json!({"photoIds":[]})),
            Some(json!({"photos":[]}))
        );
        assert!(check(PatchCheck, &json!({"photoIds":vec![ID;7]})).is_none());
        let twice = json!({"measurements":[data["measurements"][0],data["measurements"][0]]});
        assert!(check(PatchCheck, &twice).is_none());
        assert!(check(PostCheck, &data).is_none());
    }
    #[test]
    fn routine_replacement_keeps_nullable_fields_explicit() {
        let mut data = json!({"id":ID,"name":" Session ","exercises":[{"exerciseId":ID,
            "sets":[{"kind":"working","weightKg":12.125,"repRange":{"min":3,"max":6}}]}]});
        let draft = routine(CreateRoutine, &data, &json!({})).unwrap();
        let item = &draft["exercises"][0]["sets"][0];
        assert_eq!(item["weightKg"], "12.13");
        assert_eq!(item["setType"], Value::Null);
        assert_eq!(item["repRangeStart"], 3);
        assert!(routine(EditRoutine, &data, &json!({"id":ID})).is_none());
        data["exercises"][0]["sets"][0]["repRange"]["min"] = json!(7);
        assert!(routine(CreateRoutine, &data, &json!({})).is_none());
    }
}
