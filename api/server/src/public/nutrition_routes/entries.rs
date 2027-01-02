use super::*;
use crate::{
    database::PREPARE, entry_mutations::valid_entry, entry_reads::by_id, nutri_mutations::day,
};
use std::collections::HashSet;
use uuid::Version;

const MACROS: [&str; 5] = ["caloriesKcal", "proteinG", "carbsG", "fatG", "fiberG"];
pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/nutrition/entries", post(add::<false>))
        .route("/api/nutrition/entries/batch", post(add::<true>))
        .route("/api/nutrition/entries/copy", post(copy))
        .route(
            "/api/nutrition/entries/{id}",
            patch(edit).delete(change_entry),
        )
        .route("/api/nutrition/entries/{id}/restore", post(change_entry))
        .route("/api/nutrition/entries/remove", post(remove_entries))
}

fn v4(v: &Value) -> Option<Uuid> {
    parse_uuid(v.as_str()?).filter(|id| id.get_version() == Some(Version::Random))
}

fn failure(e: sqlx::Error) -> Response {
    match e.as_database_error().and_then(|e| e.code()).as_deref() {
        Some("22023" | "22003" | "23514") => bad(),
        Some("K0003") => taken(),
        Some("K0004") => missing("Entry not found"),
        _ => safe(ApiError::database(e, "Failed to save entry")),
    }
}

async fn copy(
    State(reader): State<PgPool>,
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    Input { fields, .. }: Input<false>,
) -> Web {
    let date = fields
        .get("localDate")
        .and_then(Value::as_str)
        .and_then(day)
        .ok_or_else(bad)?;
    let copies = fields
        .get("copies")
        .and_then(Value::as_array)
        .filter(|a| (1..=100).contains(&a.len()))
        .ok_or_else(bad)?;
    let ids = copies
        .iter()
        .map(|c| v4(&c["id"]))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(bad)?;
    if ids.iter().collect::<HashSet<_>>().len() != copies.len() {
        return Err(taken());
    }
    let sources = copies
        .iter()
        .map(|c| c["entryId"].as_str().and_then(parse_uuid))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(bad)?;
    let mut data = json!({"localDate":date});
    if fields.contains_key("loggedHour") {
        data["loggedHour"] = json!(integer(&fields, "loggedHour", 23).ok_or_else(bad)?);
    }
    let mut rows = by_id(&reader, &user.id, &ids).await.map_err(safe)?;
    let mut retries = 0;
    while rows.len() < ids.len() {
        data["copies"] = Value::Array(
            sources
                .iter()
                .zip(&ids)
                .filter_map(|(source, id)| {
                    if rows.contains_key(id) {
                        None
                    } else {
                        Some(json!({"entryId":source,"id":id}))
                    }
                })
                .collect(),
        );
        let reply = crate::copy_mutations::write::<false>(
            writer(pool.clone())?,
            operation(&user),
            command(data.clone()),
        )
        .await;
        if reply.status() == StatusCode::CONFLICT {
            return Err(taken());
        }
        if reply.status() == StatusCode::NO_CONTENT {
            // A concurrent copy may win just some target IDs. The writer
            // rolls back every insert on conflict, so retry only missing
            // targets, with a fresh operation and a bounded retry budget.
            let current = by_id(&reader, &user.id, &ids).await.map_err(safe)?;
            if current.len() <= rows.len() || (retries >= 2 && current.len() < ids.len()) {
                return Err(ApiError::Web(
                    StatusCode::CONFLICT,
                    "The log changed. Open the day again.",
                )
                .into_response());
            }
            rows = current;
            retries += 1;
            continue;
        }
        let made = result(
            reply,
            "That food isn't in the log anymore. Open the day again.",
        )
        .await?;
        for entry in made["entries"].as_array().ok_or_else(failed)? {
            rows.insert(v4(&entry["id"]).ok_or_else(failed)?, Some(entry.clone()));
        }
        if rows.len() != ids.len() {
            return Err(failed());
        }
    }
    let entries: Vec<_> = ids
        .iter()
        .filter_map(|id| rows.remove(id).flatten())
        .collect();
    Ok((StatusCode::CREATED, Json(json!({"entries":entries}))).into_response())
}

