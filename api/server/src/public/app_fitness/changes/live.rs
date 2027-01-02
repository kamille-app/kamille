//! The app and website use the same workout document. Save a receipt
//! alongside the merged version, so a retry never merges twice.
use super::*;
use crate::{
    database::PREPARE,
    json::rows,
    live_workout::web_document,
    public::fitness::live::{completed, merge, related},
};
use chrono::{DateTime, SecondsFormat, Utc};
use fields::{BeMissing, BeNull, Found, May, Neither, Part};
use sqlx::PgConnection;

#[derive(Clone, Copy, PartialEq)]
enum Change {
    Start,
    Save,
    Finish,
    Discard,
}
use Change::*;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/fitness/live-workout",
            post(|asked: Asked<true, true>| change(asked, Start)),
        )
        .route(
            "/api/v1/fitness/live-workout/{id}",
            put(|asked: Asked<true, true>| change(asked, Save)),
        )
        .route(
            "/api/v1/fitness/live-workout/{id}",
            delete(|asked: Asked<true, false>| change(asked, Discard)),
        )
        .route(
            "/api/v1/fitness/live-workout/{id}/finish",
            post(|asked: Asked<true, true>| change(asked, Finish)),
        )
}

async fn change<const BODY: bool>(asked: Asked<true, BODY>, op: Change) -> Response {
    let reply = match op {
        Start => start(&asked).await,
        Save | Finish => apply(&asked, op == Finish).await,
        Discard => discard(&asked).await,
    };
    again(reply.unwrap_or_else(|refused| refused))
}

fn bad() -> Response {
    invalid(true, "", "Invalid workout data")
}
fn conflict() -> Response {
    problem(
        StatusCode::CONFLICT,
        "version_conflict",
        "The workout has changed on another device.",
    )
}
fn stamp(raw: &Value) -> Option<Value> {
    let s = raw.as_str()?;
    if !s.ends_with('Z') || !s.contains('T') {
        return None;
    }
    let t = DateTime::parse_from_rfc3339(s).ok()?;
    Some(json!(
        t.with_timezone(&Utc)
            .to_rfc3339_opts(SecondsFormat::Millis, true)
    ))
}
fn optional(raw: &Value) -> Option<Value> {
    if raw.is_null() {
        Some(Value::Null)
    } else {
        stamp(raw)
    }
}

fn amounts(raw: &Value) -> Option<Value> {
    let mut v = raw.clone();
    v.as_object_mut()?.insert("kind".into(), json!("working"));
    for k in ["weightKg", "reps", "durationSeconds", "distanceMeters"] {
        v.get(k)?;
    }
    let mut stored = drafts::set(&v, true)?;
    stored.as_object_mut()?.retain(|k, _| {
        matches!(
            k.as_str(),
            "weightKg" | "reps" | "durationSec" | "distanceM"
        )
    });
    Some(stored)
}

fn doc(v: &Value) -> Option<Value> {
    let rest = match v.get("rest")? {
        Value::Null => Value::Null,
        r => json!({"startedAt":optional(r.get("startedAt")?)?,"endsAt":stamp(&r["endsAt"])?,
             "durationSec":r["durationSeconds"].as_u64()?,"exerciseKey":r.get("exerciseKey")?}),
    };
    let mut groups = vec![];
    for e in v["exercises"].as_array()? {
        let mut sets = vec![];
        for s in e["sets"].as_array()? {
            let mut out = amounts(s)?;
            out["key"] = s["key"].clone();
            out["setType"] = match s["kind"].as_str()? {
                "working" => Value::Null,
                "warmup" | "dropset" | "failure" => s["kind"].clone(),
                _ => return None,
            };
            let tick = s["completed"].as_bool()?;
            out["completed"] = json!(tick);
            let at = optional(s.get("completedAt")?)?;
            out["completedAt"] = if tick { at } else { Value::Null };
            out["plan"] = amounts(&s["planned"])?;
            sets.push(out)
        }
        groups.push(json!({"key":e["key"],"exerciseId":parse_uuid(e["exerciseId"].as_str()?)?,
            "name":"?","trackingType":"reps_only","restSeconds":drafts::number(e.get("restSeconds")?)?,"sets":sets}));
    }
    web_document(
        json!({"exercises":groups,"defaultRestSec":drafts::number(v.get("defaultRestSeconds")?)?,
        "notice":drafts::text(v.get("notice")?)?,"rest":rest}),
    )
}

struct Edit<'a> {
    actor: &'a str,
    key: Uuid,
    hash: &'a str,
    id: Uuid,
}

