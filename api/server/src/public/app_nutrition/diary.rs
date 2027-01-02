//! Mobile projections strip browser addresses and resolve files as the
//! authenticated owner. One missing image must not hide the rest of a day.
mod entries;
use super::{change::*, *};
use crate::{
    database::PREPARE,
    nutrition_day::{time, web_day},
    nutrition_macros::nutrients,
    public::nutrition_routes::{day, food_pictures},
};
use chrono::NaiveDate;
use kamille_platform::{files, preferences};

const WATER: &str = "Water log not found.";

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/nutrition/days/{date}",
            get(read).patch(write::<true, true>),
        )
        .route("/api/v1/nutrition/entries", post(write::<true, true>))
        .route("/api/v1/nutrition/entries/copy", post(write::<true, true>))
        .route(
            "/api/v1/nutrition/entries/{id}",
            delete(write::<true, false>).patch(write::<true, true>),
        )
        .route(
            "/api/v1/nutrition/entries/{id}/restore",
            post(write::<true, false>),
        )
        .route("/api/v1/nutrition/fluid-goal", put(write::<true, true>))
        .route(
            "/api/v1/nutrition/statistics",
            get(crate::nutrition_stats::statistics),
        )
        .route("/api/v1/nutrition/water", post(write::<true, true>))
        .route("/api/v1/nutrition/water/{id}", delete(write::<true, false>))
        .route(
            "/api/v1/nutrition/water/{id}/restore",
            post(write::<true, false>),
        )
}

fn action(path: &str, method: &Method) -> Option<&'static str> {
    Some(match (path.strip_prefix("/api/v1/nutrition/")?, method) {
        ("days/{date}", &Method::PATCH) => "nutrition.patchDay",
        ("water", &Method::POST) => "nutrition.postWater",
        ("water/{id}", &Method::DELETE) => "nutrition.removeWater",
        ("water/{id}/restore", &Method::POST) => "nutrition.undoRemoveWater",
        ("fluid-goal", &Method::PUT) => "nutrition.putFluidGoal",
        ("entries", &Method::POST) => "nutrition.postEntry",
        ("entries/copy", &Method::POST) => "nutrition.postEntryCopies",
        ("entries/{id}", &Method::PATCH) => "nutrition.patchEntry",
        ("entries/{id}", &Method::DELETE) => "nutrition.deleteEntry",
        ("entries/{id}/restore", &Method::POST) => "nutrition.restoreEntry",
        _ => return None,
    })
}

fn copies(fields: &Fields) -> Option<Value> {
    let entries = fields.get("entries")?.as_array()?;
    if !(1..=100).contains(&entries.len()) {
        return None;
    }
    let mut rows = Vec::with_capacity(entries.len());
    for row in entries {
        rows.push(json!({"id":fresh(&row["id"])?,"entryId":parse_uuid(row["entryId"].as_str()?)?}))
    }
    let mut data = json!({"copies":rows,"localDate":diary::date(fields.get("date")?.as_str()?)?});
    timed(&mut data, fields, false)?;
    Some(data)
}

fn command(action: &str, fields: &Fields) -> Option<Value> {
    match action {
        "nutrition.postWater" => {
            let mut data = json!({"id":fresh(fields.get("id")?)?,"volumeTenthsMl":(number(fields.get("volumeMl")?,0.1,5000.)?*10.).round() as i32});
            timed(&mut data, fields, true)?;
            Some(data)
        }
        "nutrition.putFluidGoal" => {
            Some(json!({"goalMl":number(fields.get("goalMl")?,500.,8000.)?.round() as i32}))
        }
        "nutrition.postEntryCopies" => copies(fields),
        "nutrition.patchDay" => {
            let mut data = json!({});
            if let Some(v) = fields.get("notes") {
                data["notes"] = json!(optional(v, 2000)?)
            }
            if let Some(v) = fields.get("status") {
                if !matches!(v.as_str()?, "normal" | "incomplete" | "fasting") {
                    return None;
                }
                data["status"] = v.clone()
            }
            (!data.as_object()?.is_empty()).then_some(data)
        }
        "nutrition.removeWater"
        | "nutrition.undoRemoveWater"
        | "nutrition.deleteEntry"
        | "nutrition.restoreEntry" => Some(json!({})),
        _ => None,
    }
}

async fn write<const KEY: bool, const BODY: bool>(change: Change<KEY, BODY>) -> Response {
    answer(save(change).await)
}

