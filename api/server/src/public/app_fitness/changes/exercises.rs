//! Own exercises of the app.
use super::*;
use crate::custom_exercise_write::{Action, Command, command, execute};

#[derive(Clone, Copy, PartialEq)]
enum Change {
    Create,
    Edit,
    Remove,
}
use Change::*;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/fitness/exercises",
            post(|asked: Asked<true, true>| change(asked, Create)),
        )
        .route(
            "/api/v1/fitness/exercises/{id}",
            put(|asked: Asked<true, true>| change(asked, Edit)),
        )
        .route(
            "/api/v1/fitness/exercises/{id}",
            delete(|asked: Asked<true, false>| change(asked, Remove)),
        )
}

async fn change<const BODY: bool>(asked: Asked<true, BODY>, op: Change) -> Response {
    again(match save(&asked, op).await {
        Ok(receipt) if op == Remove => saved(&receipt, StatusCode::NO_CONTENT.into_response()),
        Ok(receipt) => match receipt.id {
            Some(id) => saved(&receipt, show(&asked, id).await),
            None => failed(),
        },
        Err(refused) => refused,
    })
}

fn missing() -> Response {
    crate::not_found("Exercise not found.")
}

async fn save<const BODY: bool>(
    asked: &Asked<true, BODY>,
    op: Change,
) -> Result<Receipt, Response> {
    let (key, hash) = asked.key()?;
    if op != Create && asked.id().is_none() {
        return Err(missing());
    }
    let cmd = prepare(asked, op).ok_or_else(bad)?;
    let value = execute(&asked.writer, asked.write(), cmd, Some((key, hash)))
        .await
        .map_err(|reason| because(reason, missing))?;
    Receipt::read(&value).ok_or_else(failed)
}

fn prepare<const BODY: bool>(asked: &Asked<true, BODY>, op: Change) -> Option<Command> {
    let fields = asked.fields();
    let (action, data) = match op {
        Create => (
            Action::Create(Some(drafts::new_id(&fields)?)),
            draft(op, &fields)?,
        ),
        Edit => (Action::Update(asked.plain_id()?), draft(op, &fields)?),
        Remove => (Action::Delete(asked.plain_id()?), json!({})),
    };
    command(action, data, true)
}

async fn show<const BODY: bool>(asked: &Asked<true, BODY>, id: Uuid) -> Response {
    crate::exercise_reads::detail(
        Extension(Writer(Some(asked.writer.clone()))),
        State(asked.reader.clone()),
        Extension(asked.user.clone()),
        Path(id.to_string()),
    )
    .await
    .into_response()
}

fn draft(op: Change, fields: &Value) -> Option<Value> {
    let mut data = json!({"name":js_trim(fields["name"].as_str()?),"trackingType":fields["trackingType"].as_str()?,
        "equipment":fields["equipment"],"instructions":drafts::text(&fields["instructions"])?});
    if op == Edit {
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

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "51b3e281-09e9-41e3-bfea-d28358f35e03";

    #[test]
    fn exercise_ownership_fields_are_never_forwarded() {
        let input = json!({"id":ID,"userId":"another","name":" Test ","trackingType":"duration",
            "primaryMuscles":["neck","neck"],"secondaryMuscles":["neck","back"],"instructions":"  "});
        let data = draft(Create, &input).unwrap();
        assert_eq!(
            data,
            json!({"name":"Test","trackingType":"duration","equipment":null,"instructions":null,
            "primaryMuscles":["neck"],"secondaryMuscles":["back"]})
        );
        assert!(draft(Edit, &input).is_none());
    }
}
