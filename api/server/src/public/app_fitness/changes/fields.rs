//! Which field of a refused workout or routine is wrong. This only looks at a body
//! that the drafts did not take, so it never decides what is accepted.
use super::*;
use crate::live_workout::exercise_id;

/// The path of the first wrong field, and what it must be.
type Found<T = ()> = Result<T, (String, String)>;

/// Whether a field can be missing or `null`.
#[derive(Clone, Copy, PartialEq)]
enum May {
    BeNull,
    BeMissing,
    Neither,
}
use May::*;

/// An object in the body, and the path to its fields.
struct Part<'a>(&'a Value, String);

impl<'a> Part<'a> {
    fn wrong<T>(&self, name: &str, must: impl Into<String>) -> Found<T> {
        Err((format!("{}{name}", self.1), must.into()))
    }
    /// The value, if there is one.
    fn get(&self, name: &str, may: May) -> Found<Option<&'a Value>> {
        match self.0.get(name) {
            None if may != BeMissing => self.wrong(name, "is required"),
            Some(Value::Null) if may == Neither => self.wrong(name, "must not be null"),
            value => Ok(value.filter(|v| !v.is_null())),
        }
    }
    fn is(&self, name: &str, may: May, must: &str, good: impl Fn(&Value) -> bool) -> Found {
        match self.get(name, may)? {
            Some(value) if !good(value) => self.wrong(name, must),
            _ => Ok(()),
        }
    }
    fn whole(&self, name: &str, may: May, min: u32, max: u32) -> Found {
        let range = f64::from(min)..=f64::from(max);
        let must = format!("must be a whole number from {min} to {max}");
        self.is(name, may, &must, |v| {
            v.as_f64()
                .is_some_and(|n| n.fract() == 0. && range.contains(&n))
        })
    }
    /// The same where 3.0 is not taken for 3.
    fn count(&self, name: &str, min: u32, max: u32) -> Found {
        self.whole(name, Neither, min, max)?;
        self.is(
            name,
            Neither,
            "must be written as a whole number",
            Value::is_u64,
        )
    }
    fn text(&self, name: &str, may: May, max: usize) -> Found {
        let must = match may {
            Neither => format!("must be 1 to {max} characters"),
            _ => format!("must be at most {max} characters"),
        };
        self.is(name, may, &must, |v| {
            v.as_str().map(js_trim).is_some_and(|s| {
                s.encode_utf16().count() <= max && (may != Neither || !s.is_empty())
            })
        })
    }
    fn choice(&self, name: &str, of: &[&str]) -> Found {
        let must = format!("must be one of {}", of.join(", "));
        self.is(name, Neither, &must, |v| {
            v.as_str().is_some_and(|s| of.contains(&s))
        })
    }
    fn exercise(&self, name: &str) -> Found {
        self.is(name, Neither, "must be the id of an exercise", |v| {
            v.as_str().and_then(exercise_id).is_some()
        })
    }
    fn time(&self, name: &str, may: May, good: impl Fn(&str) -> bool) -> Found {
        self.is(
            name,
            may,
            "must be a time such as 2026-12-01T17:30:00.000Z",
            |v| v.as_str().is_some_and(&good),
        )
    }
    fn part(&self, name: &str, may: May) -> Found<Option<Part<'a>>> {
        self.is(name, may, "must be an object", Value::is_object)?;
        Ok(self
            .get(name, may)?
            .map(|v| Part(v, format!("{}{name}.", self.1))))
    }
    fn list(&self, name: &str, min: usize, max: usize) -> Found<Vec<Part<'a>>> {
        let Some(list) = self.get(name, Neither)?.and_then(Value::as_array) else {
            return self.wrong(name, "must be a list");
        };
        if !(min..=max).contains(&list.len()) {
            return self.wrong(name, format!("must have {min} to {max} items"));
        }
        let at = |(n, item)| Part(item, format!("{}{name}.{n}.", self.1));
        Ok(list.iter().enumerate().map(at).collect())
    }

    fn amounts(&self, may: May) -> Found {
        self.is("weightKg", may, "must be a number from 0 to 1000", |v| {
            v.as_f64().is_some_and(|n| (0.0..=1000.0).contains(&n))
        })?;
        self.whole("reps", may, 0, 1000)?;
        self.whole("durationSeconds", may, 0, 86_400)?;
        self.whole("distanceMeters", may, 0, 200_000)
    }
    /// The exercises with their sets. `set` looks at what one kind of body has besides.
    fn exercises(
        &self,
        (least, sets): (usize, usize),
        may: May,
        exercise: impl Fn(&Self) -> Found,
        set: impl Fn(&Self) -> Found,
    ) -> Found {
        let mut all = 0;
        for row in self.list("exercises", least, 40)? {
            row.exercise("exerciseId")?;
            exercise(&row)?;
            for item in row.list("sets", sets, 30)? {
                item.choice("kind", &["working", "warmup", "dropset", "failure"])?;
                item.amounts(may)?;
                set(&item)?;
                all += 1;
            }
        }
        if all > 200 {
            return self.wrong("exercises", "must have at most 200 sets in all");
        }
        Ok(())
    }

    fn workout(&self, create: bool) -> Found {
        let may = if create { BeMissing } else { BeNull };
        self.choice(
            "sport",
            &["run", "ride", "walk", "hike", "strength", "other"],
        )?;
        self.text("title", Neither, 200)?;
        self.text("notes", may, 4000)?;
        self.time("startedAt", Neither, crate::workout_log::instant)?;
        self.whole("durationSeconds", Neither, 1, 172_800)?;
        self.choice("visibility", &["public", "friends", "private"])?;
        let strength = self.0["sport"] == "strength";
        for (name, min, max) in [
            ("distanceMeters", 0, 500_000),
            ("averageHeartRateBpm", 1, 250),
        ] {
            self.whole(name, may, min, max)?;
            if strength && !self.0[name].is_null() {
                return self.wrong(name, "must be null for strength");
            }
        }
        for (name, min, max) in [
            ("elevationGainMeters", 0, 50_000),
            ("caloriesKcal", 0, 50_000),
            ("maxHeartRateBpm", 1, 250),
            ("perceivedExertion", 1, 10),
        ] {
            self.whole(name, BeMissing, min, max)?;
        }
        if !strength {
            return self.is("exercises", Neither, "must be empty for this sport", |v| {
                v.as_array().is_some_and(Vec::is_empty)
            });
        }
        let least = usize::from(create);
        self.exercises((least, 1), may, |_| Ok(()), |_| Ok(()))
    }

    fn routine(&self, create: bool) -> Found {
        let may = if create { BeMissing } else { BeNull };
        self.text("name", Neither, 200)?;
        self.text("notes", may, 4000)?;
        let exercise = |row: &Self| {
            row.text("notes", may, 4000)?;
            row.whole("restSeconds", may, 0, 86_400)?;
            row.whole("supersetGroup", may, 0, 999)
        };
        self.exercises((0, 0), may, exercise, |set| {
            let Some(range) = set.part("repRange", may)? else {
                return Ok(());
            };
            range.whole("min", Neither, 0, 1000)?;
            range.whole("max", Neither, 0, 1000)?;
            if range.0["min"].as_f64() > range.0["max"].as_f64() {
                return range.wrong("min", "must be at most max");
            }
            Ok(())
        })
    }

    fn live(&self, finish: bool) -> Found {
        let time = |s: &str| live::stamp(&json!(s)).is_some();
        let key = |part: &Self, name: &str, may: May| {
            part.is(name, may, "must be 1 to 80 characters", |v| {
                v.as_str()
                    .is_some_and(|s| (1..=80).contains(&s.encode_utf16().count()))
            })
        };
        // The keys of a list name its items.
        let twice = |list: Vec<Self>| {
            let mut seen = std::collections::HashSet::new();
            match list
                .iter()
                .find(|p| !seen.insert(p.0["key"].as_str().map(str::to_lowercase)))
            {
                Some(part) => part.wrong("key", "must not be there twice"),
                None => Ok(()),
            }
        };
        self.count("version", 1, i32::MAX as u32)?;
        self.text("title", Neither, 200)?;
        self.text("notes", BeNull, 4000)?;
        self.whole("defaultRestSeconds", BeNull, 15, 900)?;
        self.text("notice", BeNull, 240)?;
        if let Some(rest) = self.part("rest", BeNull)? {
            rest.time("startedAt", BeNull, time)?;
            rest.time("endsAt", Neither, time)?;
            rest.count("durationSeconds", 0, 86_400)?;
            rest.text("exerciseKey", BeNull, 80)?;
        }
        let exercise = |row: &Self| {
            key(row, "key", Neither)?;
            row.whole("restSeconds", BeNull, 0, 86_400)
        };
        self.exercises((0, 0), BeNull, exercise, |set| {
            key(set, "key", Neither)?;
            set.is(
                "completed",
                Neither,
                "must be true or false",
                Value::is_boolean,
            )?;
            set.time("completedAt", BeNull, time)?;
            match set.part("planned", Neither)? {
                Some(planned) => planned.amounts(BeNull),
                None => Ok(()),
            }
        })?;
        twice(self.list("exercises", 0, 40)?)?;
        for row in self.list("exercises", 0, 40)? {
            twice(row.list("sets", 0, 30)?)?;
        }
        if finish {
            self.time("endedAt", Neither, time)?;
            self.choice("visibility", &["public", "friends", "private"])?;
            // It can be missing, but not null.
            if self.0.get("workoutId").is_some() {
                self.is("workoutId", Neither, "must be a UUID", |v| {
                    v.as_str().and_then(parse_uuid).is_some()
                })?;
            }
        }
        Ok(())
    }
}