fn macros(fields: &Fields) -> Option<[u32; 5]> {
    let mut counts = [0; 5];
    for (i, key) in MACROS.iter().enumerate() {
        if fields.contains_key(*key) {
            counts[i] = (number(fields, key, 0., if i == 0 { 10000. } else { 1000. })? * 100.)
                .round() as u32;
        }
    }
    Some(counts)
}
fn volume(fields: &Fields) -> Option<Option<i32>> {
    if fields.contains_key("volumeMl") {
        let ml = number(fields, "volumeMl", 0., 5000.)?;
        (ml > 0.).then_some(Some(((ml * 10.).round() as i32).max(1)))
    } else {
        Some(None)
    }
}

fn name(fields: &Fields) -> Option<&str> {
    let name = optional_text(fields, "name", 120)?;
    Some(if name.is_empty() { "Quick add" } else { name })
}

fn serving(fields: &Fields, max: usize) -> Option<Option<&str>> {
    if !fields.contains_key("servingLabel") {
        return Some(None);
    }
    let label = optional_text(fields, "servingLabel", max)?;
    (!label.is_empty()).then_some(Some(label))
}

fn quantity(fields: &Fields) -> Option<f64> {
    let n = number(fields, "servingQuantity", 0., 100.)?;
    (n > 0. && fixed(n, 2) > 0).then_some(n)
}

pub(in crate::public) fn batch_item(
    fields: &Fields,
    id: Uuid,
    food: Option<Uuid>,
) -> Option<Value> {
    let volume = volume(fields)?;
    let name = name(fields)?;
    let amounts = macros(fields)?;
    let label = serving(fields, 80)?;
    let n = if fields.contains_key("servingQuantity") {
        quantity(fields)?
    } else {
        1.
    };
    match fields.get("kind")?.as_str()? {
        "quick_add" if fields.contains_key("caloriesKcal") => Some(
            json!({"kind":"quick_add","id":id,"name":name,"macros100":amounts,"volumeMl10":volume}),
        ),
        "food" => Some(
            json!({"kind":"food","id":id,"foodId":food?,"servingLabel":label,"quantity":n,"quantity100":fixed(n,2),"volumeMl10":volume}),
        ),
        _ => None,
    }
}

// Client nutrition numbers for shared foods are never authoritative. Resolve
// the provider identity before beginning a transaction, as the batch path does.
pub(in crate::public) async fn resolve(
    reader: &PgPool,
    writer: &PgPool,
    user: &str,
    fields: &Fields,
) -> Result<Option<Uuid>, Response> {
    if let Some(value) = fields.get("foodId") {
        return value
            .as_str()
            .and_then(parse_uuid)
            .map(Some)
            .ok_or_else(bad);
    }
    let Some(external) = fields.get("external") else {
        return Ok(None);
    };
    let source = external["source"]
        .as_str()
        .filter(|s| matches!(*s, "open_food_facts" | "usda"))
        .ok_or_else(bad)?;
    let key = external["externalId"]
        .as_str()
        .map(js_trim)
        .filter(|s| !s.is_empty() && s.encode_utf16().count() <= 64)
        .ok_or_else(bad)?;
    let food=sqlx::query_scalar::<_,Uuid>("SELECT id FROM nutrition_foods WHERE user_id IS NULL AND source=$1 AND external_id=$2 AND deleted_at IS NULL LIMIT 1")
      .bind(source).bind(key).persistent(*PREPARE).fetch_optional(reader).await.map_err(failure)?;
    match food {
        Some(id) => Ok(Some(id)),
        None => providers::resolve(writer, user, source, key)
            .await
            .map(Some),
    }
}

