//! Atomic web batches and decisions on pending nutrition check-ins.
use crate::{
    database::PREPARE, entry_mutations::valid_entry, nutrition::js_trim, parse_uuid,
    write_auth::VerifiedWrite,
};
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{Number, Value, json};
use sqlx::PgPool;
use std::collections::HashSet;
use uuid::{Uuid, Version};

pub(crate) const MAX_BODY: usize = 49152;
pub(crate) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/nutrition/entries/batch", post(write::<false>))
        .route("/api/nutrition/check-ins", post(write::<true>))
        .layer(DefaultBodyLimit::max(MAX_BODY))
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Decision {
    today: String,
    id: String,
    decision: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Batch {
    local_date: String,
    logged_hour: i32,
    entries: Vec<Entry>,
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Entry {
    QuickAdd {
        id: String,
        name: String,
        macros100: [u32; 5],
        volume_ml10: Option<u32>,
    },
    Food {
        id: String,
        food_id: String,
        serving_label: Option<String>,
        quantity: Number,
        quantity100: u32,
        volume_ml10: Option<u32>,
    },
}

fn text(s: &str, limit: usize) -> bool {
    !s.is_empty() && js_trim(s) == s && !s.contains('\0') && s.encode_utf16().count() <= limit
}

impl Entry {
    fn checked_id(&self) -> Option<Uuid> {
        let (raw, volume) = match self {
            Self::QuickAdd {
                id,
                name,
                macros100,
                volume_ml10,
            } => {
                if !text(name, 120)
                    || macros100[0] > 1_000_000
                    || macros100[1..].iter().any(|&n| n > 100_000)
                {
                    return None;
                }
                (id, volume_ml10)
            }
            Self::Food {
                id,
                food_id,
                serving_label,
                quantity,
                quantity100,
                volume_ml10,
            } => {
                parse_uuid(food_id)?;
                let n = quantity.as_f64()?;
                if n <= 0.0
                    || n > 100.0
                    || (n * 100.0 - f64::from(*quantity100)).abs() > 0.500000001
                    || serving_label.as_deref().is_some_and(|s| !text(s, 80))
                {
                    return None;
                }
                (id, volume_ml10)
            }
        };
        let id = parse_uuid(raw)?;
        (id.get_version() == Some(Version::Random)
            && id.to_string() == *raw
            && volume.is_none_or(|v| (1..=50000).contains(&v)))
        .then_some(id)
    }
}

struct Command {
    action: &'static str,
    day: NaiveDate,
    hour: Option<i32>,
    data: Value,
    ids: Vec<Uuid>,
}
fn day(raw: &str) -> Option<NaiveDate> {
    let date = raw.parse::<NaiveDate>().ok()?;
    (("1900-01-01"..="2100-12-31").contains(&raw) && date.to_string() == raw).then_some(date)
}
fn command(body: &[u8], decision: bool) -> Option<Command> {
    let raw: Value = serde_json::from_slice(body).ok()?;
    if decision {
        let record: Decision = serde_json::from_slice(body).ok()?;
        let id = parse_uuid(&record.id)?;
        if id.to_string() != record.id
            || !matches!(record.decision.as_str(), "accepted" | "kept" | "skipped")
            || serde_json::to_value(&record).ok()? != raw
        {
            return None;
        }
        return Some(Command {
            action: "decision",
            day: day(&record.today)?,
            hour: None,
            data: json!({"id":id,"decision":record.decision}),
            ids: vec![id],
        });
    }
    let batch: Batch = serde_json::from_slice(body).ok()?;
    if !(0..=23).contains(&batch.logged_hour)
        || !(1..=50).contains(&batch.entries.len())
        || serde_json::to_value(&batch).ok()? != raw
    {
        return None;
    }
    Some(Command {
        action: "batch",
        day: day(&batch.local_date)?,
        hour: Some(batch.logged_hour),
        data: raw["entries"].clone(),
        ids: batch
            .entries
            .iter()
            .map(Entry::checked_id)
            .collect::<Option<_>>()?,
    })
}

fn receipt(cmd: &Command, value: Value) -> Option<Response> {
    if value == json!({"code":"unexecuted"}) {
        return Some((StatusCode::NO_CONTENT, [("x-kamille-write", "unexecuted")]).into_response());
    }
    if cmd.action == "decision" {
        if value == json!({"code":"not_found"}) {
            return Some((StatusCode::NOT_FOUND, Json(value)).into_response());
        }
        if value != json!({"id":cmd.ids[0]}) {
            return None;
        }
    } else {
        if value == json!({"code":"id_taken"}) {
            return Some((StatusCode::CONFLICT, Json(value)).into_response());
        }
        let rows = value["entries"].as_array()?;
        let mut unique = HashSet::new();
        // An owned replay may have moved day or changed kind since insertion.
        if value.as_object()?.len() != 1
            || rows.len() != cmd.ids.len()
            || !rows
                .iter()
                .zip(&cmd.ids)
                .all(|(row, &id)| unique.insert(id) && valid_entry(row, id))
        {
            return None;
        }
    }
    Some(Json(value).into_response())
}
fn failure(code: Option<&str>) -> Response {
    let (status, reason) = match code {
        Some("22023") => (StatusCode::BAD_REQUEST, "bad_request"),
        Some("K0001") => (StatusCode::CONFLICT, "replay"),
        _ => {
            tracing::error!(
                sql_state = code.unwrap_or("unavailable"),
                "nutrition batch failed"
            );
            (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
        }
    };
    (status, Json(json!({"code":reason}))).into_response()
}
async fn write<const DECISION: bool>(
    State(pool): State<PgPool>,
    Extension(v): Extension<VerifiedWrite>,
    bytes: Bytes,
) -> Response {
    let Some(cmd) = command(&bytes, DECISION) else {
        return failure(Some("22023"));
    };
    let Ok(mut tx) = pool.begin().await else {
        return failure(None);
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_nutrition_batch($1,$2,$3,$4,$5,$6)",
    )
    .bind(v.user_id)
    .bind(v.operation_id)
    .bind(cmd.action)
    .bind(cmd.day)
    .bind(cmd.hour)
    .bind(&cmd.data)
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await;
    let reply = match result {
        Ok(value) => receipt(&cmd, value),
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
    const ID: &str = "fa6843ec-103d-415a-9a00-3af1150613cf";
    const SECOND: &str = "1e7de1b0-c655-48fe-b237-bcb6b72e21a6";
    fn batch() -> Value {
        json!({"localDate":"2024-02-29","loggedHour":0,"entries":[
            {"id":ID,"kind":"quick_add","name":"Milk","macros100":[1200,15,1,2,3],"volumeMl10":10},
            {"id":SECOND,"kind":"food","foodId":ID,"servingLabel":null,"quantity":0.125,"quantity100":13,"volumeMl10":null}
        ]})
    }
    #[test]
    fn only_bounded_local_foods_and_quick_adds() {
        let valid = |v: &Value| command(v.to_string().as_bytes(), false).is_some();
        assert!(valid(&batch()));
        for (path, value) in [
            ("/localDate", json!("2026-02-29")),
            ("/loggedHour", json!(24)),
            ("/entries/1/id", json!(SECOND.to_uppercase())),
            ("/entries/0/id", json!(Uuid::nil())),
            ("/entries/1/foodId", json!("bad")),
            ("/entries/1/quantity100", json!(25)),
            ("/entries/1/quantity", json!(-1)),
            ("/entries/0/volumeMl10", json!(0)),
            ("/entries/0/macros100/4", json!(100001)),
            ("/entries/0/name", json!("🥣".repeat(61))),
            ("/entries", json!([])),
            ("/entries", json!(vec![batch()["entries"][0].clone(); 51])),
        ] {
            let mut body = batch();
            *body.pointer_mut(path).unwrap() = value;
            assert!(!valid(&body), "{path}");
        }
        let mut body = batch();
        body["entries"][1]["external"] = json!({"source":"usda"});
        assert!(!valid(&body));
        let duplicated = batch()
            .to_string()
            .replace("\"quantity\":0.125", "\"quantity\":1,\"quantity\":0.125");
        assert!(command(duplicated.as_bytes(), false).is_none());
    }

    #[test]
    fn decisions_never_accept_caller_targets_or_unrelated_receipts() {
        let mut data = json!({"today":"2026-01-01","id":ID,"decision":"accepted"});
        let cmd = command(data.to_string().as_bytes(), true).unwrap();
        assert!(receipt(&cmd, json!({"id":ID})).is_some());
        assert!(receipt(&cmd, json!({"id":SECOND})).is_none());
        assert!(receipt(&cmd, json!({"code":"id_taken"})).is_none());
        data["proposedTargets"] = json!({});
        assert!(command(data.to_string().as_bytes(), true).is_none());
        assert!(command(batch().to_string().as_bytes(), true).is_none());
    }

    #[test]
    fn successful_batches_need_all_snapshots_in_order() {
        let cmd = command(batch().to_string().as_bytes(), false).unwrap();
        let row = |id: &str| {
            json!({
                "id":id,"localDate":"2023-11-03","loggedHour":22,"loggedMinute":40,
                "entryKind":"quick_add","foodId":null,"foodName":"Replay","brand":null,
                "servingLabel":null,"servingQuantity":1,"gramWeight":null,"caloriesKcal":20,
                "proteinG":0,"carbsG":0,"fatG":0,"fiberG":0,"volumeMl":null
            })
        };
        let mut reply = json!({"entries":[row(ID),row(SECOND)]});
        assert!(receipt(&cmd, reply.clone()).is_some());
        reply["entries"][0]["userId"] = json!("other");
        for invalid in [
            reply,
            json!({"entries":[row(SECOND),row(ID)]}),
            json!({"entries":[row(ID)]}),
            json!({"code":"unexecuted","id":ID}),
            json!({"code":"not_found"}),
        ] {
            assert!(receipt(&cmd, invalid).is_none());
        }
    }
}