async fn save<const KEY: bool, const BODY: bool>(change: Change<KEY, BODY>) -> Reply {
    let pool = change.pool()?;
    let action = action(change.path.as_str(), &change.input.method).ok_or_else(failed)?;
    if matches!(action, "nutrition.postEntry" | "nutrition.patchEntry") {
        return entries::save(
            &change.reader,
            &change.writer,
            &change.user.id,
            change.id(),
            &change.input,
        )
        .await;
    }
    let data = command(action, &change.input.fields);
    let body = change.body(change.envelope(data), refused)?;
    let (db, verified) = (State(pool), change.verified());
    let (method, uri) = (change.input.method.clone(), change.uri.clone());
    let reply = match action {
        "nutrition.patchDay" => crate::day_mutations::write(db, verified, uri, body)
            .await
            .into_response(),
        "nutrition.postWater" => crate::mutations::log_water(db, verified, uri, body)
            .await
            .into_response(),
        "nutrition.removeWater" | "nutrition.undoRemoveWater" => {
            let id = Path(change.params["id"].clone());
            crate::mutations::water(db, verified, id, method, uri, body)
                .await
                .into_response()
        }
        "nutrition.putFluidGoal" => crate::fluid_mutations::write::<true>(db, verified, body)
            .await
            .into_response(),
        "nutrition.postEntryCopies" => {
            crate::copy_mutations::write::<true>(db, verified, body).await
        }
        "nutrition.deleteEntry" | "nutrition.restoreEntry" => {
            crate::entry_mutations::write(db, verified, method, uri, body)
                .await
                .into_response()
        }
        _ => failed(),
    };
    if unexecuted(&reply) {
        return Err(refused());
    }
    let missing = match action {
        "nutrition.removeWater" | "nutrition.undoRemoveWater" => WATER,
        _ => ENTRY,
    };
    let saved = saved(reply, || crate::not_found(missing)).await?;
    if let Some(done) = saved.empty() {
        return Ok(done);
    }
    let Change {
        reader,
        writer,
        user,
        params,
        ..
    } = change;
    let response = match action {
        "nutrition.patchDay" => {
            read(
                State(reader),
                Extension(writer),
                Extension(user),
                Path(params["date"].clone()),
            )
            .await?
        }
        "nutrition.putFluidGoal" => goal(&reader, &user.id).await?,
        "nutrition.postWater" | "nutrition.undoRemoveWater" => {
            water(&reader, &user.id, saved.id()?).await?
        }
        "nutrition.postEntryCopies" => {
            let ids: Option<Vec<_>> = saved.result["ids"]
                .as_array()
                .ok_or_else(failed)?
                .iter()
                .map(|v| parse_uuid(v.as_str()?))
                .collect();
            by_ids(&reader, &writer, &user.id, &ids.ok_or_else(failed)?, true).await?
        }
        "nutrition.restoreEntry" => {
            by_ids(&reader, &writer, &user.id, &[saved.id()?], false).await?
        }
        _ => return Err(failed()),
    };
    Ok(saved.show(response))
}

pub(super) fn date(text: &str) -> Option<NaiveDate> {
    let date = text.parse::<NaiveDate>().ok()?;
    (("1900-01-01"..="2100-12-31").contains(&text) && date.to_string() == text).then_some(date)
}
fn invalid_date() -> Response {
    invalid(
        true,
        "date",
        "date must be a day such as 2026-12-01, from 1900-01-01 to 2100-12-31",
    )
}

fn file_id(path: &Value) -> Option<Uuid> {
    parse_uuid(
        path.as_str()?
            .strip_prefix("/api/files/")?
            .strip_suffix("/view")?,
    )
}

pub(in crate::public) async fn links(
    pool: &Writer,
    user: &str,
    id: Uuid,
) -> (Option<String>, Option<String>) {
    tokio::join!(
        files::loadable(pool.0.as_ref(), user, Some(id), None),
        files::loadable(pool.0.as_ref(), user, Some(id), Some("medium"))
    )
}

async fn entries(
    reader: &PgPool,
    writer: &Writer,
    user: &str,
    items: &[Value],
) -> Result<Vec<Value>, Response> {
    let views = food_pictures::pictures(reader, user, items)
        .await
        .map_err(lost)?;
    let mut cache = HashMap::new();
    let mut out = Vec::with_capacity(items.len());
    for e in items {
        let food = e["id"].as_str().and_then(|id| views.get(id));
        let picture = match food.map(|v| &v["picture"]) {
            Some(pic) if file_id(&pic["url"]).is_some() => {
                let id = file_id(&pic["url"]).ok_or_else(failed)?;
                if let std::collections::hash_map::Entry::Vacant(slot) = cache.entry(id) {
                    slot.insert(links(writer, user, id).await);
                }
                let (url, thumbnail) = &cache[&id];
                json!({"id":id,"kind":pic["kind"],"url":url,"thumbnailUrl":thumbnail,
                    "width":pic["width"],"height":pic["height"],"credit":pic["credit"]})
            }
            _ => Value::Null,
        };
        out.push(json!({"id":e["id"],"date":e["localDate"],"time":time(e),"kind":e["entryKind"],
            "foodId":e["foodId"],"name":e["foodName"],"brand":e["brand"],
            "servingLabel":e["servingLabel"],"quantity":e["servingQuantity"],"grams":e["gramWeight"],
            "nutrients":nutrients(e),"volumeMl":e["volumeMl"],"picture":picture,
            "pictureExpected":food.is_some_and(|v|v["looking"]==true||v["saving"]==true)}));
    }
    Ok(out)
}