impl Edit<'_> {
    async fn submit(
        &self,
        db: &mut PgConnection,
        stage: bool,
        cmd: &str,
        data: Value,
    ) -> Result<Value, Response> {
        let sql = if stage {
            "SELECT public.kamille_api_app_live($1,$2,$3,$4,$5,$6,$7)"
        } else {
            "SELECT public.kamille_api_app_fitness($1,$2,$3,$4,$5,$6,$7)"
        };
        let reply: Value = sqlx::query_scalar(sql)
            .bind(self.actor)
            .bind(Uuid::new_v4())
            .bind(cmd)
            .bind(self.id)
            .bind(data)
            .bind(self.key)
            .bind(self.hash)
            .persistent(*PREPARE)
            .fetch_one(db)
            .await
            .map_err(
                |err| match err.as_database_error().and_then(|e| e.code()).as_deref() {
                    Some("K0002") => key_reused(),
                    Some("22023") => bad(),
                    _ => crate::ApiError::mobile(err).into_response(),
                },
            )?;
        Err(match reply["code"].as_str() {
            None => return Ok(reply),
            Some("not_found" | "missing") => workouts::missing(),
            Some("conflict") => conflict(),
            Some("unknown") => invalid(true, "exercises", "Unknown exercise"),
            // All else was checked before. An amount that its exercise does not track is none.
            Some("unexecuted") if cmd == "finish" && !stage => {
                invalid(true, "exercises", "Add at least one set with a value.")
            }
            _ => bad(),
        })
    }

    async fn write(
        &self,
        db: &mut PgConnection,
        finish: bool,
        v: &Value,
    ) -> Result<Value, Response> {
        let cmd = if finish { "finish" } else { "save" };
        let bad = || {
            let found = look(finish, &Part::whole_body(v));
            fields::refused(found, "Invalid workout data")
        };
        let mut document = doc(v).ok_or_else(bad)?;
        let activity = match v.get("workoutId") {
            Some(s) if finish => Some(s.as_str().and_then(parse_uuid).ok_or_else(bad)?),
            _ => None,
        };
        let mut current = self
            .submit(
                db,
                true,
                cmd,
                json!({"workoutId":activity,"exercises":document["exercises"]}),
            )
            .await?;
        if current.get("result").is_some() {
            return Ok(current);
        }
        document["exercises"] = current["exercises"].take();
        let title = js_trim(v["title"].as_str().ok_or_else(bad)?);
        let notes = drafts::text(v.get("notes").ok_or_else(bad)?).ok_or_else(bad)?;
        let version = v["version"].as_u64().ok_or_else(bad)?;
        let client = format!("api-v1:{}", self.key);
        let draft = json!({"title":title,"notes":notes,"version":version,"clientId":client,"document":document});
        crate::live_editor::valid_draft(&draft).ok_or_else(bad)?;
        if current["version"] != version {
            let newer = web_document(current["document"].take()).ok_or_else(failed)?;
            let mut combined = merge(newer, &document).ok_or_else(|| {
                problem(
                    StatusCode::CONFLICT,
                    "workout_over_limits",
                    "This workout was changed on another device too, and both together are too long. A workout can have at most 40 exercises and 200 sets.",
                )
            })?;
            if finish {
                return Err(conflict());
            }
            combined["version"] = current["version"].clone();
            return self.submit(db, true, "merge", combined).await;
        }
        if !finish {
            return self.submit(db, false, cmd, draft).await;
        }
        let ended = stamp(&v["endedAt"]).ok_or_else(bad)?;
        let at = DateTime::parse_from_rfc3339(ended.as_str().ok_or_else(bad)?)
            .map_err(|_| bad())?
            .to_utc();
        let at = refusal::past("endedAt", at, refusal::clock(&mut *db).await?)?;
        let ended = at.to_rfc3339_opts(SecondsFormat::Millis, true);
        let length = at.timestamp_millis() - current["started"].as_i64().ok_or_else(failed)?;
        if !(0..=172800000).contains(&length) {
            return Err(invalid(
                true,
                "endedAt",
                "must be after startedAt, by at most 48 hours",
            ));
        }
        let visibility = match v["visibility"].as_str() {
            Some("friends") => "followers",
            Some(s @ ("private" | "public")) => s,
            _ => return Err(bad()),
        };
        let (groups, _) = completed(&document).ok_or_else(bad)?;
        if groups.is_empty() {
            return Err(invalid(
                true,
                "exercises",
                "Tick at least one set before finishing.",
            ));
        }
        let input = json!({"id":self.id,"title":title,"notes":notes,"sport":"strength","visibility":visibility,"startTime":null,"durationSec":null,
            "avgHr":null,"distanceM":null,"exercises":groups,"live":{"id":self.id,"version":version,"clientId":client,"now":ended,"lastSetAt":null}});
        let (_, data) =
            crate::workout_log::draft("finish", Some(self.id), input.to_string().as_bytes())
                .ok_or_else(bad)?;
        let listed = document["exercises"]
            .as_array()
            .ok_or_else(bad)?
            .iter()
            .map(|e| json!({"exerciseId":e["exerciseId"]}))
            .collect::<Vec<_>>();
        self.submit(
            db,
            false,
            cmd,
            json!({"workoutId":activity,"listed":listed,"draft":data}),
        )
        .await
    }
}

