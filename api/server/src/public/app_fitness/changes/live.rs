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
use sqlx::PgConnection;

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
pub(super) fn stamp(raw: &Value) -> Option<Value> {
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

pub(super) fn doc(v: &Value) -> Option<Value> {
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
    hash: String,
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
            .bind(&self.hash)
            .persistent(*PREPARE)
            .fetch_one(db)
            .await
            .map_err(
                |err| match err.as_database_error().and_then(|e| e.code()).as_deref() {
                    Some("K0002") => problem(
                        StatusCode::CONFLICT,
                        "idempotency_key_reused",
                        "This Idempotency-Key belongs to another request.",
                    ),
                    Some("22023") => bad(),
                    _ => crate::ApiError::mobile(err).into_response(),
                },
            )?;
        Err(match reply["code"].as_str() {
            None => return Ok(reply),
            Some("not_found" | "missing") => Save.missing(),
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
        let op = if finish { Finish } else { Save };
        let bad = || fields::refused(op, v, "Invalid workout data");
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

pub(super) async fn apply<const K: bool, const B: bool>(
    reader: &PgPool,
    writer: &PgPool,
    user: &User,
    op: Change,
    id: Uuid,
    input: AppInput<K, B>,
) -> Result<Response, Response> {
    let (key, hash) = input.receipt.ok_or_else(unavailable)?;
    let sent = Value::Object(input.fields);
    let edit = Edit {
        actor: &user.id,
        key,
        hash,
        id,
    };
    let mut tx = writer.begin().await.map_err(lost)?;
    let receipt = edit.write(&mut tx, op == Finish, &sent).await?;
    if receipt["hevyExport"] == true {
        let activity = receipt["result"]["id"]
            .as_str()
            .and_then(parse_uuid)
            .ok_or_else(failed)?;
        crate::public::fitness::effects::job(&mut tx, &user.id, Some(activity), "hevy")
            .await
            .map_err(|e| match e {
                crate::ApiError::Busy(..) => e.into_response(),
                _ => unavailable(),
            })?;
    }
    tx.commit().await.map_err(lost)?;
    let reply = answer(
        if op == Save { Start } else { Log },
        reader,
        writer,
        user,
        &receipt,
    )
    .await;
    if reply.status() != StatusCode::OK {
        return Err(if reply.status() == StatusCode::NO_CONTENT {
            unavailable()
        } else {
            reply
        });
    }
    let bytes = to_bytes(reply.into_body(), 4 * 1024 * 1024)
        .await
        .map_err(|_| failed())?;
    let mut data: Value = serde_json::from_slice(&bytes).map_err(|_| failed())?;
    let result = &receipt["result"];
    let status = if op == Save {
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
        out.headers_mut()
            .insert("idempotency-replayed", HeaderValue::from_static("true"));
    }
    Ok(out)
}