async fn add<const BATCH: bool>(
    State(reader): State<PgPool>,
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    Input { fields, .. }: Input<false>,
) -> Web {
    let date = fields
        .get("localDate")
        .and_then(Value::as_str)
        .and_then(day)
        .ok_or_else(bad)?;
    let hour = integer(&fields, "loggedHour", 23).ok_or_else(bad)?;
    let minute = if !BATCH && fields.contains_key("loggedMinute") {
        integer(&fields, "loggedMinute", 59).ok_or_else(bad)?
    } else {
        0
    };
    let State(writer) = writer(pool)?;
    let mut ids = Vec::new();
    let mut rows = vec![];
    if BATCH {
        let entries = fields
            .get("entries")
            .and_then(Value::as_array)
            .filter(|rows| (1..=50).contains(&rows.len()))
            .ok_or_else(bad)?;
        for entry in entries {
            let id = v4(&entry["id"]).ok_or_else(bad)?;
            if ids.contains(&id) {
                return Err(taken());
            }
            ids.push(id);
            let f = entry.as_object().ok_or_else(bad)?;
            rows.push(
                batch_item(f, id, resolve(&reader, &writer, &user.id, f).await?).ok_or_else(bad)?,
            );
        }
    } else {
        let id = Uuid::new_v4();
        ids.push(id);
        rows.push(
            batch_item(
                &fields,
                id,
                resolve(&reader, &writer, &user.id, &fields).await?,
            )
            .ok_or_else(bad)?,
        );
    }

    let mut tx = writer.begin().await.map_err(failure)?;
    let mut reply = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_nutrition_batch($1,$2,'batch',$3,$4,$5)",
    )
    .bind(&user.id)
    .bind(Uuid::new_v4())
    .bind(date)
    .bind(hour)
    .bind(sqlx::types::Json(&rows))
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await
    .map_err(failure)?;
    if reply["code"] == "unexecuted" {
        // PostgreSQL's C collation cannot match Unicode labels such as
        // "½ TASSE" to "½ tasse". Resolve canonical labels in Rust and
        // have the restricted writer validate each against the locked food.
        tx.rollback().await.map_err(failure)?;
        let labels = canonical_labels(&reader, &user.id, &rows, &ids).await?;
        tx = writer.begin().await.map_err(failure)?;
        reply =
            sqlx::query_scalar("SELECT public.kamille_api_resolved_servings($1,$2,$3,$4,$5,$6)")
                .bind(&user.id)
                .bind(Uuid::new_v4())
                .bind(date)
                .bind(hour)
                .bind(sqlx::types::Json(&rows))
                .bind(labels)
                .persistent(*PREPARE)
                .fetch_one(&mut *tx)
                .await
                .map_err(failure)?;
    }
    if reply["code"] == "id_taken" {
        return Err(taken());
    }
    let entries = reply["entries"]
        .as_array()
        .filter(|v| v.len() == ids.len())
        .ok_or_else(failed)?;
    if !entries.iter().zip(&ids).all(|(e, id)| valid_entry(e, *id)) {
        return Err(failed());
    }
    // The common batch function always logs at minute zero. A single-entry
    // clock change stays in the same transaction and is never separately visible.
    let answer = if BATCH {
        json!({"entries":entries})
    } else {
        let mut entry = entries[0].clone();
        if minute != 0 {
            entry = sqlx::query_scalar::<_, Value>(
                "SELECT public.kamille_api_patch_nutrition_entry($1,$2,$3,$4,NULL,NULL)",
            )
            .bind(&user.id)
            .bind(Uuid::new_v4())
            .bind(ids[0])
            .bind(json!({"loggedMinute":minute}))
            .persistent(*PREPARE)
            .fetch_one(&mut *tx)
            .await
            .map_err(failure)?;
            if !valid_entry(&entry, ids[0]) || entry["loggedMinute"] != minute {
                return Err(failed());
            }
        }
        json!({"entry":entry})
    };
    tx.commit().await.map_err(failure)?;
    Ok((StatusCode::CREATED, Json(answer)).into_response())
}

