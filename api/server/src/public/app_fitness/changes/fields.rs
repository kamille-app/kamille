//! Which field of a refused body is wrong. This only looks at a body that the drafts
//! did not take, so it never decides what is accepted. Each area says what it expects.
use super::*;
use crate::live_workout::exercise_id;

/// The path of the first wrong field, and what it must be.
pub(super) type Found<T = ()> = Result<T, (String, String)>;

/// Whether a field can be missing or `null`.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum May {
    BeNull,
    BeMissing,
    Neither,
}
pub(super) use May::*;

/// An object in the body, and the path to its fields.
pub(super) struct Part<'a>(pub(super) &'a Value, String);

impl<'a> Part<'a> {
    pub(super) fn whole_body(fields: &'a Value) -> Self {
        Self(fields, String::new())
    }
    /// The id of something new, which the app makes up.
    pub(super) fn new_id(&self) -> Found {
        self.is("id", Neither, "Expected a new UUID", |_| {
            drafts::new_id(self.0).is_some()
        })
    }
    pub(super) fn wrong<T>(&self, name: &str, must: impl Into<String>) -> Found<T> {
        Err((format!("{}{name}", self.1), must.into()))
    }
    /// The value, if there is one.
    pub(super) fn get(&self, name: &str, may: May) -> Found<Option<&'a Value>> {
        match self.0.get(name) {
            None if may != BeMissing => self.wrong(name, "is required"),
            Some(Value::Null) if may == Neither => self.wrong(name, "must not be null"),
            value => Ok(value.filter(|v| !v.is_null())),
        }
    }
    pub(super) fn is(
        &self,
        name: &str,
        may: May,
        must: &str,
        good: impl Fn(&Value) -> bool,
    ) -> Found {
        match self.get(name, may)? {
            Some(value) if !good(value) => self.wrong(name, must),
            _ => Ok(()),
        }
    }
    pub(super) fn whole(&self, name: &str, may: May, min: u32, max: u32) -> Found {
        let range = f64::from(min)..=f64::from(max);
        let must = format!("must be a whole number from {min} to {max}");
        self.is(name, may, &must, |v| {
            v.as_f64()
                .is_some_and(|n| n.fract() == 0. && range.contains(&n))
        })
    }
    /// The same where 3.0 is not taken for 3.
    pub(super) fn count(&self, name: &str, min: u32, max: u32) -> Found {
        self.whole(name, Neither, min, max)?;
        self.is(
            name,
            Neither,
            "must be written as a whole number",
            Value::is_u64,
        )
    }
    pub(super) fn text(&self, name: &str, may: May, max: usize) -> Found {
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
    pub(super) fn choice(&self, name: &str, of: &[&str]) -> Found {
        let must = format!("must be one of {}", of.join(", "));
        self.is(name, Neither, &must, |v| {
            v.as_str().is_some_and(|s| of.contains(&s))
        })
    }
    pub(super) fn exercise(&self, name: &str) -> Found {
        self.is(name, Neither, "must be the id of an exercise", |v| {
            v.as_str().and_then(exercise_id).is_some()
        })
    }
    pub(super) fn time(&self, name: &str, may: May, good: impl Fn(&str) -> bool) -> Found {
        self.is(
            name,
            may,
            "must be a time such as 2026-12-01T17:30:00.000Z",
            |v| v.as_str().is_some_and(&good),
        )
    }
    pub(super) fn part(&self, name: &str, may: May) -> Found<Option<Part<'a>>> {
        self.is(name, may, "must be an object", Value::is_object)?;
        Ok(self
            .get(name, may)?
            .map(|v| Part(v, format!("{}{name}.", self.1))))
    }
    pub(super) fn list(&self, name: &str, min: usize, max: usize) -> Found<Vec<Part<'a>>> {
        let Some(list) = self.get(name, Neither)?.and_then(Value::as_array) else {
            return self.wrong(name, "must be a list");
        };
        if !(min..=max).contains(&list.len()) {
            return self.wrong(name, format!("must have {min} to {max} items"));
        }
        let at = |(n, item)| Part(item, format!("{}{name}.{n}.", self.1));
        Ok(list.iter().enumerate().map(at).collect())
    }

    pub(super) fn amounts(&self, may: May) -> Found {
        self.is("weightKg", may, "must be a number from 0 to 1000", |v| {
            v.as_f64().is_some_and(|n| (0.0..=1000.0).contains(&n))
        })?;
        self.whole("reps", may, 0, 1000)?;
        self.whole("durationSeconds", may, 0, 86_400)?;
        self.whole("distanceMeters", may, 0, 200_000)
    }
    /// The exercises with their sets. `set` looks at what one kind of body has besides.
    pub(super) fn exercises(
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
}

