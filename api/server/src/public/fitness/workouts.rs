use super::routines::{exercises, integer, notes};
use super::*;
use chrono::{DateTime, NaiveDateTime, SecondsFormat, Utc};
use kamille_platform::zones;
use sqlx::PgConnection;

pub(super) fn visibility(v: &Value) -> &str {
    match v.as_str() {
        Some("public") => "public",
        Some("private") => "private",
        _ => "followers",
    }
}
pub(super) fn stamp(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}

// Detect DST gaps by round tripping both adjacent UTC offsets. Prefer the
// earlier occurrence in a repeated minute, unless the editor kept an instant.
async fn start(pool: &PgPool, v: &Value) -> Result<String, ApiError> {
    let date = v["date"].as_str().ok_or_else(bad)?;
    let time = v["startTime"].as_str().ok_or_else(bad)?;
    let zone = v["timeZone"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 100)
        .ok_or_else(bad)?;
    let wall = format!("{date} {time}");
    let local = NaiveDateTime::parse_from_str(&wall, "%Y-%m-%d %H:%M")
        .ok()
        .filter(|t| {
            t.format("%Y-%m-%d %H:%M").to_string() == wall
                && date.len() == 10
                && date >= "0100-01-01"
        })
        .ok_or_else(bad)?;
    let keep = v["preservedStart"]
        .as_str()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|t| t.with_timezone(&Utc))
        .filter(|t| *t <= Utc::now());
    let zone = zones::zone_name(pool, zone)
        .await
        .map_err(failed)?
        .ok_or_else(bad)?;
    let instant=sqlx::query_scalar::<_,DateTime<Utc>>(
   "WITH zone AS (SELECT $1::text AS name),
    probes AS (SELECT name,($2::timestamp AT TIME ZONE 'UTC') + drift AS probe FROM zone
      CROSS JOIN (VALUES (interval '-1 day'),(interval '1 day')) p(drift)),
    candidates AS (
       SELECT name,probe+($2::timestamp-(probe AT TIME ZONE name)) AS stamp,false AS kept FROM probes
       UNION ALL SELECT name,$3::timestamptz,true FROM zone
    )
    SELECT stamp FROM candidates WHERE date_trunc('minute',stamp AT TIME ZONE name)=$2
    ORDER BY kept DESC,stamp LIMIT 1"
 ).bind(zone).bind(local).bind(keep).persistent(*PREPARE).fetch_optional(pool).await.map_err(failed)?.ok_or_else(bad)?;
    Ok(stamp(instant))
}

pub(super) async fn save(
    State(pool): State<PgPool>,
    Extension(write): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
    method: Method,
    Input { fields, .. }: Input<false>,
) -> Web {
    let v = Value::Object(fields);
    let (action, path) =
        crate::workout_log::action(&method, uri.path()).ok_or_else(missing_workout)?;
    let id = path
        .or_else(|| v["id"].as_str().and_then(crate::live_workout::exercise_id))
        .ok_or_else(bad)?;
    let (sport, sets, dist, hr) = match v["kind"].as_str() {
        Some("cardio") if !v["exercises"].as_array().is_some_and(|a| !a.is_empty()) => {
            let sport = v["sport"]
                .as_str()
                .filter(|s| *s != "strength")
                .ok_or_else(bad)?;
            (
                sport,
                Vec::new(),
                integer(&v["distanceM"], false).ok_or_else(bad)?,
                integer(&v["avgHr"], false).ok_or_else(bad)?,
            )
        }
        Some("strength") => (
            "strength",
            exercises(&v["exercises"], false).ok_or_else(bad)?,
            Value::Null,
            Value::Null,
        ),
        _ => return Err(bad()),
    };
    let start_time = match start(&pool, &v).await {
        Ok(t) => t,
        Err(ApiError::Web(StatusCode::BAD_REQUEST, _)) => {
            return Ok(field_error("startTime", "Enter a valid start time."));
        }
        Err(e) => return Err(e),
    };
    let data = json!({"id":id,"title":text(&v["title"],200).ok_or_else(bad)?,
 "notes":notes(&v["notes"]).ok_or_else(bad)?,"visibility":visibility(&v["visibility"]),
 "sport":sport,"startTime":start_time,"durationSec":integer(&v["durationSec"],false).ok_or_else(bad)?,
 "distanceM":dist,"avgHr":hr,"exercises":sets,"live":null});
    let mut tx = writer(write)?.begin().await.map_err(failed)?;
    let response = log(&mut tx, &user.id, action, path, data).await?;
    if response.status().is_success() {
        tx.commit().await.map_err(failed)?;
    }
    Ok(response)
}

