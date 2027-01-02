use super::*;
use routes::{entries, recipes::AMOUNT};
use sqlx::{Postgres, Transaction};
type Tx<'a> = Transaction<'a, Postgres>;

pub(super) fn canonical(v: &mut Value) {
    match v {
        Value::Array(a) => a.iter_mut().for_each(canonical),
        Value::Object(o) => o.values_mut().for_each(canonical),
        Value::Number(n) if n.is_f64() => {
            if let Some(f) = n.as_f64().filter(|f| f.fract() == 0. && f.abs() < 9e15) {
                *v = json!(f as i64)
            }
        }
        _ => {}
    }
}

pub(super) fn operation(name: &str) -> Option<&'static str> {
    Some(match name {
        "log_recipe" => "log_recipe",
        "log_food_entry" => "log_food",
        "log_quick_add" => "log_quick_add",
        "log_water" => "water",
        "set_nutrition_day_status" => "set_day_status",
        "update_food_entry" => "update_entry",
        "delete_food_entry" => "delete_entry",
        "restore_food_entry" => "restore_entry",
        _ => return None,
    })
}

fn failed(error: sqlx::Error) -> Value {
    match error.as_database_error().and_then(|e| e.code()).as_deref() {
        Some("K0005") => conflict(),
        Some("K0004" | "K0006") => refused("The original entry no longer exists."),
        _ => lost(error),
    }
}
fn conflict() -> Value {
    refused(contract::REUSED_ID)
}

// Match stableJson in muse/nutrition.ts, including explicitly undefined
// optional fields constructed by the old connector before hashing.
fn fingerprint(op: &str, args: &Value, date: &Value) -> String {
    let mut v = args.clone();
    let optional: &[&str] = match op {
        "log_recipe" => {
            v.as_object_mut().unwrap().remove("clientRequestId");
            v["tool"] = json!("log_recipe");
            &[]
        }
        "log_food" => {
            v["kind"] = json!("food");
            if let Some(ext) = v.get_mut("external") {
                for key in ["brand", "barcode", "extraNutrients"] {
                    if ext[key].is_null() {
                        ext[key] = Value::Null;
                    }
                }
            }
            &[
                "loggedMinute",
                "foodId",
                "external",
                "servingLabel",
                "servingQuantity",
            ]
        }
        "log_quick_add" => {
            v["kind"] = json!("quick_add");
            &["name", "proteinG", "carbsG", "fatG", "fiberG"]
        }
        _ => &[],
    };
    if op.ends_with("_entry") {
        v["operation"] = json!(op)
    } else {
        v["localDate"] = date.clone()
    }
    canonical(&mut v);
    v.sort_all_objects();
    let mut fields = std::collections::BTreeMap::new();
    for (key, value) in v.as_object().unwrap() {
        fields.insert(key.as_str(), value.to_string());
    }
    for key in optional {
        fields.entry(*key).or_insert_with(|| "undefined".into());
    }
    let body = fields
        .into_iter()
        .map(|(k, v)| format!("{}:{v}", json!(k)))
        .collect::<Vec<_>>()
        .join(",");
    hex::encode(Sha256::digest(format!("{{{body}}}")))
}

/// Added to the answer when the day could not be read after the change.
const WITHOUT_DAY: &str = " It is saved, so do not repeat this call. The day could not be read right now and is left out: get_nutrition_day has it.";

