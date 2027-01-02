//! Routines in the app. One that comes from Hevy can only be copied.
use super::*;
use crate::app_fitness::{self, Change as Write};
use fields::{BeMissing, BeNull, Found, Neither, Part};

#[derive(Clone, Copy, PartialEq)]
enum Change {
    Create,
    Edit,
    Remove,
    Duplicate,
}
use Change::*;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/fitness/routines",
            post(|asked: Asked<true, true>| change(asked, Create)),
        )
        .route(
            "/api/v1/fitness/routines/{id}",
            put(|asked: Asked<true, true>| change(asked, Edit)),
        )
        .route(
            "/api/v1/fitness/routines/{id}",
            delete(|asked: Asked<true, false>| change(asked, Remove)),
        )
        .route(
            "/api/v1/fitness/routines/{id}/duplicate",
            post(|asked: Asked<true, true>| change(asked, Duplicate)),
        )
}

async fn change<const BODY: bool>(asked: Asked<true, BODY>, op: Change) -> Response {
    let receipt = match op {
        Create | Edit => save(&asked, op).await,
        Remove => remove(&asked).await,
        Duplicate => duplicate(&asked).await,
    };
    again(match receipt {
        Ok(receipt) if op == Remove => saved(&receipt, StatusCode::NO_CONTENT.into_response()),
        Ok(receipt) => show(&asked, &receipt).await,
        Err(refused) => refused,
    })
}

fn missing() -> Response {
    crate::not_found("Routine not found.")
}

pub(super) fn locked() -> Response {
    problem(
        StatusCode::FORBIDDEN,
        "forbidden",
        "Hevy routines stay in sync. Duplicate this one to edit it.",
    )
}

/// The routine that was saved, as the app reads it.
pub(super) async fn show<const BODY: bool>(
    asked: &Asked<true, BODY>,
    receipt: &Receipt,
) -> Response {
    let Some(id) = receipt.id else {
        return failed();
    };
    let shown = crate::fitness_details::routine(
        State(asked.reader.clone()),
        Extension(asked.user.clone()),
        Path(id.to_string()),
    );
    saved(receipt, shown.await.into_response())
}

async fn save<const BODY: bool>(
    asked: &Asked<true, BODY>,
    op: Change,
) -> Result<Receipt, Response> {
    let (key, hash) = asked.key()?;
    if op == Edit && asked.id().is_none() {
        return Err(missing());
    }
    let fields = asked.fields();
    let refused = || {
        let body = Part::whole_body(&fields);
        fields::refused(look(op == Create, &body), "Invalid fitness data")
    };
    let target = asked.plain_id();
    let write = match op {
        Create => draft(&fields, None).map(Write::CreateRoutine),
        _ => target.and_then(|id| Some(Write::EditRoutine(id, draft(&fields, Some(id))?))),
    };
    let write = write.ok_or_else(refused)?;
    match app_fitness::write(&asked.writer, asked.write(), write, key, hash).await {
        Ok(receipt) => Ok(receipt),
        Err(Refused::Unexplained) => {
            let exercise = refusal::unavailable_exercise(asked, &fields, target).await;
            Err(exercise.unwrap_or_else(refused))
        }
        Err(reason) => Err(because(reason, missing)),
    }
}

async fn remove<const BODY: bool>(asked: &Asked<true, BODY>) -> Result<Receipt, Response> {
    let (key, hash) = asked.key()?;
    if asked.id().is_none() {
        return Err(missing());
    }
    let id = asked.plain_id().ok_or_else(locked)?;
    crate::routine_mutations::remove(&asked.writer, asked.write(), id, key, hash)
        .await
        .map_err(|reason| match reason {
            Refused::Unexplained => locked(),
            _ => because(reason, missing),
        })
}

async fn duplicate<const BODY: bool>(asked: &Asked<true, BODY>) -> Result<Receipt, Response> {
    let fields = asked.fields();
    let found = Part::whole_body(&fields).new_id();
    let target =
        drafts::new_id(&fields).ok_or_else(|| fields::refused(found, "Invalid workout data"))?;
    let action = action::Action {
        name: "duplicate",
        target,
        source: Some(asked.id().ok_or_else(missing)?),
        started: None,
    };
    action::run(asked, action, |code| match code {
        "not_found" => Some(missing()),
        "too_large" => Some(action::too_large()),
        _ => None,
    })
    .await
}

/// In the form of the website. `target` is the routine that is changed, and a new one has none.
fn draft(fields: &Value, target: Option<Uuid>) -> Option<Value> {
    let create = target.is_none();
    let id = target.or_else(|| drafts::new_id(fields))?;
    let mut exercises = Vec::new();
    for row in fields["exercises"].as_array()? {
        let sets = row["sets"]
            .as_array()?
            .iter()
            .map(|v| drafts::set(v, create))
            .collect::<Option<Vec<_>>>()?;
        exercises.push(
            json!({"exerciseId":parse_uuid(row["exerciseId"].as_str()?)?,
            "notes":drafts::text(drafts::nullable(row,"notes",create)?)?,
            "restSeconds":drafts::number(drafts::nullable(row,"restSeconds",create)?)?,
            "supersetId":drafts::number(drafts::nullable(row,"supersetGroup",create)?)?,
            "sets":sets}),
        );
    }
    let data = json!({"id":id,"name":js_trim(fields["name"].as_str()?),
        "notes":drafts::text(drafts::nullable(fields,"notes",create)?)?,"exercises":exercises});
    crate::routine_editor::draft(data.to_string().as_bytes())?;
    Some(data)
}

fn look(create: bool, body: &Part) -> Found {
    if create {
        body.new_id()?;
    }
    let may = if create { BeMissing } else { BeNull };
    body.text("name", Neither, 200)?;
    body.text("notes", may, 4000)?;
    let exercise = |row: &Part| {
        row.text("notes", may, 4000)?;
        row.whole("restSeconds", may, 0, 86_400)?;
        row.whole("supersetGroup", may, 0, 999)
    };
    body.exercises((0, 0), may, exercise, |set| {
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

#[cfg(test)]
mod tests {
    use super::*;
    use fields::tests::{ID, amounts, every_place, too_many};

    fn body() -> Value {
        json!({"id":ID,"name":"Push","notes":null,"exercises":[{"exerciseId":ID,
            "notes":"Slow","restSeconds":90,"supersetGroup":0,
            "sets":[amounts(json!({"kind":"failure","repRange":{"min":4,"max":6}}))]}]})
    }

    #[test]
    fn every_refused_routine_has_a_field_and_no_accepted_one() {
        for create in [true, false] {
            let target = if create { None } else { parse_uuid(ID) };
            let accepted = |sent: &Value| draft(sent, target).is_some();
            let look = |sent: &Value| look(create, &Part::whole_body(sent));
            every_place(body(), accepted, look);
            too_many(body(), accepted, look);
        }
    }

    #[test]
    fn routine_replacement_keeps_nullable_fields_explicit() {
        let mut data = json!({"id":ID,"name":" Session ","exercises":[{"exerciseId":ID,
            "sets":[{"kind":"working","weightKg":12.125,"repRange":{"min":3,"max":6}}]}]});
        let saved = draft(&data, None).unwrap();
        let item = &saved["exercises"][0]["sets"][0];
        assert_eq!(item["weightKg"], "12.13");
        assert_eq!(item["setType"], Value::Null);
        assert_eq!(item["repRangeStart"], 3);
        assert!(draft(&data, parse_uuid(ID)).is_none());
        data["exercises"][0]["sets"][0]["repRange"]["min"] = json!(7);
        assert!(draft(&data, None).is_none());
    }
}
