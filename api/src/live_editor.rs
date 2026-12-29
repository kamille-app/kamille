//! The writer locks one live workout, never a finished activity. Only an
//! explicit pre-mutation handoff may run a second writer in Bun.
use crate::{
    database::PREPARE,
    live_workout::{SavedView, canonical_document, exercise_id, saved_view},
    nutrition::js_trim,
    write_auth::VerifiedWrite,
};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{patch, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) const MAX_BODY: usize = 1_048_576;
pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/fitness/live", post(write))
        .route("/api/fitness/live/{id}", patch(write))
        .layer(DefaultBodyLimit::max(MAX_BODY))
}

struct Command {
    action: &'static str,
    id: Option<Uuid>,
    draft: Option<Value>,
}

fn text(s: &str, max: usize) -> bool {
    !s.is_empty() && !s.contains('\0') && s == js_trim(s) && s.encode_utf16().count() <= max
}

fn command(method: &Method, uri: &Uri, bytes: &[u8]) -> Option<Command> {
    let mut value: Value = serde_json::from_slice(bytes).ok()?;
    let fields = value.as_object_mut()?;
    if method == Method::POST && uri.path() == "/api/fitness/live" && fields.len() == 1 {
        let id = match fields.get("routineId")? {
            Value::Null => None,
            Value::String(key) => Some(exercise_id(key)?),
            _ => return None,
        };
        return Some(Command {
            action: "start",
            id,
            draft: None,
        });
    }
    let id = exercise_id(uri.path().strip_prefix("/api/fitness/live/")?)?;
    if method != Method::PATCH || fields.remove("id")? != id.to_string() {
        return None;
    }
    valid_draft(&value)?;
    Some(Command {
        action: "save",
        id: Some(id),
        draft: Some(value),
    })
}

/// A complete, normalized save. The app's writer checks the same.
pub(crate) fn valid_draft(value: &Value) -> Option<()> {
    let fields = value.as_object()?;
    let client = fields.get("clientId")?.as_str()?;
    (fields.len() == 5
        && (1..=i32::MAX as u64).contains(&fields.get("version")?.as_u64()?)
        && text(fields.get("title")?.as_str()?, 200)
        && match fields.get("notes")? {
            Value::Null => true,
            Value::String(notes) => text(notes, 4000),
            _ => false,
        }
        && (8..=80).contains(&client.encode_utf16().count())
        && !client.contains('\0')
        && canonical_document(fields.get("document")?))
    .then_some(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    kind: String,
    workout: Value,
    history: Value,
}

fn unexecuted() -> Response {
    (StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response()
}

fn receipt(command: &Command, value: Value) -> Option<Response> {
    if value == json!({"code":"unexecuted"}) {
        return Some(unexecuted());
    }
    if value == json!({"code":"not_found"})
        || (command.action == "start"
            && command.id.is_some()
            && value == json!({"code":"routine_not_found"}))
    {
        return Some((StatusCode::NOT_FOUND, Json(value)).into_response());
    }
    let Snapshot {
        kind,
        workout,
        history,
    } = serde_json::from_value(value).ok()?;
    let existing = command.action == "start" && kind == "existing";
    // Existing drafts may predate canonical keys or require the grapheme
    // clipping in Bun. The existing branch never changes a workout.
    let view = match saved_view(workout, history)? {
        SavedView::Ready(view) => view,
        SavedView::Legacy if existing => return Some(unexecuted()),
        SavedView::Legacy => return None,
    };
    let (status, body) = match (command.action, kind.as_str()) {
        ("start", "existing") => (
            StatusCode::CONFLICT,
            json!({"alreadyRunning":true,"workout":view}),
        ),
        ("start", "created") if view["version"] == 1 && view["routineId"] == json!(command.id) => (
            StatusCode::OK,
            json!({"alreadyRunning":false,"workout":view}),
        ),
        ("save", "saved") => {
            let draft = command.draft.as_ref()?;
            if view["id"] != json!(command.id)
                || view["version"].as_i64()? <= draft["version"].as_i64()?
                || ["title", "notes", "document"]
                    .iter()
                    .any(|field| view[*field] != draft[*field])
            {
                return None;
            }
            (StatusCode::OK, json!({"conflict":false,"workout":view}))
        }
        _ => return None,
    };
    Some((status, Json(body)).into_response())
}
fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "live editor failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}
async fn write(
    State(pool): State<PgPool>,
    Extension(v): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    bytes: Bytes,
) -> Response {
    let Some(command) = command(&method, &uri, &bytes) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_live_editor($1,$2,$3,$4,$5)")
            .bind(v.user_id)
            .bind(v.operation_id)
            .bind(command.action)
            .bind(command.id)
            .bind(command.draft.as_ref())
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await;
    let reply = match result {
        Ok(value) => receipt(&command, value),
        Err(e) => {
            let code = e.as_database_error().and_then(|e| e.code());
            if tx.rollback().await.is_err() {
                return failure(None);
            }
            return failure(code.as_deref());
        }
    };
    let Some(reply) = reply else {
        let _ = tx.rollback().await;
        return failure(None);
    };
    if tx.commit().await.is_err() {
        return failure(None);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "e52166cd-2ed3-44d7-bbe6-a5bf4f238bf7";
    fn input() -> Value {
        json!({"id":ID,"clientId":"from-web","version":1,"title":"Day","notes":null,
               "document":{"exercises":[],"rest":null,"notice":null,"defaultRestSec":null}})
    }
    fn save(raw: Value) -> Option<Command> {
        command(
            &Method::PATCH,
            &format!("/api/fitness/live/{}", ID.to_uppercase())
                .parse()
                .unwrap(),
            raw.to_string().as_bytes(),
        )
    }
    #[test]
    fn start_takes_only_an_optional_routine() {
        let start = |value: Value| {
            command(
                &Method::POST,
                &"/api/fitness/live".parse().unwrap(),
                value.to_string().as_bytes(),
            )
        };
        assert!(start(json!({"routineId":null})).is_some());
        assert!(start(json!({"routineId":ID})).is_some());
        assert!(start(json!({"routineId":Uuid::nil()})).is_none());
        assert!(start(json!({"routineId":null,"userId":"other"})).is_none());
        assert!(start(json!({})).is_none());
        let cmd = start(json!({"routineId":null})).unwrap();
        assert!(receipt(&cmd, json!({"kind":"existing","workout":{},"history":[]})).is_none());
    }
    #[test]
    fn save_requires_a_full_normalized_document_for_the_path() {
        assert!(save(input()).is_some());
        for (field, bad) in [
            ("title", json!(" A")),
            ("version", json!(0)),
            ("id", json!(Uuid::nil())),
            ("clientId", json!("short")),
            ("notes", json!("😀".repeat(2001))),
            ("document", json!({"exercises":[]})),
            ("activityId", json!(ID)),
        ] {
            let mut raw = input();
            raw[field] = bad;
            assert!(save(raw).is_none());
        }
        let mut raw = input();
        raw["document"]["defaultRestSec"] = json!(14);
        assert!(save(raw).is_none());
    }
    #[test]
    fn never_retry_an_unexpected_save_receipt() {
        let cmd = save(input()).unwrap();
        assert!(receipt(&cmd, json!({"code":"unexecuted","id":ID})).is_none());
        assert!(receipt(&cmd, json!({"code":"routine_not_found"})).is_none());
        assert!(receipt(&cmd, json!({"kind":"existing","workout":{},"history":[]})).is_none());
        assert_eq!(
            receipt(&cmd, json!({"code":"unexecuted"}))
                .unwrap()
                .status(),
            StatusCode::NO_CONTENT
        );
    }
}
