//! The app's nutrition changes that store their receipt with the change:
//! photo uploads and removals, one part of the plan and check-in answers.
//! SQL hands back everything that only the gateway can answer or calculate.
use crate::{
    database::PREPARE,
    mutations::mobile_key,
    nutri_mutations::{self, Fields},
    nutrition_photos, parse_uuid,
    staged_photo::Photo,
    write_auth::VerifiedWrite,
};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{delete, patch, post},
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Number, Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/v1/nutrition/photo-uploads", post(write))
        .route("/api/v1/nutrition/photo-uploads/{id}", delete(write))
        .route("/api/v1/nutrition/photos/{id}", delete(write))
        .route(
            "/api/v1/nutrition/entries/{id}/picture-uploads",
            post(write),
        )
        .route("/api/v1/nutrition/plan", patch(write))
        .route("/api/v1/nutrition/check-ins/{id}/decision", post(write))
        .layer(DefaultBodyLimit::max(8192))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    data: T,
    key: String,
    hash: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FoodUpload {
    id: String,
    size_bytes: u32,
    content_type: String,
    day: String,
    bucket: String,
    region: String,
    http_base: String,
    cdn_base: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Removal {
    now: String,
    entry_id: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    today: String,
    kind: String,
    data: Fields,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Shown {
    scheduled_for: String,
    calories_kcal: Number,
    protein_g: Number,
    carbs_g: Number,
    fat_g: Number,
    fiber_g: Number,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    today: String,
    decision: String,
    shown: Shown,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    /// "meal", "food", "discard" or "delete".
    Photo(&'static str),
    /// "goals", "profile", "program" or "decision", and the person's day.
    Plan(&'static str, NaiveDate),
}

struct Command {
    action: Action,
    /// A new upload, or what the address names. The plan has neither.
    id: Option<Uuid>,
    data: Value,
    key: Uuid,
    hash: String,
}

// Refuses positional arrays, repeated or unknown fields and a missing null.
fn exact<T: DeserializeOwned + Serialize>(
    body: &[u8],
) -> Option<(T, Map<String, Value>, Uuid, String)> {
    let parsed: Envelope<T> = serde_json::from_slice(body).ok()?;
    let mut value: Value = serde_json::from_slice(body).ok()?;
    if serde_json::to_value(&parsed).ok()? != value {
        return None;
    }
    let Value::Object(data) = value["data"].take() else {
        return None;
    };
    let key = mobile_key(&parsed.key, &parsed.hash)?;
    Some((parsed.data, data, key, parsed.hash))
}

fn command(method: &Method, uri: &Uri, body: &[u8]) -> Option<Command> {
    // Match the signed path verbatim, without decoding or consulting the query.
    let path = uri.path().strip_prefix("/api/v1/nutrition/")?;
    let (action, id, data, key, hash) = if path == "photo-uploads" && method == Method::POST {
        let (_, data, key, hash) = exact::<nutrition_photos::Reservation>(body)?;
        let (id, _, _) = nutrition_photos::reservation(&serde_json::to_vec(&data).ok()?)?;
        let mut data = data;
        data.remove("id");
        (Action::Photo("meal"), Some(id), data, key, hash)
    } else if path == "plan" && method == Method::PATCH {
        let (plan, _, key, hash) = exact::<Plan>(body)?;
        let (kind, today, data) = nutri_mutations::part(&plan.kind, &plan.today, plan.data)?;
        let Value::Object(data) = data else {
            return None;
        };
        (Action::Plan(kind, today), None, data, key, hash)
    } else if let Some(entry) = path
        .strip_prefix("entries/")
        .and_then(|rest| rest.strip_suffix("/picture-uploads"))
        && method == Method::POST
    {
        let entry = parse_uuid(entry)?;
        let (upload, mut data, key, hash) = exact::<FoodUpload>(body)?;
        // The website's reservation has the same fields and limits.
        Photo::Reserve {
            now: "2000-01-01T00:00:00.000Z".into(),
            upload_id: upload.id.clone(),
            content_type: upload.content_type,
            size_bytes: upload.size_bytes,
            day: upload.day,
            bucket: upload.bucket,
            region: upload.region,
            http_base: upload.http_base,
            cdn_base: upload.cdn_base,
        }
        .checked()?;
        data.remove("id");
        data.insert("entryId".into(), json!(entry));
        (
            Action::Photo("food"),
            Some(parse_uuid(&upload.id)?),
            data,
            key,
            hash,
        )
    } else if let Some(id) = path
        .strip_prefix("check-ins/")
        .and_then(|rest| rest.strip_suffix("/decision"))
        && method == Method::POST
    {
        let id = parse_uuid(id)?;
        let (sent, mut data, key, hash) = exact::<Decision>(body)?;
        if !matches!(sent.decision.as_str(), "accepted" | "kept" | "skipped") {
            return None;
        }
        nutri_mutations::day(&sent.shown.scheduled_for)?;
        let today = nutri_mutations::day(&sent.today)?;
        data.remove("today");
        (Action::Plan("decision", today), Some(id), data, key, hash)
    } else if let Some(id) = path.strip_prefix("photo-uploads/")
        && method == Method::DELETE
    {
        let id = parse_uuid(id)?;
        let (_, data, key, hash) = exact::<Nothing>(body)?;
        (Action::Photo("discard"), Some(id), data, key, hash)
    } else if let Some(id) = path.strip_prefix("photos/")
        && method == Method::DELETE
    {
        let id = parse_uuid(id)?;
        let (removal, data, key, hash) = exact::<Removal>(body)?;
        // Without an entry the photo goes from every one, so an id that can't
        // be read must never look like none.
        if let Some(entry) = &removal.entry_id {
            parse_uuid(entry)?;
        }
        Photo::Delete { now: removal.now }.checked()?;
        (Action::Photo("delete"), Some(id), data, key, hash)
    } else {
        return None;
    };
    Some(Command {
        action,
        id,
        data: Value::Object(data),
        key,
        hash,
    })
}

fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        Some("K0002") => (StatusCode::CONFLICT, "idempotency_key_reused"),
        Some("K0004") => (StatusCode::NOT_FOUND, "not_found"),
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "mobile nutrition write failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}

fn checked_reply(cmd: &Command, value: Value) -> Option<Response> {
    // A photo is removed or not there. Only the others can need the gateway.
    if value == json!({"code":"unexecuted"}) && cmd.action != Action::Photo("delete") {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    let replayed = value["replayed"].as_bool()?;
    let expected = match cmd.action {
        Action::Photo("meal" | "food") => {
            // A repeat names the upload that the first attempt made.
            let id = parse_uuid(value["result"]["id"].as_str()?)?;
            if !replayed && Some(id) != cmd.id {
                return None;
            }
            json!({"status":201,"result":{"id":id},"replayed":replayed})
        }
        Action::Photo("delete") => {
            let file = match &value["fileId"] {
                Value::Null => None,
                file if !replayed => Some(parse_uuid(file.as_str()?)?),
                _ => return None,
            };
            // The file only goes when no entry uses it any more.
            if !replayed && file.is_none() && cmd.data["entryId"].is_null() {
                return None;
            }
            json!({"status":204,"result":null,"replayed":replayed,"fileId":file})
        }
        Action::Photo(_) => json!({"status":204,"result":null,"replayed":replayed}),
        Action::Plan(..) => {
            json!({"status":200,"result":cmd.id.map(|id| json!({"id":id})),"replayed":replayed})
        }
    };
    (value == expected).then(|| Json(value).into_response())
}

pub(crate) async fn write(
    State(pool): State<PgPool>,
    Extension(verified): Extension<VerifiedWrite>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let Some(cmd) = command(&method, &uri, &body) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let query = match cmd.action {
        Action::Photo(action) => sqlx::query_scalar::<_, Value>(
            "SELECT public.kamille_api_mobile_photo($1,$2,$3,$4,$5,$6,$7)",
        )
        .bind(verified.user_id)
        .bind(verified.operation_id)
        .bind(action)
        .bind(cmd.id)
        .bind(&cmd.data),
        Action::Plan(kind, today) => sqlx::query_scalar::<_, Value>(
            "SELECT public.kamille_api_mobile_plan($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(verified.user_id)
        .bind(verified.operation_id)
        .bind(kind)
        .bind(cmd.id)
        .bind(today)
        .bind(&cmd.data),
    };
    let result = query
        .bind(cmd.key)
        .bind(&cmd.hash)
        .persistent(*PREPARE)
        .fetch_one(&mut *tx)
        .await;
    let reply = match result {
        Ok(value) => checked_reply(&cmd, value),
        Err(error) => {
            let code = error.as_database_error().and_then(|e| e.code());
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
    // A handoff keeps the operation claim too. Never let Bun go on when the
    // outcome of the commit is unknown.
    if tx.commit().await.is_err() {
        return failure(None);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "7B99e94A-E9fD-5412-A882-9719e66841CE";
    const OTHER: &str = "01299415-9e20-4d91-9bb9-7311eebea485";
    const NOW: &str = "2026-12-28T20:00:00.000Z";

    fn parse(method: Method, path: &str, data: Value) -> Option<Command> {
        let uri = format!("/api/v1/nutrition/{path}?id={OTHER}&entryId={OTHER}")
            .parse()
            .unwrap();
        let body = json!({"data":data,"key":OTHER,"hash":"a9".repeat(32)});
        command(&method, &uri, body.to_string().as_bytes())
    }
    fn meal() -> Value {
        json!({"id":OTHER,"entryIds":[ID.to_lowercase()],"sizeBytes":42,"contentType":"image/png",
            "day":"2026/02/28","bucket":"test","region":"west","httpBase":"https://example.test/","cdnBase":null})
    }
    fn food() -> Value {
        let mut data = meal();
        data.as_object_mut().unwrap().remove("entryIds");
        data
    }
    fn decision() -> Value {
        json!({"today":"2026-12-28","decision":"kept","shown":{"scheduledFor":"2026-12-27",
            "caloriesKcal":2000,"proteinG":120.5,"carbsG":-0.0,"fatG":1e300,"fiberG":3}})
    }

    #[test]
    fn each_address_takes_only_its_own_method_and_command() {
        let uploads = format!("entries/{ID}/picture-uploads");
        let upload = format!("photo-uploads/{ID}");
        let photo = format!("photos/{ID}");
        let answer = format!("check-ins/{ID}/decision");
        let goal = json!({"today":"2026-12-28","kind":"goals",
            "data":{"goalType":"gain","rateMilliPct":125,"weightCentiKg":null}});
        let cases = [
            (Method::POST, "photo-uploads", meal(), Action::Photo("meal")),
            (Method::POST, &uploads, food(), Action::Photo("food")),
            (Method::DELETE, &upload, json!({}), Action::Photo("discard")),
            (
                Method::DELETE,
                &photo,
                json!({"now":NOW,"entryId":null}),
                Action::Photo("delete"),
            ),
            (
                Method::PATCH,
                "plan",
                goal,
                Action::Plan("goals", NaiveDate::from_ymd_opt(2026, 12, 28).unwrap()),
            ),
            (
                Method::POST,
                &answer,
                decision(),
                Action::Plan("decision", NaiveDate::from_ymd_opt(2026, 12, 28).unwrap()),
            ),
        ];
        for (i, (method, path, data, action)) in cases.iter().enumerate() {
            let cmd = parse(method.clone(), path, data.clone()).unwrap();
            assert_eq!(cmd.action, *action);
            assert_eq!(cmd.key, parse_uuid(OTHER).unwrap());
            assert!(parse(Method::PUT, path, data.clone()).is_none());
            let mut extra = data.clone();
            extra["userId"] = json!("other");
            assert!(parse(method.clone(), path, extra).is_none());
            for (j, (_, _, other, _)) in cases.iter().enumerate() {
                assert_eq!(parse(method.clone(), path, other.clone()).is_some(), i == j);
            }
        }
        // The address names the food, the upload and the photo.
        let cmd = parse(Method::POST, &uploads, food()).unwrap();
        assert_eq!(cmd.data["entryId"], ID.to_lowercase());
        assert_eq!(cmd.id, parse_uuid(OTHER));
        for (method, path, data) in [
            (Method::POST, "entries/x/picture-uploads", food()),
            (Method::DELETE, "photos/", json!({"now":NOW,"entryId":null})),
            (Method::DELETE, "photo-uploads/x", json!({})),
        ] {
            assert!(parse(method, path, data).is_none());
        }
    }

    #[test]
    fn an_unreadable_entry_never_removes_a_photo_from_all() {
        let path = format!("photos/{ID}");
        for data in [
            json!({"now":NOW}),
            json!({"now":NOW,"entryId":""}),
            json!({"now":NOW,"entryId":"all"}),
            json!({"now":"2026-12-28","entryId":null}),
        ] {
            assert!(parse(Method::DELETE, &path, data).is_none());
        }
        let raw = format!(
            r#"{{"data":{{"now":"{NOW}","entryId":"{ID}","entryId":null}},"key":"{OTHER}","hash":"{}"}}"#,
            "a9".repeat(32)
        );
        let uri = format!("/api/v1/nutrition/{path}").parse().unwrap();
        assert!(command(&Method::DELETE, &uri, raw.as_bytes()).is_none());
    }

    #[test]
    fn uploads_keep_the_limits_of_the_website() {
        let path = format!("entries/{ID}/picture-uploads");
        for (key, bad) in [
            ("sizeBytes", json!(0)),
            ("sizeBytes", json!(10485761)),
            ("contentType", json!("image/gif")),
            ("contentType", json!("image/heic")),
            ("day", json!("2026-02-28")),
            ("day", json!("2026/02/30")),
            ("id", json!("x")),
            ("entryId", json!(ID)),
            ("key", json!("users/other/photo.png")),
        ] {
            for (path, mut data) in [(path.as_str(), food()), ("photo-uploads", meal())] {
                data[key] = bad.clone();
                assert!(parse(Method::POST, path, data).is_none(), "{key}");
            }
        }
        let mut data = meal();
        data["entryIds"] = json!([]);
        assert!(parse(Method::POST, "photo-uploads", data).is_none());
    }

    #[test]
    fn answers_say_what_was_shown() {
        let path = format!("check-ins/{ID}/decision");
        for (pointer, bad) in [
            ("/decision", json!("pending")),
            ("/today", json!("2026-02-30")),
            ("/shown/scheduledFor", json!("27-12-2026")),
            ("/shown/fatG", json!("1")),
            ("/shown/fatG", Value::Null),
            ("/shown", json!({})),
        ] {
            let mut data = decision();
            *data.pointer_mut(pointer).unwrap() = bad;
            assert!(parse(Method::POST, &path, data).is_none(), "{pointer}");
        }
    }

    #[test]
    fn receipts_match_the_request_or_are_a_failure() {
        let ok = |cmd: &Command, value: Value| checked_reply(cmd, value).is_some();
        let made =
            |id: &str, replayed: bool| json!({"status":201,"result":{"id":id},"replayed":replayed});
        let cmd = parse(Method::POST, "photo-uploads", meal()).unwrap();
        let first = ID.to_lowercase();
        assert!(ok(&cmd, made(OTHER, false)));
        assert!(ok(&cmd, made(&first, true)));
        assert!(!ok(&cmd, made(&first, false)));
        assert!(!ok(&cmd, json!({"id":OTHER})));

        let photo = format!("photos/{ID}");
        let gone = |file: Value, replayed: bool| json!({"status":204,"result":null,"replayed":replayed,"fileId":file});
        let all = parse(Method::DELETE, &photo, json!({"now":NOW,"entryId":null})).unwrap();
        let one = parse(Method::DELETE, &photo, json!({"now":NOW,"entryId":OTHER})).unwrap();
        assert!(ok(&all, gone(json!(OTHER), false)));
        assert!(ok(&all, gone(Value::Null, true)));
        assert!(!ok(&all, gone(Value::Null, false)));
        assert!(!ok(&all, gone(json!(OTHER), true)));
        assert!(!ok(&all, json!({"code":"unexecuted"})));
        assert!(ok(&one, gone(Value::Null, false)));
        assert!(!ok(
            &one,
            json!({"status":204,"result":null,"replayed":false})
        ));

        let answer = format!("check-ins/{ID}/decision");
        let cmd = parse(Method::POST, &answer, decision()).unwrap();
        let done = |id: &str| json!({"status":200,"result":{"id":id},"replayed":false});
        assert!(ok(&cmd, done(&first)));
        assert!(!ok(&cmd, done(OTHER)));
        let handoff = checked_reply(&cmd, json!({"code":"unexecuted"})).unwrap();
        assert_eq!(handoff.status(), StatusCode::NO_CONTENT);
        assert_eq!(handoff.headers()["x-kamille-write"], "unexecuted");
        assert!(!ok(&cmd, json!({"code":"unexecuted","id":first})));
    }
}
