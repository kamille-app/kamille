use super::*;
use crate::database::PREPARE;
use crate::public::app_nutrition::foods::{Named, lookup_error, named};
use crate::public::nutrition_routes::entries as shared;
use axum::http::HeaderValue;

fn bad() -> Response {
    invalid(true, "", "Invalid entry.")
}
fn failure(e: sqlx::Error, create: bool) -> Response {
    let conflict = |code: &str, message: &str| {
        (
            StatusCode::CONFLICT,
            Json(json!({"error":{"code":code,"message":message}})),
        )
            .into_response()
    };
    match e.as_database_error().and_then(|d| d.code()).as_deref() {
        Some("K0002") => conflict(
            "idempotency_key_reused",
            "This Idempotency-Key belongs to another request.",
        ),
        Some("K0003") => conflict("id_taken", "That id is already in use."),
        Some("K0004") => crate::not_found(if create { FOOD } else { ENTRY }),
        Some("22023") => bad(),
        _ => crate::ApiError::mobile(e).into_response(),
    }
}
fn translate(f: &Fields, create: bool) -> Option<Fields> {
    let mut data = json!({});
    timed(&mut data, f, create)?;
    if let Some(n) = f.get("volumeMl") {
        if !n.is_null() {
            number(n, 0.1, 5000.)?;
        }
        data["volumeMl"] = n.clone();
    }
    if let Some(label) = f.get("servingLabel") {
        data["servingLabel"] = json!(text(label, 1000).filter(|s| !s.is_empty())?);
    }
    if let Some(q) = f.get("quantity") {
        data["servingQuantity"] = json!((number(q, 0.01, 100.)? * 100.).round() / 100.);
    }
    if let Some(name) = f.get("name") {
        data["name"] = json!(optional(name, 120)?.unwrap_or(""));
    }
    if let Some(n) = f.get("nutrients") {
        let n = n.as_object()?;
        for (key, out) in MACROS {
            if let Some(v) = n.get(key) {
                data[out] = if key == "caloriesKcal" {
                    number(v, 0., 10000.)?;
                    v.clone()
                } else if v.is_null() {
                    json!(0)
                } else {
                    number(v, 0., 1000.)?;
                    v.clone()
                };
            }
        }
    }
    data.as_object().cloned().filter(|v| !v.is_empty())
}
async fn proposed(
    reader: &PgPool,
    writer: &PgPool,
    user: &str,
    id: Uuid,
    f: &Fields,
    data: &Fields,
) -> Result<Value, Response> {
    let item = match f.get("kind").and_then(Value::as_str) {
        Some("food") => {
            let raw = f.get("foodId").and_then(Value::as_str).ok_or_else(bad)?;
            let mut source = Fields::new();
            match named(raw).ok_or_else(|| crate::not_found(FOOD))? {
                Named::Own(id) => source.insert("foodId".into(), json!(id)),
                Named::Outside(name, key) => {
                    source.insert("external".into(), json!({"source":name,"externalId":key}))
                }
            };
            let food = shared::resolve(reader, writer, user, &source)
                .await
                .map_err(|e| lookup_error(e, false))?
                .ok_or_else(bad)?;
            let label = data
                .get("servingLabel")
                .and_then(Value::as_str)
                .ok_or_else(bad)?;
            let quantity = data
                .get("servingQuantity")
                .and_then(Value::as_f64)
                .ok_or_else(bad)?;
            let mut item = json!({"kind":"food","id":id,"foodId":food,"servingLabel":label,"quantity100":(100.*quantity).round() as i32});
            let names = shared::canonical_labels(reader, user, std::slice::from_ref(&item), &[id])
                .await
                .map_err(|e| match e.status() {
                    StatusCode::NOT_FOUND => crate::not_found(FOOD),
                    s if s.is_client_error() => bad(),
                    _ => unless_busy(e),
                })?;
            if let Some(Some(name)) = names.first() {
                item["servingLabel"] = json!(name);
            }
            if let Some(v) = data.get("volumeMl") {
                item["volumeMl10"] = json!(v.as_f64().map(|n| (10. * n).round() as i32));
            }
            item
        }
        Some("quick_add") => {
            let mut fields = data.clone();
            fields.insert("kind".into(), json!("quick_add"));
            if fields.get("volumeMl").is_some_and(Value::is_null) {
                fields.remove("volumeMl");
            }
            shared::batch_item(&fields, id, None).ok_or_else(bad)?
        }
        _ => return Err(bad()),
    };
    Ok(
        json!({"localDate":data["localDate"],"loggedHour":data["loggedHour"],"loggedMinute":data["loggedMinute"],"item":item}),
    )
}
pub(super) async fn save<const K: bool, const B: bool>(
    reader: &PgPool,
    writer: &Writer,
    user: &str,
    raw: Option<&str>,
    input: &AppInput<K, B>,
) -> Reply {
    let pool = writer.0.as_ref().ok_or_else(paused)?;
    let (key, hash) = input.receipt.as_ref().ok_or_else(failed)?;
    let create = raw.is_none();
    let f = &input.fields;
    let fields = translate(f, create).ok_or_else(bad)?;
    let id = if let Some(raw) = raw {
        parse_uuid(raw).ok_or_else(|| crate::not_found(ENTRY))?
    } else {
        fresh(f.get("id").ok_or_else(bad)?).ok_or_else(bad)?
    };
    let add = if create {
        Some(proposed(reader, pool, user, id, f, &fields).await?)
    } else {
        None
    };
    let mut tx = pool.begin().await.map_err(lost)?;
    let receipt =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_app_entry($1,$2,$3,$4,$5,$6)")
            .bind(user)
            .bind(Uuid::new_v4())
            .bind(id)
            .bind(key)
            .bind(hash)
            .bind(add)
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| failure(e, create))?;
    let replay = receipt["replayed"].as_bool().ok_or_else(failed)?;
    if !create && !replay {
        let current = &receipt["snapshot"];
        let entry = &current["entry"];
        if (entry["entryKind"] == "food" && (f.contains_key("nutrients") || f.contains_key("name")))
            || (entry["entryKind"] == "quick_add"
                && (f.contains_key("quantity") || f.contains_key("servingLabel")))
        {
            return Err(bad());
        }
        let data = shared::revised(entry, &current["food"], &fields).map_err(|e| {
            if e.status().is_client_error() {
                bad()
            } else {
                failed()
            }
        })?;
        let saved = sqlx::query_scalar::<_, Option<Value>>(
            "SELECT public.kamille_api_edit_web_entry($1,$2,$3,$4)",
        )
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(id)
        .bind(data)
        .persistent(*PREPARE)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| failure(e, false))?
        .ok_or_else(failed)?;
        if saved["entry"]["id"] != id.to_string() {
            return Err(failed());
        }
    }
    tx.commit().await.map_err(lost)?;
    let mut reply = diary::by_ids(reader, writer, user, &[id], false).await?;
    if reply.status() == StatusCode::OK {
        if create {
            *reply.status_mut() = StatusCode::CREATED;
        }
        if replay {
            reply
                .headers_mut()
                .insert("idempotency-replayed", HeaderValue::from_static("true"));
        }
    }
    Ok(reply)
}
