//! Workouts in the app that are over.
use super::*;
use crate::app_fitness::{self, Change as Write};
use fields::{BeMissing, BeNull, Found, Neither, Part};

mod edit;
mod refresh;

#[derive(Clone, Copy, PartialEq)]
enum Change {
    Log,
    Edit,
    Remove,
    Retry,
    Convert,
}
use Change::*;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/fitness/workouts",
            post(|asked: Asked<true, true>| change(asked, Log)),
        )
        .route(
            "/api/v1/fitness/workouts/{id}",
            put(|asked: Asked<true, true>| change(asked, Edit)),
        )
        .route(
            "/api/v1/fitness/workouts/{id}",
            delete(|asked: Asked<true, false>| change(asked, Remove)),
        )
        .route(
            "/api/v1/fitness/workouts/{id}/refresh",
            post(refresh::refresh),
        )
        .route(
            "/api/v1/fitness/workouts/{id}/retry-hevy-export",
            post(|asked: Asked<true, false>| change(asked, Retry)),
        )
        .route(
            "/api/v1/fitness/workouts/{id}/save-as-routine",
            post(|asked: Asked<true, true>| change(asked, Convert)),
        )
}

async fn change<const BODY: bool>(asked: Asked<true, BODY>, op: Change) -> Response {
    let receipt = match op {
        Log => log(&asked).await,
        Edit => edit::edit(&asked).await,
        Remove => remove(&asked).await,
        Retry => retry(&asked).await,
        Convert => convert(&asked).await,
    };
    let receipt = match receipt {
        Ok(receipt) => receipt,
        Err(refused) => return again(refused),
    };
    if receipt.export {
        // The export record is durable. This nudges the normal worker;
        // failure to schedule a prompt drain cannot undo the change.
        if let Some(id) = receipt.id
            && let Ok(mut db) = asked.writer.acquire().await
        {
            use crate::public::fitness::effects::job;
            let _ = job(&mut db, &asked.user.id, Some(id), "hevy").await;
        }
    }
    again(match op {
        Remove => saved(&receipt, StatusCode::NO_CONTENT.into_response()),
        Convert => routines::show(&asked, &receipt).await,
        Log | Edit | Retry => saved(&receipt, show(&asked, receipt.id).await),
    })
}

pub(super) fn missing() -> Response {
    crate::not_found("Workout not found.")
}

fn imported() -> Response {
    problem(
        StatusCode::FORBIDDEN,
        "forbidden",
        "Imported workouts can't be changed.",
    )
}

fn without_a_value() -> Response {
    invalid(true, "exercises", "Add at least one set with a value.")
}

/// The workout as the app reads it.
pub(super) async fn show<const BODY: bool>(
    asked: &Asked<true, BODY>,
    id: Option<Uuid>,
) -> Response {
    let Some(id) = id else {
        return failed();
    };
    let Ok(uri) = format!("/api/v1/fitness/workouts/{id}").parse() else {
        return failed();
    };
    crate::public::fitness::details::mobile(
        State(asked.reader.clone()),
        Extension(Writer(Some(asked.writer.clone()))),
        Extension(asked.user.clone()),
        Path(id.to_string()),
        uri,
        axum::extract::Query(vec![]),
    )
    .await
    .into_response()
}

async fn log<const BODY: bool>(asked: &Asked<true, BODY>) -> Result<Receipt, Response> {
    let (key, hash) = asked.key()?;
    let fields = refusal::dated(&asked.fields(), refusal::clock(&asked.writer).await?)?;
    let (workout, extras) = draft(&fields, None).ok_or_else(|| {
        fields::refused(
            look(true, &Part::whole_body(&fields)),
            "Invalid fitness data",
        )
    })?;
    let write = Write::Log { workout, extras };
    match app_fitness::write(&asked.writer, asked.write(), write, key, hash).await {
        Ok(receipt) => Ok(receipt),
        Err(Refused::Unexplained) => {
            let exercise = refusal::unavailable_exercise(asked, &fields, None).await;
            Err(exercise.unwrap_or_else(without_a_value))
        }
        Err(reason) => Err(because(reason, missing)),
    }
}

async fn retry<const BODY: bool>(asked: &Asked<true, BODY>) -> Result<Receipt, Response> {
    let (key, hash) = asked.key()?;
    if asked.id().is_none() {
        return Err(missing());
    }
    let write = Write::Retry(asked.plain_id().ok_or_else(bad)?);
    app_fitness::write(&asked.writer, asked.write(), write, key, hash)
        .await
        .map_err(|reason| match reason {
            Refused::Unexplained => bad(),
            _ => because(reason, missing),
        })
}

