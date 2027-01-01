//! The travel map: pins, countries and states ticked by hand, and who sees
//! them. A friend gets the map without dates.
use super::{Writer, input::Input};
use crate::{ApiError, User, database::PREPARE, js_trim, place_search, social_reads};
use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, put},
};
use kamille_shared::ids::parse_uuid;
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/travel", get(own))
        .route("/api/travel/search", get(place_search::travel_places))
        .route("/api/travel/sharing", put(share))
        .route("/api/travel/places/{id}", put(save).delete(remove))
        .route("/api/travel/marks/{code}", put(mark).delete(unmark))
        .route("/api/travel/people/{username}", get(friend))
}

fn bad() -> ApiError {
    ApiError::Web(StatusCode::BAD_REQUEST, "Invalid request data")
}
fn missing() -> ApiError {
    ApiError::not_found("Not found")
}

async fn load(pool: &PgPool, owner: &str) -> Result<Value, ApiError> {
    sqlx::query_scalar(
        "SELECT jsonb_build_object(
           'visibility', coalesce((SELECT visibility FROM travel_maps WHERE user_id=$1), 'private'),
           'marks', coalesce((SELECT jsonb_agg(code ORDER BY code COLLATE \"C\") FROM travel_marks WHERE user_id=$1), '[]'),
           'places', coalesce((SELECT jsonb_agg(jsonb_build_object(
               'id',id,'name',name,'country',country,'region',region,
               'latitude',latitude_tenths/10.0,'longitude',longitude_tenths/10.0,
               'year',year,'month',month) ORDER BY created_at, id) FROM travel_places WHERE user_id=$1), '[]'))",
    )
    .bind(owner)
    .persistent(*PREPARE)
    .fetch_one(pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to load your map"))
}

async fn own(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
) -> Result<Json<Value>, ApiError> {
    Ok(Json(load(&pool, &user.id).await?))
}

/// Whether this person's friends may see their map.
pub(in crate::public) async fn shared(pool: &PgPool, owner: &str) -> Result<bool, ApiError> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM travel_maps WHERE user_id=$1 AND visibility='followers')",
    )
    .bind(owner)
    .persistent(*PREPARE)
    .fetch_one(pool)
    .await
    .map_err(|e| ApiError::database(e, "Failed to load the map"))
}

/// What friends see of a map: where, and not when.
fn for_friends(mut map: Value) -> Value {
    for place in map["places"].as_array_mut().into_iter().flatten() {
        if let Some(place) = place.as_object_mut() {
            place.remove("year");
            place.remove("month");
        }
    }
    json!({"marks": map["marks"], "places": map["places"]})
}

/// The owner gets the same answer as a friend, to look at what they share.
/// Anyone else learns nothing, not even that there is a map.
async fn friend(
    State(pool): State<PgPool>,
    Extension(user): Extension<User>,
    Path(username): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let person = social_reads::card(&pool, Some(&user.id), &username)
        .await?
        .filter(|card| matches!(card.relationship.as_str(), "self" | "friends"))
        .ok_or_else(missing)?;
    if !shared(&pool, &person.user_id).await? {
        return Err(missing());
    }
    Ok(Json(for_friends(load(&pool, &person.user_id).await?)))
}

async fn change(
    writer: &Writer,
    user: &User,
    action: &str,
    data: Value,
) -> Result<StatusCode, ApiError> {
    let pool = writer.0.as_ref().ok_or(ApiError::Web(
        StatusCode::SERVICE_UNAVAILABLE,
        "Your map can't be changed right now",
    ))?;
    let reply: Value = sqlx::query_scalar("SELECT public.kamille_api_travel($1,$2,$3,$4)")
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .bind(action)
        .bind(data)
        .persistent(*PREPARE)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::database(e, "Could not save your map"))?;
    match reply["code"].as_str() {
        None => Ok(StatusCode::NO_CONTENT),
        Some("full") => Err(ApiError::Web(
            StatusCode::CONFLICT,
            "Your map is full. Remove a place first.",
        )),
        Some(_) => Err(missing()),
    }
}

/// A country, such as "PT", or with `state` a part of one, such as "US-VT".
fn is_code(code: &str, state: bool) -> bool {
    let (country, part) = match code.split_once('-') {
        Some((country, part)) => (country, Some(part)),
        None => (code, None),
    };
    country.len() == 2
        && country.bytes().all(|b| b.is_ascii_uppercase())
        && part.is_some() == state
        && part.is_none_or(|part| {
            (1..=3).contains(&part.len())
                && part
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        })
}

/// Tenths of a degree, rounded as in the browser. A finer position is never
/// stored.
fn tenths(value: Option<&Value>, max: f64) -> Option<i64> {
    let n = value?.as_f64()?;
    (n.abs() <= max).then(|| (n * 10.0 + 0.5).floor() as i64)
}