/// The answer to a body that was refused already. `general` is the one without a field.
/// Call this only then: it does not decide what is accepted.
pub(super) fn refused(op: Change, fields: &Value, general: &str) -> Response {
    match look(op, fields) {
        Err((path, must)) => invalid(true, &path, &must),
        Ok(()) => invalid(true, "", general),
    }
}

fn look(op: Change, fields: &Value) -> Found {
    let body = Part(fields, String::new());
    if matches!(op, Log | CreateRoutine | Start | Duplicate | Convert) {
        body.is("id", Neither, "Expected a new UUID", |_| {
            drafts::new_id(fields).is_some()
        })?;
    }
    match op {
        Log | Edit => body.workout(op == Log),
        CreateRoutine | EditRoutine => body.routine(op == CreateRoutine),
        Save | Finish => body.live(op == Finish),
        Start => {
            body.time("startedAt", Neither, |s| live::stamp(&json!(s)).is_some())?;
            body.is("routineId", BeMissing, "must be the id of a routine", |v| {
                v.as_str().and_then(parse_uuid).is_some()
            })
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "51b3e281-09e9-41e3-bfea-d28358f35e03";
    const TIME: &str = "2026-03-01T10:00:00.000Z";

    fn amounts(more: Value) -> Value {
        let mut all = json!({"weightKg":20.5,"reps":8,"durationSeconds":null,"distanceMeters":0});
        all.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        all
    }
    fn body(op: Change) -> Value {
        let set = |more| amounts(more);
        match op {
            Log | Edit => {
                json!({"id":ID,"title":"Lift","notes":"Good","sport":"strength","visibility":"friends",
                "startedAt":TIME,"durationSeconds":900,"distanceMeters":null,"averageHeartRateBpm":null,
                "elevationGainMeters":5,"caloriesKcal":null,"maxHeartRateBpm":150,"perceivedExertion":6,
                "exercises":[{"exerciseId":ID,"sets":[set(json!({"kind":"warmup"})),set(json!({"kind":"working"}))]}]})
            }
            CreateRoutine | EditRoutine => {
                json!({"id":ID,"name":"Push","notes":null,"exercises":[{"exerciseId":ID,
                "notes":"Slow","restSeconds":90,"supersetGroup":0,
                "sets":[set(json!({"kind":"failure","repRange":{"min":4,"max":6}}))]}]})
            }
            _ => {
                json!({"id":ID,"startedAt":TIME,"version":3,"title":"Push","notes":null,"defaultRestSeconds":90,"notice":"Added",
                "rest":{"startedAt":TIME,"endsAt":TIME,"durationSeconds":60,"exerciseKey":"a"},
                "endedAt":TIME,"visibility":"public","workoutId":ID,
                "exercises":[{"key":"a","exerciseId":ID,"restSeconds":null,
                    "sets":[set(json!({"key":"b","kind":"dropset","completed":true,"completedAt":TIME,"planned":amounts(json!({}))}))]}]})
            }
        }
    }
    /// What the code that saves it says.
    fn accepted(op: Change, body: &Value) -> bool {
        let id = json!({"id":ID});
        match op {
            Log => drafts::workout(op, body, &id).is_some(),
            Edit => {
                edit::prepare(parse_uuid(ID).unwrap(), body, &json!({"sport":"strength"})).is_ok()
            }
            CreateRoutine | EditRoutine => drafts::routine(op, body, &id).is_some(),
            _ => (|| {
                crate::live_editor::valid_draft(&json!({"title":js_trim(body["title"].as_str()?),
                    "notes":drafts::text(body.get("notes")?)?,"version":body["version"],
                    "clientId":"api-v1:1","document":live::doc(body)?}))
            })()
            .is_some(),
        }
    }
    /// The address of every value in a body, as a JSON pointer.
    fn places(value: &Value, at: &str, all: &mut Vec<String>) {
        let inner: Vec<_> = match value {
            Value::Object(fields) => fields.iter().map(|(k, v)| (k.clone(), v)).collect(),
            Value::Array(items) => items
                .iter()
                .enumerate()
                .map(|(n, v)| (n.to_string(), v))
                .collect(),
            _ => vec![],
        };
        for (name, value) in inner {
            let at = format!("{at}/{name}");
            all.push(at.clone());
            places(value, &at, all);
        }
    }

    #[test]
    fn every_refused_body_has_a_field_and_no_accepted_one() {
        let mut samples = vec![
            None,
            Some(json!(null)),
            Some(json!("")),
            Some(json!("  ")),
            Some(json!("x")),
            Some(json!("x".repeat(4001))),
            Some(json!(-1)),
            Some(json!(0)),
            Some(json!(1.5)),
            Some(json!(2.125)),
            Some(json!(700)),
            Some(json!(1001)),
            Some(json!(1e9)),
            Some(json!(true)),
            Some(json!([])),
            Some(json!({})),
            Some(json!(TIME)),
            Some(json!(ID)),
            Some(json!("strength")),
            Some(json!("run")),
            Some(json!(3.0)),
        ];
        // Each limit of a number and the next one, so that none can move alone. The first
        // is a lower one. Then the same for the length of a text.
        let largest = i64::from(i32::MAX);
        for limit in [
            15, 10, 250, 900, 999, 1000, 50_000, 86_400, 172_800, 200_000, 500_000, largest,
        ] {
            samples.extend([limit - 1, limit, limit + 1].map(|n| Some(json!(n))));
        }
        samples.extend([Some(json!(1)), Some(json!(1000.01))]);
        for limit in [80, 200, 240, 4000] {
            samples.extend([limit, limit + 1].map(|n| Some(json!("x".repeat(n)))));
        }
        // Only a workout that is not strength has a distance and a heart rate.
        let walk = |op| {
            let mut walk = body(op);
            walk["sport"] = json!("walk");
            walk["distanceMeters"] = json!(5000);
            walk["averageHeartRateBpm"] = json!(120);
            walk["exercises"] = json!([]);
            (op, walk)
        };
        let bodies = [Log, Edit, CreateRoutine, EditRoutine, Save].map(|op| (op, body(op)));
        for (op, good) in bodies.into_iter().chain([walk(Log), walk(Edit)]) {
            assert!(accepted(op, &good), "{op:?}");
            assert_eq!(look(op, &good), Ok(()), "{op:?}");
            let mut all = vec![];
            places(&good, "", &mut all);
            let mut refused = 0;
            for at in &all {
                for junk in &samples {
                    let junk = junk.clone();
                    let mut sent = good.clone();
                    let what = format!("{op:?} {at} {junk:?}");
                    match junk {
                        Some(junk) => *sent.pointer_mut(at).unwrap() = junk,
                        None => {
                            let (parent, name) = at.rsplit_once('/').unwrap();
                            let Some(fields) = sent.pointer_mut(parent).unwrap().as_object_mut()
                            else {
                                continue;
                            };
                            fields.remove(name);
                        }
                    }
                    let (taken, found) = (accepted(op, &sent), look(op, &sent));
                    let Err((path, _)) = found else {
                        assert!(taken, "{what} has no field");
                        continue;
                    };
                    assert!(!taken, "{what} is accepted, but {path} is wrong");
                    refused += 1;
                    let changed = at[1..].replace('/', ".");
                    // The sport decides about the exercises, and the lower end is named
                    // for a range that is upside down.
                    let near = path.starts_with(&changed)
                        || changed.starts_with(&path)
                        || (changed == "sport" && matches!(&*path, "exercises" | "distanceMeters"))
                        || (changed.ends_with("max") && path.ends_with("min"));
                    assert!(near, "{what}: {path}");
                }
            }
            assert!(refused > 300);
        }
    }

    #[test]
    fn rules_about_more_than_one_field() {
        let found = |op, change: &dyn Fn(&mut Value)| {
            let mut sent = body(op);
            change(&mut sent);
            assert!(matches!(op, Finish | Start | Convert) || !accepted(op, &sent));
            look(op, &sent).unwrap_err()
        };
        let many = |list: &mut Value, n: usize| *list = json!(vec![list[0].clone(); n]);
        let is = |path: &str, must: &str| (path.to_owned(), must.to_owned());
        for op in [Log, Edit, CreateRoutine, EditRoutine, Save] {
            assert_eq!(found(op, &|v| many(&mut v["exercises"], 41)).0, "exercises");
            assert_eq!(
                found(op, &|v| many(&mut v["exercises"][0]["sets"], 31)).0,
                "exercises.0.sets"
            );
            let all = found(op, &|v| {
                many(&mut v["exercises"][0]["sets"], 29);
                many(&mut v["exercises"], 7);
            });
            assert_eq!(all, is("exercises", "must have at most 200 sets in all"));
        }
        let twice = is("exercises.1.key", "must not be there twice");
        assert_eq!(found(Save, &|v| many(&mut v["exercises"], 2)), twice);
        let twice = is("exercises.0.sets.1.key", "must not be there twice");
        assert_eq!(
            found(Save, &|v| many(&mut v["exercises"][0]["sets"], 2)),
            twice
        );
        let none = is("distanceMeters", "must be null for strength");
        assert_eq!(found(Log, &|v| v["distanceMeters"] = json!(5)), none);
        for (op, field) in [
            (Finish, "endedAt"),
            (Finish, "visibility"),
            (Finish, "workoutId"),
            (Start, "id"),
            (Start, "startedAt"),
            (Start, "routineId"),
            (Convert, "id"),
        ] {
            let path = found(op, &|v| v[field] = json!("x"));
            assert_eq!(path.0, field);
        }
        let null = found(Finish, &|v| v["workoutId"] = Value::Null);
        assert_eq!(null, is("workoutId", "must not be null"));
        let mut sent = body(Finish);
        sent.as_object_mut().unwrap().remove("workoutId");
        assert_eq!(look(Finish, &sent), Ok(()));
    }

    #[test]
    fn what_stays_as_it_was_is_not_wrong() {
        let mut before = body(Edit);
        before["distanceMeters"] = json!(7);
        before["title"] = Value::Null;
        let mut sent = before.clone();
        before["exercises"] = json!([]);
        sent["caloriesKcal"] = json!(-1);
        let id = parse_uuid(ID).unwrap();
        let refused = edit::prepare(id, &sent, &before).unwrap_err();
        assert_eq!(look(Edit, &refused).unwrap_err().0, "caloriesKcal");
        sent["distanceMeters"] = json!(8);
        let refused = edit::prepare(id, &sent, &before).unwrap_err();
        assert_eq!(look(Edit, &refused).unwrap_err().0, "distanceMeters");
    }
}