async fn remove<const BODY: bool>(asked: &Asked<true, BODY>) -> Result<Receipt, Response> {
    let action = action::Action {
        name: "delete",
        target: asked.id().ok_or_else(missing)?,
        source: None,
        started: None,
    };
    action::run(asked, action, |code| match code {
        "not_found" => Some(missing()),
        "imported" => Some(imported()),
        _ => None,
    })
    .await
}

/// Makes a routine from a workout.
async fn convert<const BODY: bool>(asked: &Asked<true, BODY>) -> Result<Receipt, Response> {
    let fields = asked.fields();
    let found = Part::whole_body(&fields).new_id();
    let target =
        drafts::new_id(&fields).ok_or_else(|| fields::refused(found, "Invalid workout data"))?;
    let action = action::Action {
        name: "convert",
        target,
        source: Some(asked.id().ok_or_else(missing)?),
        started: None,
    };
    action::run(asked, action, |code| match code {
        "not_found" | "workout_not_found" => Some(missing()),
        "not_strength" => Some(invalid(
            true,
            "workout",
            "Only strength workouts can be saved as routines.",
        )),
        "too_large" => Some(action::too_large()),
        _ => None,
    })
    .await
}

/// The workout in the form of the website, and what only the app sends of it.
/// `target` is the workout that is changed, and a new one has none.
fn draft(fields: &Value, target: Option<Uuid>) -> Option<(Value, Value)> {
    let create = target.is_none();
    let id = target.or_else(|| drafts::new_id(fields))?;
    let stamp = fields["startedAt"].as_str()?;
    if !crate::workout_log::instant(stamp) {
        return None;
    }
    let title = js_trim(fields["title"].as_str()?);
    let notes = drafts::text(drafts::nullable(fields, "notes", create)?)?;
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
            let mut saved = drafts::set(&Value::Object(normalized), create)?;
            let item = saved.as_object_mut()?;
            item.remove("repRangeStart");
            item.remove("repRangeEnd");
            sets.push(saved);
        }
        exercises
            .push(json!({"exerciseId":parse_uuid(exercise["exerciseId"].as_str()?)?,"sets":sets}));
    }
    let duration = drafts::number(&fields["durationSeconds"])?;
    duration.as_u64()?;
    let workout = json!({"id":id,"title":title,"notes":notes,"visibility":visibility,
        "sport":fields["sport"].as_str()?,"startTime":stamp,"durationSec":duration,
        "distanceM":drafts::number(drafts::nullable(fields,"distanceMeters",create)?)?,
        "avgHr":drafts::number(drafts::nullable(fields,"averageHeartRateBpm",create)?)?,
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
            let n = drafts::number(raw)?;
            if n.as_u64().is_some_and(|n| !(min..=max).contains(&n)) {
                return None;
            }
            extras[key] = n;
        }
    }
    Some((workout, extras))
}