fn place(id: Uuid, fields: &Map<String, Value>) -> Option<Value> {
    let name = js_trim(fields.get("name")?.as_str()?);
    if !(1..=100).contains(&name.chars().count()) {
        return None;
    }
    // Absent and null both mean "not known". Anything else has to be right.
    let code = |key: &str| match fields.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(code)) if is_code(code, key == "region") => Some(Some(code.as_str())),
        Some(_) => None,
    };
    let number = |key: &str, range: std::ops::RangeInclusive<i64>| match fields.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(value) => value.as_i64().filter(|n| range.contains(n)).map(Some),
    };
    let (country, region) = (code("country")?, code("region")?);
    let (year, month) = (number("year", 1900..=2100)?, number("month", 1..=12)?);
    if region.is_some_and(|region| country != region.get(..2))
        || (month.is_some() && year.is_none())
    {
        return None;
    }
    Some(json!({
        "id":id,"name":name,"country":country,"region":region,
        "latitude":tenths(fields.get("latitude"), 90.0)?,
        "longitude":tenths(fields.get("longitude"), 180.0)?,
        "year":year,"month":month
    }))
}

async fn save(
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
    Path(id): Path<String>,
    input: Input<false>,
) -> Result<StatusCode, ApiError> {
    let data = parse_uuid(&id)
        .and_then(|id| place(id, &input.fields))
        .ok_or_else(bad)?;
    change(&writer, &user, "save", data).await
}

async fn remove(
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let id = parse_uuid(&id).ok_or_else(missing)?;
    change(&writer, &user, "remove", json!({"id":id})).await
}

async fn mark(
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
    Path(code): Path<String>,
) -> Result<StatusCode, ApiError> {
    if !is_code(&code, false) && !is_code(&code, true) {
        return Err(bad());
    }
    change(&writer, &user, "mark", json!({"code":code})).await
}

async fn unmark(
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
    Path(code): Path<String>,
) -> Result<StatusCode, ApiError> {
    if !is_code(&code, false) && !is_code(&code, true) {
        return Err(bad());
    }
    change(&writer, &user, "unmark", json!({"code":code})).await
}

async fn share(
    Extension(user): Extension<User>,
    Extension(writer): Extension<Writer>,
    input: Input<false>,
) -> Result<StatusCode, ApiError> {
    let visibility = input
        .fields
        .get("visibility")
        .and_then(Value::as_str)
        .filter(|v| matches!(*v, "private" | "followers"))
        .ok_or_else(bad)?;
    change(&writer, &user, "share", json!({"visibility":visibility})).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(fields: Value) -> Option<Value> {
        place(Uuid::nil(), fields.as_object().unwrap())
    }

    #[test]
    fn a_place_is_rounded_and_its_optional_parts_may_be_absent() {
        assert_eq!(
            read(json!({"name":" Test Town ","latitude":-1.25,"longitude":12.349})).unwrap(),
            json!({"id":Uuid::nil(),"name":"Test Town","country":null,"region":null,
                "latitude":-12,"longitude":123,"year":null,"month":null})
        );
        let full = json!({"name":"Test Town","country":"US","region":"US-VT","latitude":44,
            "longitude":-180,"year":2021,"month":9});
        assert_eq!(read(full).unwrap()["longitude"], -1800);
    }

    #[test]
    fn a_place_with_a_wrong_part_is_refused() {
        for (key, value) in [
            ("name", json!("  ")),
            ("name", json!("x".repeat(101))),
            ("country", json!("us")),
            ("country", json!("CA")),
            ("country", Value::Null),
            ("region", json!("US")),
            ("region", json!("US-VERMONT")),
            ("latitude", json!(90.1)),
            ("latitude", json!("44")),
            ("longitude", Value::Null),
            ("year", json!(1899)),
            ("year", Value::Null),
            ("month", json!(13)),
            ("month", json!(1.5)),
        ] {
            let mut fields = json!({"name":"Test Town","country":"US","region":"US-VT",
                "latitude":44,"longitude":-72,"year":2021,"month":9});
            assert!(read(fields.clone()).is_some());
            fields[key] = value.clone();
            assert_eq!(read(fields), None, "{key}: {value}");
        }
    }

    #[test]
    fn friends_see_where_and_not_when() {
        let map = json!({"visibility":"followers","marks":["PT"],"places":[
            {"id":"1","name":"Test Town","year":2021,"month":9}]});
        assert_eq!(
            for_friends(map),
            json!({"marks":["PT"],"places":[{"id":"1","name":"Test Town"}]})
        );
    }
}