fn differences(sent: &Value, stored: &Value) -> Vec<Value> {
    let mut found = vec![];
    let mut check =
        |a: &Value, b: &Value, e: Option<&Value>, s: Option<&Value>, fields: &[&str]| {
            for &field in fields {
                let left = &a[field];
                let right = &b[field];
                let differs =
                    if let (Some(mine), Some(theirs)) = (left.as_array(), right.as_array()) {
                        mine.iter()
                            .map(|v| &v["key"])
                            .ne(theirs.iter().map(|v| &v["key"]))
                    } else if field == "planned" {
                        ["reps", "weightKg", "durationSeconds", "distanceMeters"]
                            .iter()
                            .any(|k| left[*k] != right[*k])
                    } else {
                        left != right
                    };
                if differs {
                    found.push(json!({"exerciseKey":e,"setKey":s,"field":field}))
                }
            }
        };
    check(
        sent,
        stored,
        None,
        None,
        &[
            "title",
            "notes",
            "defaultRestSeconds",
            "rest",
            "notice",
            "exercises",
        ],
    );
    for e in rows(&sent["exercises"]) {
        if let Some(other) = rows(&stored["exercises"])
            .iter()
            .find(|v| v["key"] == e["key"])
        {
            check(
                e,
                other,
                Some(&e["key"]),
                None,
                &["exerciseId", "restSeconds", "sets"],
            );
        }
        for s in rows(&e["sets"]) {
            if let Some(other) = rows(&stored["exercises"])
                .iter()
                .filter(|part| related(part, e))
                .flat_map(|part| rows(&part["sets"]))
                .find(|v| v["key"] == s["key"])
            {
                check(
                    s,
                    other,
                    Some(&e["key"]),
                    Some(&s["key"]),
                    &[
                        "kind",
                        "weightKg",
                        "reps",
                        "durationSeconds",
                        "distanceMeters",
                        "completed",
                        "completedAt",
                        "planned",
                    ],
                );
            }
        }
    }
    found
}

/// The workout that is going on, as the app reads it.
async fn show<const BODY: bool>(
    asked: &Asked<true, BODY>,
    id: Option<Uuid>,
) -> Result<Value, Response> {
    let id = id.ok_or_else(failed)?;
    let (reader, viewer) = (asked.reader.clone(), asked.user.clone());
    let reply = crate::live_workout::mobile(State(reader), Extension(viewer))
        .await
        .into_response();
    let value = read(reply).await?;
    if value["workout"]["id"] != json!(id) {
        return Err(workouts::missing());
    }
    Ok(value)
}

async fn read(reply: Response) -> Result<Value, Response> {
    if reply.status() != StatusCode::OK {
        return Err(reply);
    }
    let bytes = to_bytes(reply.into_body(), 4 * 1024 * 1024)
        .await
        .map_err(|_| failed())?;
    serde_json::from_slice(&bytes).map_err(|_| failed())
}