fn look(create: bool, body: &Part) -> Found {
    if create {
        body.new_id()?;
    }
    let may = if create { BeMissing } else { BeNull };
    body.choice(
        "sport",
        &["run", "ride", "walk", "hike", "strength", "other"],
    )?;
    body.text("title", Neither, 200)?;
    body.text("notes", may, 4000)?;
    body.time("startedAt", Neither, crate::workout_log::instant)?;
    body.whole("durationSeconds", Neither, 1, 172_800)?;
    body.choice("visibility", &["public", "friends", "private"])?;
    let strength = body.0["sport"] == "strength";
    for (name, min, max) in [
        ("distanceMeters", 0, 500_000),
        ("averageHeartRateBpm", 1, 250),
    ] {
        body.whole(name, may, min, max)?;
        if strength && !body.0[name].is_null() {
            return body.wrong(name, "must be null for strength");
        }
    }
    for (name, min, max) in [
        ("elevationGainMeters", 0, 50_000),
        ("caloriesKcal", 0, 50_000),
        ("maxHeartRateBpm", 1, 250),
        ("perceivedExertion", 1, 10),
    ] {
        body.whole(name, BeMissing, min, max)?;
    }
    if !strength {
        return body.is("exercises", Neither, "must be empty for this sport", |v| {
            v.as_array().is_some_and(Vec::is_empty)
        });
    }
    let least = usize::from(create);
    body.exercises((least, 1), may, |_| Ok(()), |_| Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fields::tests::{ID, TIME, amounts, every_place, is, too_many};

    fn body() -> Value {
        json!({"id":ID,"title":"Lift","notes":"Good","sport":"strength","visibility":"friends",
            "startedAt":TIME,"durationSeconds":900,"distanceMeters":null,"averageHeartRateBpm":null,
            "elevationGainMeters":5,"caloriesKcal":null,"maxHeartRateBpm":150,"perceivedExertion":6,
            "exercises":[{"exerciseId":ID,"sets":[amounts(json!({"kind":"warmup"})),amounts(json!({"kind":"working"}))]}]})
    }
    fn looked(create: bool, sent: &Value) -> Found {
        look(create, &Part::whole_body(sent))
    }
    fn changed(sent: &Value, before: &Value) -> Result<Value, Value> {
        edit::prepare(parse_uuid(ID).unwrap(), sent, before)
    }

    #[test]
    fn every_refused_workout_has_a_field_and_no_accepted_one() {
        // Only a workout that is not strength has a distance and a heart rate.
        let mut walk = body();
        walk["sport"] = json!("walk");
        walk["distanceMeters"] = json!(5000);
        walk["averageHeartRateBpm"] = json!(120);
        walk["exercises"] = json!([]);
        let new = |sent: &Value| draft(sent, None).is_some();
        let edited = |sent: &Value| changed(sent, &json!({"sport":"strength"})).is_ok();
        for good in [body(), walk] {
            every_place(good.clone(), new, |sent| looked(true, sent));
            every_place(good, edited, |sent| looked(false, sent));
        }
        too_many(body(), new, |sent| looked(true, sent));
        too_many(body(), edited, |sent| looked(false, sent));
        let mut far = body();
        far["distanceMeters"] = json!(5);
        assert!(!new(&far));
        let none = is("distanceMeters", "must be null for strength");
        assert_eq!(looked(true, &far).unwrap_err(), none);
    }

    #[test]
    fn what_stays_as_it_was_is_not_wrong() {
        let mut before = body();
        before["distanceMeters"] = json!(7);
        before["title"] = Value::Null;
        let mut sent = before.clone();
        before["exercises"] = json!([]);
        sent["caloriesKcal"] = json!(-1);
        let refused = changed(&sent, &before).unwrap_err();
        assert_eq!(looked(false, &refused).unwrap_err().0, "caloriesKcal");
        sent["distanceMeters"] = json!(8);
        let refused = changed(&sent, &before).unwrap_err();
        assert_eq!(looked(false, &refused).unwrap_err().0, "distanceMeters");
    }

    #[test]
    fn workout_shape_preserves_visibility_and_explicit_nulls() {
        let mut body = json!({"id":ID,"title":"Test","sport":"walk","visibility":"friends","durationSeconds":120,
            "exercises":[],"startedAt":"2025-12-01T12:00:00.123Z","caloriesKcal":null,"maxHeartRateBpm":161});
        let (saved, extras) = draft(&body, None).unwrap();
        assert_eq!(saved["visibility"], "followers");
        assert_eq!(extras, json!({"caloriesKcal":null,"maxHr":161}));
        assert!(draft(&body, parse_uuid(ID)).is_none());
        body["visibility"] = json!("followers");
        assert!(draft(&body, None).is_none());
    }
    #[test]
    fn a_new_and_a_changed_workout_round_their_weights() {
        for target in [None, parse_uuid(ID)] {
            let set = json!({"kind":"working","weightKg":82.125,"reps":5,"durationSeconds":null,"distanceMeters":null});
            let body = json!({"id":ID,"title":"Lift","notes":null,"sport":"strength","visibility":"private",
                "durationSeconds":120,"distanceMeters":null,"averageHeartRateBpm":null,
                "exercises":[{"exerciseId":ID,"sets":[set]}],"startedAt":"2025-12-01T12:00:00.123Z"});
            let (saved, _) = draft(&body, target).unwrap();
            let stored = &saved["exercises"][0]["sets"][0]["weightKg"];
            assert_eq!(stored, "82.13", "{target:?}");
        }
    }
    #[test]
    fn a_new_and_a_changed_workout_keep_the_limits_of_the_extras() {
        let body = json!({"id":ID,"title":"Test","notes":null,"sport":"walk","visibility":"private",
            "durationSeconds":120,"distanceMeters":null,"averageHeartRateBpm":null,"exercises":[],
            "startedAt":"2025-12-01T12:00:00.123Z"});
        for target in [None, parse_uuid(ID)] {
            let with = |name: &str, value: Value| {
                let mut body = body.clone();
                body[name] = value;
                draft(&body, target)
            };
            for (name, stored, low, high) in [
                ("elevationGainMeters", "elevationGainM", 0, 50_000),
                ("caloriesKcal", "caloriesKcal", 0, 50_000),
                ("maxHeartRateBpm", "maxHr", 1, 250),
                ("perceivedExertion", "rpe", 1, 10),
            ] {
                for value in [json!(low), json!(high), Value::Null] {
                    let (_, extras) = with(name, value.clone()).unwrap();
                    assert_eq!(extras, json!({stored:value}));
                }
                for value in [json!(low - 1), json!(high + 1), json!(1.5), json!("1")] {
                    assert!(with(name, value).is_none(), "{name}");
                }
            }
            assert!(with("durationSeconds", Value::Null).is_none());
        }
    }
}