fn servings(food: &Value) -> Vec<(&str, f64)> {
    let mut result: Vec<_> = food
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let name = js_trim(s["label"].as_str()?);
            let grams = s["gramWeight"].as_f64()?;
            (!name.is_empty() && grams > 0.).then_some((name, grams))
        })
        .collect();
    if result.is_empty() {
        result.push(("100 g", 100.))
    }
    result
}
fn lookup<'a>(list: &[(&'a str, f64)], label: &str) -> Option<(&'a str, f64)> {
    let label = label.to_lowercase();
    list.iter()
        .find(|(name, _)| name.to_lowercase() == label)
        .or_else(|| {
            if matches!(label.as_str(), "100 g" | "100g") {
                list.iter().find(|(_, g)| (g - 100.).abs() < 0.01)
            } else {
                None
            }
        })
        .copied()
}
fn unknown(list: &[(&str, f64)]) -> Response {
    let names: Vec<_> = list
        .iter()
        .map(|(label, grams)| format!("\"{label}\": {grams} g"))
        .collect();
    let text = if names.is_empty() {
        "This entry has no serving to choose.".into()
    } else {
        format!(
            "This food has no serving with that name. Choose one of {}.",
            names.join(", ")
        )
    };
    (StatusCode::BAD_REQUEST, Json(json!({"error":text}))).into_response()
}
pub(in crate::public) async fn canonical_labels(
    reader: &PgPool,
    user: &str,
    rows: &[Value],
    ids: &[Uuid],
) -> Result<Vec<Option<String>>, Response> {
    let existing = by_id(reader, user, ids).await.map_err(safe)?;
    let food_ids = rows
        .iter()
        .filter_map(|r| r["foodId"].as_str().and_then(parse_uuid))
        .collect::<Vec<_>>();
    let foods=sqlx::query_as::<_,(Uuid,Value)>("SELECT id,servings FROM nutrition_foods WHERE id=ANY($1) AND (user_id IS NULL OR user_id=$2) AND deleted_at IS NULL")
        .bind(food_ids).bind(user).persistent(*PREPARE).fetch_all(reader).await.map_err(failure)?
        .into_iter().collect::<std::collections::HashMap<_,_>>();
    rows.iter()
        .zip(ids)
        .map(|(row, id)| {
            if row["kind"] != "food" || existing.contains_key(id) {
                return Ok(None);
            }
            let food = row["foodId"]
                .as_str()
                .and_then(parse_uuid)
                .ok_or_else(bad)?;
            let stored = foods.get(&food).ok_or_else(|| missing("Food not found"))?;
            let list = servings(stored);
            let selected = if let Some(label) = row["servingLabel"].as_str() {
                lookup(&list, label).ok_or_else(|| unknown(&list))?.0
            } else {
                stored
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|s| s["isDefault"] == true)
                    .filter_map(|s| s["label"].as_str())
                    .map(js_trim)
                    .find(|label| list.iter().any(|(name, _)| name == label))
                    .unwrap_or(list[0].0)
            };
            Ok(Some(selected.to_owned()))
        })
        .collect()
}
fn rounded(n: f64) -> f64 {
    (n * 100.).round() / 100.
}
fn drink(grams: f64, density: f64) -> Option<f64> {
    let value = (grams * density / 100. * 10.).round() / 10.;
    (value > 0.).then_some(value)
}
pub(in crate::public) fn revised(
    current: &Value,
    food: &Value,
    fields: &Fields,
) -> Result<Value, Response> {
    let mut data = current.clone();
    let record = data.as_object_mut().ok_or_else(failed)?;
    for key in ["id", "entryKind", "foodId", "brand"] {
        record.remove(key);
    }
    if current["entryKind"] == "food"
        && MACROS
            .iter()
            .chain(["name"].iter())
            .any(|k| fields.contains_key(*k))
    {
        return Err(ApiError::Web(
            StatusCode::BAD_REQUEST,
            "Only a quick add's name and numbers can be changed",
        )
        .into_response());
    }
    if fields.contains_key("localDate") {
        data["localDate"] = json!(fields["localDate"].as_str().and_then(day).ok_or_else(bad)?)
    }
    for (key, max) in [("loggedHour", 23), ("loggedMinute", 59)] {
        if fields.contains_key(key) {
            data[key] = json!(integer(fields, key, max).ok_or_else(bad)?);
        }
    }
    if fields.contains_key("name") {
        data["foodName"] = json!(name(fields).ok_or_else(bad)?);
    }
    let label = serving(fields, 1000).ok_or_else(bad)?;
    if fields.contains_key("servingQuantity") || label.is_some() {
        let old = current["servingQuantity"].as_f64().ok_or_else(failed)?;
        let new = if fields.contains_key("servingQuantity") {
            quantity(fields).ok_or_else(bad)?
        } else {
            old
        };
        let previous = current["servingLabel"].as_str();
        let keep =
            label.is_none_or(|s| previous.is_some_and(|p| p.to_lowercase() == s.to_lowercase()));
        let list = if food.is_null() {
            vec![]
        } else {
            servings(&food["servings"])
        };
        let mut volume = current["volumeMl"].as_f64().map(|v| v * new / old);
        if let Some((label, grams)) = label.or(previous).and_then(|s| lookup(&list, s)) {
            let factor = grams * new / 100.;
            let grams = rounded(grams * new);
            data["gramWeight"] = json!(grams);
            data["servingLabel"] = json!(label);
            for key in MACROS {
                data[key] = json!(rounded(food[key].as_f64().unwrap_or(0.) * factor));
            }
            if let Some(before) = current["gramWeight"].as_f64().filter(|g| *g > 0.)
                && grams > 0.
                && let Some(ml) = current["volumeMl"].as_f64()
            {
                let density = food["fluidMlPer100g"].as_f64().unwrap_or(0.);
                volume = Some(if drink(before, density) == Some(ml) {
                    drink(grams, density).unwrap_or(ml * grams / before)
                } else {
                    ml * grams / before
                });
            }
        } else if keep {
            // The entry remains editable after its old serving disappears.
            let ratio = if old > 0. { new / old } else { 1. };
            for key in MACROS.into_iter().chain(["gramWeight"]) {
                if let Some(v) = current[key].as_f64() {
                    data[key] = json!(rounded(v * ratio));
                }
            }
        } else {
            if list.is_empty()
                && let Some(label) = previous
            {
                return Err((StatusCode::BAD_REQUEST,Json(json!({"error":format!("This food has no serving with that name. Choose one of \"{label}\".")}))).into_response());
            }
            return Err(unknown(&list));
        }
        data["servingQuantity"] = json!(fixed(new, 2) as f64 / 100.);
        data["volumeMl"] = json!(volume.map(|ml| (ml * 10.).round().max(1.) / 10.));
    }
    if let Some(v) = fields.get("volumeMl") {
        data["volumeMl"] = if v.is_null() {
            Value::Null
        } else {
            json!(volume(fields).flatten().ok_or_else(bad)? as f64 / 10.)
        };
    }
    for (key, n) in MACROS.into_iter().zip(macros(fields).ok_or_else(bad)?) {
        if fields.contains_key(key) {
            data[key] = json!(f64::from(n) / 100.);
        }
    }
    Ok(data)
}