pub(super) async fn change(
    db: &mut PgConnection,
    user: &str,
    action: &str,
    id: Uuid,
    draft: Option<&Value>,
) -> Result<Value, ApiError> {
    sqlx::query_scalar("SELECT public.kamille_api_fitness_change($1,$2,$3,$4,$5)")
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(action)
        .bind(id)
        .bind(draft)
        .persistent(*PREPARE)
        .fetch_one(db)
        .await
        .map_err(workout_db)
}

pub(super) async fn log(
    db: &mut PgConnection,
    user: &str,
    action: &str,
    path: Option<Uuid>,
    data: Value,
) -> Web {
    let (id, draft) =
        crate::workout_log::draft(action, path, data.to_string().as_bytes()).ok_or_else(bad)?;
    let ack = if action == "update" {
        change(db, user, action, id, Some(&draft)).await?
    } else {
        sqlx::query_scalar("SELECT public.kamille_api_workout_log($1,$2,$3,$4,$5)")
            .bind(user)
            .bind(Uuid::new_v4())
            .bind(action)
            .bind(id)
            .bind(&draft)
            .persistent(*PREPARE)
            .fetch_one(&mut *db)
            .await
            .map_err(workout_db)?
    };
    match ack["code"].as_str(){
   Some("imported")=>return Err(imported()),
   Some("not_found")=>return Err(missing_workout()),
   Some("hidden_by_admin")=>return Ok((StatusCode::CONFLICT,Json(json!({"code":"hidden_by_admin","fields":{},"error":"An admin hid this post, so it stays private until an admin lifts that."}))).into_response()),
   Some("duration")=>return Ok(field_error("durationSec","Enter a duration.")),
   Some("future")=>return Ok(field_error("startTime","Start time can't be in the future.")),
   Some(_)=>return Ok(field_error("exercises","Check the exercises, sets and start time.")),
   None=>{}
 }
    if ack["id"] != json!(id) || !ack["replayed"].is_boolean() {
        return Err(bad());
    }
    if ack["hevyExport"] == true {
        effects::job(db, user, Some(id), "hevy").await?;
    }
    Ok(saved(
        action != "create",
        json!({"id":id,"replayed":ack["replayed"]}),
    ))
}

fn imported() -> ApiError {
    ApiError::Web(StatusCode::FORBIDDEN, "Imported workouts can't be changed")
}

pub(super) async fn remove(
    Extension(write): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
    Path(raw): Path<String>,
) -> Web {
    let id = crate::live_workout::exercise_id(&raw).ok_or_else(missing_workout)?;
    let mut db = writer(write)?.acquire().await.map_err(failed)?;
    let ack = if uri.path().starts_with("/api/fitness/live/") {
        sqlx::query_scalar("SELECT public.kamille_api_delete_workout($1,$2,'live',$3,NULL,NULL)")
            .bind(user.id)
            .bind(Uuid::new_v4())
            .bind(id)
            .persistent(*PREPARE)
            .fetch_one(&mut *db)
            .await
            .map_err(workout_db)?
    } else {
        change(&mut db, &user.id, "delete", id, None).await?
    };
    if ack["code"] == "imported" {
        return Err(imported());
    }
    if ack["id"] != json!(id) {
        return Err(missing_workout());
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}