/// The answer to a body that was refused already. `general` is the one without a field.
/// Call this only then: it does not decide what is accepted.
pub(super) fn refused(found: Found, general: &str) -> Response {
    match found {
        Err((path, must)) => invalid(true, &path, &must),
        Ok(()) => invalid(true, "", general),
    }
}

/// What the tests of the areas have in common.
#[cfg(test)]
pub(super) mod tests {
    use super::*;
    pub(in super::super) const ID: &str = "51b3e281-09e9-41e3-bfea-d28358f35e03";
    pub(in super::super) const TIME: &str = "2026-03-01T10:00:00.000Z";

    /// The amounts of a set, and what it has besides.
    pub(in super::super) fn amounts(more: Value) -> Value {
        let mut all = json!({"weightKg":20.5,"reps":8,"durationSeconds":null,"distanceMeters":0});
        all.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        all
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

    /// Puts something else in every place of a good body. `accepted` is what the code that
    /// saves it says. Every refused body has a field, and no accepted one.
    pub(in super::super) fn every_place(
        good: Value,
        accepted: impl Fn(&Value) -> bool,
        look: impl Fn(&Value) -> Found,
    ) {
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
        assert!(accepted(&good), "{good}");
        assert_eq!(look(&good), Ok(()), "{good}");
        let mut all = vec![];
        places(&good, "", &mut all);
        let mut refused = 0;
        for at in &all {
            for junk in &samples {
                let junk = junk.clone();
                let mut sent = good.clone();
                let what = format!("{at} {junk:?}");
                match junk {
                    Some(junk) => *sent.pointer_mut(at).unwrap() = junk,
                    None => {
                        let (parent, name) = at.rsplit_once('/').unwrap();
                        let Some(fields) = sent.pointer_mut(parent).unwrap().as_object_mut() else {
                            continue;
                        };
                        fields.remove(name);
                    }
                }
                let (taken, found) = (accepted(&sent), look(&sent));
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

    /// One more exercise or set than a body can have.
    pub(in super::super) fn too_many(
        good: Value,
        accepted: impl Fn(&Value) -> bool,
        look: impl Fn(&Value) -> Found,
    ) {
        let found = |change: &dyn Fn(&mut Value)| {
            let mut sent = good.clone();
            change(&mut sent);
            assert!(!accepted(&sent));
            look(&sent).unwrap_err()
        };
        assert_eq!(found(&|v| many(&mut v["exercises"], 41)).0, "exercises");
        assert_eq!(
            found(&|v| many(&mut v["exercises"][0]["sets"], 31)).0,
            "exercises.0.sets"
        );
        let all = found(&|v| {
            many(&mut v["exercises"][0]["sets"], 29);
            many(&mut v["exercises"], 7);
        });
        assert_eq!(all, is("exercises", "must have at most 200 sets in all"));
    }
    pub(in super::super) fn many(list: &mut Value, n: usize) {
        *list = json!(vec![list[0].clone(); n]);
    }
    pub(in super::super) fn is(path: &str, must: &str) -> (String, String) {
        (path.to_owned(), must.to_owned())
    }
}