async fn start<const BODY: bool>(asked: &Asked<true, BODY>) -> Result<Response, Response> {
    let fields = asked.fields();
    let bad = || {
        let body = Part::whole_body(&fields);
        fields::refused(look_at_start(&body), "Invalid workout data")
    };
    let raw = fields["startedAt"]
        .as_str()
        .filter(|s| s.contains('T') && s.ends_with('Z'))
        .ok_or_else(bad)?;
    let date = DateTime::parse_from_rfc3339(raw).map_err(|_| bad())?;
    let now = refusal::clock(&asked.writer).await?;
    let date = refusal::past("startedAt", date.to_utc(), now)?;
    let routine = match &fields["routineId"] {
        Value::Null => None,
        v => Some(v.as_str().and_then(parse_uuid).ok_or_else(bad)?),
    };
    let action = action::Action {
        name: "start",
        target: drafts::new_id(&fields).ok_or_else(bad)?,
        source: routine,
        started: Some(
            DateTime::from_timestamp_millis(date.timestamp_millis())
                .ok_or_else(bad)?
                .naive_utc(),
        ),
    };
    let receipt = action::run(asked, action, |code| match code {
        "not_found" => Some(workouts::missing()),
        "routine_not_found" => Some(crate::not_found("Routine not found.")),
        "already_in_progress" => Some(problem(
            StatusCode::CONFLICT,
            code,
            "Another workout is already in progress.",
        )),
        "time" => Some(invalid(true, "startedAt", "must be within the last 48 hours")),
        "too_large" => Some(problem(
            StatusCode::CONFLICT,
            "routine_over_limits",
            "This routine is too long for a workout. It can have at most 40 exercises, 30 sets in each and 200 in all.",
        )),
        _ => None,
    })
    .await?;
    let shown = show(asked, receipt.id).await?;
    Ok(saved(&receipt, Json(shown).into_response()))
}

async fn discard<const BODY: bool>(asked: &Asked<true, BODY>) -> Result<Response, Response> {
    let (key, hash) = asked.key()?;
    if asked.id().is_none() {
        return Err(workouts::missing());
    }
    let id = asked.plain_id().ok_or_else(super::bad)?;
    let receipt = crate::workout_delete::discard(&asked.writer, asked.write(), id, key, hash)
        .await
        .map_err(|reason| because(reason, workouts::missing))?;
    Ok(saved(&receipt, StatusCode::NO_CONTENT.into_response()))
}

async fn apply<const BODY: bool>(
    asked: &Asked<true, BODY>,
    finish: bool,
) -> Result<Response, Response> {
    let id = asked.id().ok_or_else(workouts::missing)?;
    let (key, hash) = asked.key()?;
    let sent = asked.fields();
    let edit = Edit {
        actor: &asked.user.id,
        key,
        hash,
        id,
    };
    let mut tx = asked.writer.begin().await.map_err(lost)?;
    let receipt = edit.write(&mut tx, finish, &sent).await?;
    if receipt["hevyExport"] == true {
        let activity = receipt["result"]["id"]
            .as_str()
            .and_then(parse_uuid)
            .ok_or_else(failed)?;
        crate::public::fitness::effects::job(&mut tx, &asked.user.id, Some(activity), "hevy")
            .await
            .map_err(|e| match e {
                crate::ApiError::Busy(..) => e.into_response(),
                _ => unavailable(),
            })?;
    }
    tx.commit().await.map_err(lost)?;
    let saved = receipt["result"]["id"].as_str().and_then(parse_uuid);
    let mut data = if finish {
        read(workouts::show(asked, saved).await).await?
    } else {
        show(asked, saved).await?
    };
    let result = &receipt["result"];
    let status = if !finish {
        let merged = result["merged"] == true
            || data["workout"]["version"].as_u64() > result["version"].as_u64()
                && result["version"].is_number();
        data["merged"] = json!(merged);
        data["differences"] = if merged {
            json!(differences(&sent, &data["workout"]))
        } else {
            json!([])
        };
        StatusCode::OK
    } else {
        data["alreadyFinished"] = json!(result["alreadyFinished"] == true);
        StatusCode::CREATED
    };
    let mut out = (status, Json(data)).into_response();
    if receipt["replayed"] == true {
        mark_replayed(&mut out);
    }
    Ok(out)
}

