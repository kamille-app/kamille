//! Mobile projections strip browser addresses and resolve files as the
//! authenticated owner. One missing image must not hide the rest of a day.
use super::*;
use crate::{
    database::PREPARE,
    nutrition_day::{nutrients, time, web_day},
    public::{files, nutrition_routes::day},
};
use chrono::NaiveDate;

pub(super) fn date(text: &str) -> Option<NaiveDate> {
    let date = text.parse::<NaiveDate>().ok()?;
    (("1900-01-01"..="2100-12-31").contains(&text) && date.to_string() == text).then_some(date)
}
pub(super) fn invalid_date() -> Response {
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

async fn url(pool: &Writer, user: &str, id: Uuid, size: Option<&str>) -> Option<String> {
    let response = files::redirect(pool, user, id, size, false).await.ok()?;
    Some(
        response
            .headers()
            .get("location")?
            .to_str()
            .ok()?
            .to_string(),
    )
}
pub(in crate::public) async fn links(
    pool: &Writer,
    user: &str,
    id: Uuid,
) -> (Option<String>, Option<String>) {
    tokio::join!(
        url(pool, user, id, None),
        url(pool, user, id, Some("medium"))
    )
}

async fn entries(
    reader: &PgPool,
    writer: &Writer,
    user: &str,
    items: &[Value],
) -> Result<Vec<Value>, Response> {
    let views = day::pictures(reader, user, items)
        .await
        .map_err(|_| failed())?;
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
        .map_err(|_| failed())?;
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

pub(super) async fn read(
    State(reader): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Reply {
    let d = date(&raw).ok_or_else(invalid_date)?;
    let data = web_day(&reader, &user.id, d).await.map_err(|_| failed())?;
    let items = data["entries"].as_array().ok_or_else(failed)?;
    let entries = entries(&reader, &writer, &user.id, items).await?;
    let mut photos = day::photos(&reader, &user.id, d)
        .await
        .map_err(|_| failed())?;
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

pub(super) async fn water(reader: &PgPool, user: &str, id: Uuid) -> Reply {
    let water=sqlx::query_scalar::<_,Value>("SELECT jsonb_build_object('id',id,'date',local_date,
          'time',lpad(logged_hour::text,2,'0')||':'||lpad(logged_minute::text,2,'0'),'volumeMl',volume_ml)
         FROM public.nutrition_water_logs WHERE user_id=$1 AND id=$2 AND deleted_at IS NULL")
        .bind(user).bind(id).persistent(*PREPARE).fetch_optional(reader).await.map_err(|_|failed())?
        .ok_or_else(||crate::mobile::not_found("Water log not found."))?;
    Ok(Json(water).into_response())
}
pub(super) async fn goal(reader: &PgPool, user: &str) -> Reply {
    let ml=sqlx::query_scalar::<_,f64>("SELECT CASE WHEN jsonb_typeof(goal)='number' AND
        goal BETWEEN '500'::jsonb AND '8000'::jsonb THEN goal::float8 ELSE 2500 END FROM
        (SELECT preferences #> '{nutrition,fluidGoalMl}' AS goal FROM public.user_preferences WHERE user_id=$1) p")
        .bind(user).persistent(*PREPARE).fetch_optional(reader).await.map_err(|_|failed())?.unwrap_or(2500.);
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
}