impl Food<'_> {
    async fn receipt(&self, tx: &mut Tx<'_>, action: &str, d: &Value) -> Result<Value> {
        sqlx::query_scalar("SELECT public.kamille_api_connector_food($1,$2,$3)")
            .bind(self.hash)
            .bind(action)
            .bind(d)
            .persistent(*PREPARE)
            .fetch_one(&mut **tx)
            .await
            .map_err(failed)
    }
    /// The day of a saved change, or null.
    async fn day_of(&self, d: &Value) -> Value {
        seen(self.day(d).await).map_or(Value::Null, |mut d| d["day"].take())
    }
    async fn totals(&self, date: &Value) -> Value {
        match self.day_of(&json!({"localDate":date})).await {
            Value::Null => Value::Null,
            day => json!({"date":date,"totals":day["totals"]}),
        }
    }
    pub(super) async fn write(&self, op: &str, mut d: Value) -> Result<Value> {
        if let Some(oz) = d["volumeFlOz"].as_f64() {
            if d.get("volumeMl").is_some() {
                return Err(unavailable());
            }
            d.as_object_mut().unwrap().remove("volumeFlOz");
            d["volumeMl"] = json!(oz * 29.5735);
        }
        let edit = op.ends_with("_entry");
        let date = if edit && d["localDate"].is_null() {
            None
        } else {
            Some(self.date(&d).await?)
        };
        let mut meta = json!({"user":self.user,"date":date,"implicit":d["localDate"].is_null(),"entryId":d["entryId"],"clientRequestId":d["clientRequestId"],"operation":op});
        if op == "log_recipe" {
            meta["operation"] = json!("log_food");
            let unit = match (d.get("servings"), d.get("grams")) {
                (Some(_), None) => "servings",
                (None, Some(_)) => "grams",
                _ => return Err(refused("Pass either servings or grams.")),
            };
            d["amount"] = d.as_object_mut().unwrap().remove(unit).unwrap();
            d["unit"] = json!(unit);
        }
        let mut tx = self.db.begin().await.map_err(failed)?;
        if op == "water" {
            let amount = d["volumeMl"]
                .as_f64()
                .filter(|n| *n > 0. && *n <= 5000.)
                .ok_or_else(unavailable)?;
            meta["volume10"] = json!(((amount * 10.).round() as i32).max(1));
            meta["loggedHour"] = d["loggedHour"].clone();
            meta["loggedMinute"] = json!(d["loggedMinute"].as_u64().unwrap_or(0));
            let mut saved = self.receipt(&mut tx, "water", &meta).await?;
            tx.commit().await.map_err(failed)?;
            let day = self.day_of(&saved["water"]).await;
            saved["fluid"] = day["fluid"].clone();
            let without = if day.is_null() { WITHOUT_DAY } else { "" };
            return Ok(tool(format!("Water log recorded.{without}"), &saved));
        }
        let mut prior = self.receipt(&mut tx, "probe", &meta).await?;
        let mut prepared = None;
        if prior["hash"].is_null() && matches!(op, "log_food" | "log_quick_add") {
            // Provider requests cannot hold a database connection or lock.
            tx.rollback().await.map_err(failed)?;
            let mut fields = d.as_object().ok_or_else(unavailable)?.clone();
            fields.insert("kind".into(), json!(&op[4..]));
            let food = entries::resolve(self.reader, self.db, self.user, &fields)
                .await
                .map_err(|e| unread(e, unavailable))?;
            let key = Uuid::new_v4();
            let rows = [entries::batch_item(&fields, key, food).ok_or_else(unavailable)?];
            let labels = entries::canonical_labels(self.reader, self.user, &rows, &[key])
                .await
                .map_err(|e| unread(e, unavailable))?;
            prepared = Some((key, rows, labels));
            tx = self.db.begin().await.map_err(failed)?;
            prior = self.receipt(&mut tx, "probe", &meta).await?;
        }
        let hash = fingerprint(op, &d, &prior["date"]);
        let replayed = !prior["hash"].is_null();
        let mut previous = Value::Null;
        let current = if replayed {
            if prior["hash"] != hash {
                return Err(conflict());
            }
            prior
        } else {
            if op == "log_recipe" {
                let data = json!({"localDate":date,"loggedHour":d["loggedHour"],"loggedMinute":d["loggedMinute"].as_u64().unwrap_or(0),"unit":d["unit"],"amount":d["amount"]});
                let saved: Value =
                    sqlx::query_scalar("SELECT public.kamille_api_save_recipe($1,$2,'log',$3,$4)")
                        .bind(self.user)
                        .bind(Uuid::new_v4())
                        .bind(id(&d["recipeId"])?)
                        .bind(data)
                        .persistent(*PREPARE)
                        .fetch_one(&mut *tx)
                        .await
                        .map_err(failed)?;
                match saved["code"].as_str() {
                    Some("not_found") => return Err(recipes::missing()),
                    Some("unexecuted") => return Err(refused(AMOUNT)),
                    _ => {}
                }
                meta["entryId"] = json!(id(&saved["id"])?);
            } else if let Some((key, rows, labels)) = prepared {
                let saved: Value = sqlx::query_scalar(
                    "SELECT public.kamille_api_resolved_servings($1,$2,$3,$4,$5,$6)",
                )
                .bind(self.user)
                .bind(Uuid::new_v4())
                .bind(date)
                .bind(d["loggedHour"].as_i64().ok_or_else(unavailable)? as i32)
                .bind(json!(rows))
                .bind(labels)
                .persistent(*PREPARE)
                .fetch_one(&mut *tx)
                .await
                .map_err(failed)?;
                if id(&saved["entries"][0]["id"])? != key {
                    return Err(unavailable());
                }
                if let Some(minute) = d["loggedMinute"].as_u64().filter(|n| *n != 0) {
                    let patched: Value = sqlx::query_scalar(
                        "SELECT public.kamille_api_patch_nutrition_entry($1,$2,$3,$4,NULL,NULL)",
                    )
                    .bind(self.user)
                    .bind(Uuid::new_v4())
                    .bind(key)
                    .bind(json!({"loggedMinute":minute}))
                    .persistent(*PREPARE)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(failed)?;
                    if patched["loggedMinute"] != minute {
                        return Err(unavailable());
                    }
                }
                meta["entryId"] = json!(key);
            } else if edit {
                let key = id(&d["entryId"])?;
                if op == "update_entry" {
                    let current: Option<Value> = sqlx::query_scalar(
                        "SELECT public.kamille_api_edit_web_entry($1,NULL,$2,NULL)",
                    )
                    .bind(self.user)
                    .bind(key)
                    .persistent(*PREPARE)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(failed)?;
                    let current = current.ok_or_else(unavailable)?;
                    let fields = d.as_object().ok_or_else(unavailable)?;
                    if fields.len() <= 2
                        || (current["entry"]["entryKind"] == "quick_add"
                            && (fields.contains_key("servingLabel")
                                || fields.contains_key("servingQuantity")))
                    {
                        return Err(unavailable());
                    }
                    previous = current["entry"]["localDate"].clone();
                    let change = entries::revised(&current["entry"], &current["food"], fields)
                        .map_err(|_| unavailable())?;
                    let result: Option<Value> =
                        sqlx::query_scalar("SELECT public.kamille_api_edit_web_entry($1,$2,$3,$4)")
                            .bind(self.user)
                            .bind(Uuid::new_v4())
                            .bind(key)
                            .bind(change)
                            .persistent(*PREPARE)
                            .fetch_one(&mut *tx)
                            .await
                            .map_err(failed)?;
                    if result.is_none() {
                        return Err(unavailable());
                    }
                } else {
                    sqlx::query("SELECT public.kamille_api_write_entry($1,$2,$3,$4,NULL,NULL)")
                        .bind(self.user)
                        .bind(Uuid::new_v4())
                        .bind(op.trim_end_matches("_entry"))
                        .bind(key)
                        .persistent(*PREPARE)
                        .execute(&mut *tx)
                        .await
                        .map_err(failed)?;
                }
            } else {
                sqlx::query(
                    "SELECT public.kamille_api_write_nutrition_day($1,$2,$3,$4,$5,$6,NULL,NULL)",
                )
                .bind(self.user)
                .bind(Uuid::new_v4())
                .bind(date)
                .bind(d["status"].as_str())
                .bind(true)
                .bind(d["notes"].as_str().filter(|s| !s.is_empty()))
                .persistent(*PREPARE)
                .execute(&mut *tx)
                .await
                .map_err(failed)?;
            }
            meta["hash"] = json!(hash);
            self.receipt(&mut tx, "finish", &meta).await?
        };
        tx.commit().await.map_err(failed)?;
        let mut reply = json!({"replayed":replayed});
        if op == "set_day_status" {
            reply["day"] = self.day_of(&json!({"localDate":current["date"]})).await;
        } else {
            reply["entry"] = current["entry"].clone();
            if edit {
                let day = &current["entry"]["localDate"];
                reply["day"] = self.totals(day).await;
                if !previous.is_null() && previous != *day {
                    reply["previousDay"] = self.totals(&previous).await;
                }
            }
        }
        let partial = ["day", "previousDay"]
            .iter()
            .any(|k| reply.get(k).is_some_and(Value::is_null));
        let done = if replayed {
            "Already recorded."
        } else {
            "Nutrition change saved."
        };
        let without = if partial { WITHOUT_DAY } else { "" };
        Ok(tool(format!("{done}{without}"), &reply))
    }
}