fn look(finish: bool, body: &Part) -> Found {
    let time = |s: &str| stamp(&json!(s)).is_some();
    let key = |part: &Part, name: &str, may: May| {
        part.is(name, may, "must be 1 to 80 characters", |v| {
            v.as_str()
                .is_some_and(|s| (1..=80).contains(&s.encode_utf16().count()))
        })
    };
    // The keys of a list name its items.
    let twice = |list: Vec<Part>| {
        let mut seen = std::collections::HashSet::new();
        match list
            .iter()
            .find(|p| !seen.insert(p.0["key"].as_str().map(str::to_lowercase)))
        {
            Some(part) => part.wrong("key", "must not be there twice"),
            None => Ok(()),
        }
    };
    body.count("version", 1, i32::MAX as u32)?;
    body.text("title", Neither, 200)?;
    body.text("notes", BeNull, 4000)?;
    body.whole("defaultRestSeconds", BeNull, 15, 900)?;
    body.text("notice", BeNull, 240)?;
    if let Some(rest) = body.part("rest", BeNull)? {
        rest.time("startedAt", BeNull, time)?;
        rest.time("endsAt", Neither, time)?;
        rest.count("durationSeconds", 0, 86_400)?;
        rest.text("exerciseKey", BeNull, 80)?;
    }
    let exercise = |row: &Part| {
        key(row, "key", Neither)?;
        row.whole("restSeconds", BeNull, 0, 86_400)
    };
    body.exercises((0, 0), BeNull, exercise, |set| {
        key(set, "key", Neither)?;
        set.is(
            "completed",
            Neither,
            "must be true or false",
            Value::is_boolean,
        )?;
        set.time("completedAt", BeNull, time)?;
        match set.part("planned", Neither)? {
            Some(planned) => planned.amounts(BeNull),
            None => Ok(()),
        }
    })?;
    twice(body.list("exercises", 0, 40)?)?;
    for row in body.list("exercises", 0, 40)? {
        twice(row.list("sets", 0, 30)?)?;
    }
    if finish {
        body.time("endedAt", Neither, time)?;
        body.choice("visibility", &["public", "friends", "private"])?;
        // It can be missing, but not null.
        if body.0.get("workoutId").is_some() {
            body.is("workoutId", Neither, "must be a UUID", |v| {
                v.as_str().and_then(parse_uuid).is_some()
            })?;
        }
    }
    Ok(())
}

/// The body of a start.
fn look_at_start(body: &Part) -> Found {
    body.new_id()?;
    body.time("startedAt", Neither, |s| stamp(&json!(s)).is_some())?;
    body.is("routineId", BeMissing, "must be the id of a routine", |v| {
        v.as_str().and_then(parse_uuid).is_some()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use fields::tests::{ID, TIME, amounts, every_place, is, many, too_many};

    fn body() -> Value {
        json!({"id":ID,"startedAt":TIME,"version":3,"title":"Push","notes":null,"defaultRestSeconds":90,"notice":"Added",
            "rest":{"startedAt":TIME,"endsAt":TIME,"durationSeconds":60,"exerciseKey":"a"},
            "endedAt":TIME,"visibility":"public","workoutId":ID,
            "exercises":[{"key":"a","exerciseId":ID,"restSeconds":null,
                "sets":[amounts(json!({"key":"b","kind":"dropset","completed":true,"completedAt":TIME,"planned":amounts(json!({}))}))]}]})
    }
    fn accepted(body: &Value) -> bool {
        (|| {
            crate::live_editor::valid_draft(&json!({"title":js_trim(body["title"].as_str()?),
                "notes":drafts::text(body.get("notes")?)?,"version":body["version"],
                "clientId":"api-v1:1","document":doc(body)?}))
        })()
        .is_some()
    }
    fn looked(finish: bool, sent: &Value) -> Found {
        look(finish, &Part::whole_body(sent))
    }

    #[test]
    fn every_refused_workout_has_a_field_and_no_accepted_one() {
        every_place(body(), accepted, |sent| looked(false, sent));
        too_many(body(), accepted, |sent| looked(false, sent));
    }

    #[test]
    fn rules_about_more_than_one_field() {
        let mut sent = body();
        many(&mut sent["exercises"], 2);
        assert!(!accepted(&sent));
        let twice = is("exercises.1.key", "must not be there twice");
        assert_eq!(looked(false, &sent).unwrap_err(), twice);
        let mut sent = body();
        many(&mut sent["exercises"][0]["sets"], 2);
        assert!(!accepted(&sent));
        let twice = is("exercises.0.sets.1.key", "must not be there twice");
        assert_eq!(looked(false, &sent).unwrap_err(), twice);

        let finish = |sent: &Value| looked(true, sent);
        let start = |sent: &Value| look_at_start(&Part::whole_body(sent));
        for (look, field) in [
            (&finish as &dyn Fn(&Value) -> Found, "endedAt"),
            (&finish, "visibility"),
            (&finish, "workoutId"),
            (&start, "id"),
            (&start, "startedAt"),
            (&start, "routineId"),
        ] {
            let mut sent = body();
            sent[field] = json!("x");
            assert_eq!(look(&sent).unwrap_err().0, field);
        }
        let mut sent = body();
        sent["workoutId"] = Value::Null;
        let null = is("workoutId", "must not be null");
        assert_eq!(finish(&sent).unwrap_err(), null);
        sent.as_object_mut().unwrap().remove("workoutId");
        assert_eq!(finish(&sent), Ok(()));
    }
}