pub(in crate::public) async fn by_ids(
    reader: &PgPool,
    writer: &Writer,
    user: &str,
    ids: &[Uuid],
    many: bool,
) -> Reply {
    let mut rows = crate::entry_reads::by_id(reader, user, ids)
        .await
        .map_err(unread)?;
    let ordered: Vec<_> = ids
        .iter()
        .filter_map(|id| rows.remove(id).flatten())
        .collect();
    let mut items = entries(reader, writer, user, &ordered).await?;
    if many {
        return Ok(Json(json!({"entries":items})).into_response());
    }
    items.pop().map(|v|Json(v).into_response()).ok_or_else(||
        (StatusCode::NOT_FOUND,Json(json!({"error":{"code":"not_found","message":"Entry not found.","missing":"entry"}}))).into_response())
}

async fn read(
    State(reader): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Reply {
    let d = date(&raw).ok_or_else(invalid_date)?;
    let data = web_day(&reader, &user.id, d).await.map_err(unread)?;
    let items = data["entries"].as_array().ok_or_else(failed)?;
    let entries = entries(&reader, &writer, &user.id, items).await?;
    let mut photos = day::photos(&reader, &user.id, d).await.map_err(lost)?;
    for photo in &mut photos {
        let (full, small) = match file_id(&photo["url"]) {
            Some(id) => links(&writer, &user.id, id).await,
            None => (None, None),
        };
        photo.as_object_mut().ok_or_else(failed)?.remove("thumbUrl");
        photo["url"] = json!(full);
        photo["thumbnailUrl"] = json!(small);
    }
    let fluid = &data["fluid"];
    let logs: Vec<_> = fluid["water"]
        .as_array()
        .ok_or_else(failed)?
        .iter()
        .map(|w| json!({"id":w["id"],"date":d,"time":time(w),"volumeMl":w["volumeMl"]}))
        .collect();
    Ok(Json(json!({"date":d,"status":data["status"],"notes":data["notes"],"totals":nutrients(&data["totals"]),
        "targets":data["program"].get("targets").map(nutrients),"weightKg":data["weighInKg"],
        "fluid":{"goalMl":fluid["goalMl"],"totalMl":fluid["totalMl"],"waterMl":fluid["waterMl"],
            "drinksMl":fluid["drinksMl"],"water":logs},"entries":entries,"photos":photos})).into_response())
}

async fn water(reader: &PgPool, user: &str, id: Uuid) -> Reply {
    let water=sqlx::query_scalar::<_,Value>("SELECT jsonb_build_object('id',id,'date',local_date,
          'time',lpad(logged_hour::text,2,'0')||':'||lpad(logged_minute::text,2,'0'),'volumeMl',volume_ml)
         FROM public.nutrition_water_logs WHERE user_id=$1 AND id=$2 AND deleted_at IS NULL")
        .bind(user).bind(id).persistent(*PREPARE).fetch_optional(reader).await.map_err(lost)?
        .ok_or_else(||crate::not_found("Water log not found."))?;
    Ok(Json(water).into_response())
}
async fn goal(reader: &PgPool, user: &str) -> Reply {
    let ml = preferences::fluid_goal_of(reader, user)
        .await
        .map_err(lost)?;
    Ok(Json(json!({"goalMl":ml})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn diary_dates_reject_out_of_contract_segments() {
        for raw in [
            "2019-02-29",
            "2026-2-03",
            "1899-12-31",
            "2101-01-01",
            "2026-01-02T00:00Z",
        ] {
            assert!(date(raw).is_none())
        }
        assert!(date("2024-02-29").is_some());
    }
    #[test]
    fn time_and_rounding_follow_the_app_contract() {
        for raw in [
            "8:30", "24:00", "12:60", "-1:00", "00:0 ", "02:03:00", "１２:3",
        ] {
            assert_eq!(clock(&json!(raw)), None)
        }
        let mut f = json!({"id":"69FA7829-E6B5-4AD3-A96D-5B8EBE4DD32A","time":"23:59","date":"2024-02-29","volumeMl":312.35,"userId":"other","key":"ignored"});
        assert_eq!(
            command("nutrition.postWater", f.as_object().unwrap()),
            Some(
                json!({"id":"69fa7829-e6b5-4ad3-a96d-5b8ebe4dd32a","loggedHour":23,"loggedMinute":59,"localDate":"2024-02-29","volumeTenthsMl":3124})
            )
        );
        f["id"] = json!("69FA7829-E6B5-5AD3-A96D-5B8EBE4DD32A");
        assert!(command("nutrition.postWater", f.as_object().unwrap()).is_none());
    }
}