async fn edit(
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
    Input { fields, .. }: Input<false>,
) -> Web {
    let id = parse_uuid(&raw).ok_or_else(|| missing("Entry not found"))?;
    let State(pool) = writer(pool)?;
    let mut tx = pool.begin().await.map_err(failure)?;
    let current = sqlx::query_scalar::<_, Option<Value>>(
        "SELECT public.kamille_api_edit_web_entry($1,NULL,$2,NULL)",
    )
    .bind(&user.id)
    .bind(id)
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await
    .map_err(failure)?
    .ok_or_else(|| missing("Entry not found"))?;
    let data = revised(&current["entry"], &current["food"], &fields)?;
    let saved = sqlx::query_scalar::<_, Option<Value>>(
        "SELECT public.kamille_api_edit_web_entry($1,$2,$3,$4)",
    )
    .bind(&user.id)
    .bind(Uuid::new_v4())
    .bind(id)
    .bind(data)
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await
    .map_err(failure)?
    .ok_or_else(failed)?;
    if !valid_entry(&saved["entry"], id) {
        return Err(failed());
    }
    tx.commit().await.map_err(failure)?;
    Ok(Json(json!({"entry":saved["entry"]})).into_response())
}

async fn change_entry(
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    method: Method,
    uri: Uri,
    Path(id): Path<String>,
) -> Web {
    const MISSING: &str = "Entry not found";
    parse_uuid(&id).ok_or_else(|| missing(MISSING))?;
    let restore = method == Method::POST;
    let Json(value) = crate::entry_mutations::write(
        writer(pool)?,
        operation(&user),
        method,
        uri,
        command(json!({})),
    )
    .await
    .map_err(|e| error(e, MISSING))?;
    Ok(Json(if restore {
        json!({"entry":value})
    } else {
        value
    })
    .into_response())
}

async fn remove_entries(
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    Input { fields, .. }: Input<false>,
) -> Web {
    let reply = crate::remove_mutations::write(
        writer(pool)?,
        operation(&user),
        command(json!({"ids":fields.get("ids")})),
    )
    .await
    .map_err(|e| error(e, "Entry not found"))?;
    Ok(reply.into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn measured_volume_tracks_the_food_while_a_manual_volume_scales() {
        let mut entry = json!({"entryKind":"food","servingQuantity":1,"servingLabel":"cup","gramWeight":120,"volumeMl":240});
        let food = json!({"servings":[{"label":"cup","gramWeight":110},{"label":"mug","gramWeight":190}],"fluidMlPer100g":200,"caloriesKcal":45});
        let fields = json!({"servingLabel":"MUG","servingQuantity":1.5});
        let fields = fields.as_object().unwrap();
        let edited = revised(&entry, &food, fields).unwrap();
        assert_eq!(edited["servingLabel"], "mug");
        assert_eq!(edited["volumeMl"].as_f64(), Some(570.));
        assert_eq!(edited["caloriesKcal"].as_f64(), Some(128.25));
        entry["volumeMl"] = json!(100);
        let edited = revised(&entry, &food, fields).unwrap();
        assert_eq!(edited["volumeMl"].as_f64(), Some(237.5));
    }
}
