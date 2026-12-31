use super::super::fitness::decimal;
use super::*;
use crate::nutrition::js_trim;

mod checkins;
mod drafts;
mod edit;
mod live;
mod services;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Change {
    PostCheck,
    PatchCheck,
    RemoveCheck,
    Reserve,
    Complete,
    Connect,
    Disconnect,
    Sync,
    Preferences,
    CreateExercise,
    EditExercise,
    RemoveExercise,
    Start,
    Save,
    Finish,
    Discard,
    Log,
    Edit,
    Delete,
    Refresh,
    Retry,
    CreateRoutine,
    EditRoutine,
    DeleteRoutine,
    Duplicate,
    Convert,
}
use Change::*;

#[derive(Clone, Copy)]
struct Operation(Change, &'static str);

// Bind command, worker action and receipt/body policy at the same route.
// None of these values can be supplied through the app's JSON.
pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route(
            "/api/v1/fitness/body-check-ins",
            post(change::<true, true>).layer(Extension(Operation(PostCheck, "fitness.postCheck"))),
        )
        .route(
            "/api/v1/fitness/body-check-ins/{id}",
            patch(change::<true, true>)
                .layer(Extension(Operation(PatchCheck, "fitness.patchCheck"))),
        )
        .route(
            "/api/v1/fitness/body-check-ins/{id}",
            delete(change::<true, false>)
                .layer(Extension(Operation(RemoveCheck, "fitness.removeCheck"))),
        )
        .route(
            "/api/v1/fitness/photo-uploads",
            post(change::<true, true>).layer(Extension(Operation(Reserve, "fitness.reserve"))),
        )
        .route(
            "/api/v1/fitness/photo-uploads/{id}/complete",
            post(change::<true, false>).layer(Extension(Operation(Complete, "fitness.complete"))),
        )
        .route(
            "/api/v1/fitness/connections/{service}",
            put(change::<false, true>).layer(Extension(Operation(Connect, "fitness.connect"))),
        )
        .route(
            "/api/v1/fitness/connections/{service}",
            delete(change::<false, false>)
                .layer(Extension(Operation(Disconnect, "fitness.disconnect"))),
        )
        .route(
            "/api/v1/fitness/connections/{service}/sync",
            post(change::<false, false>).layer(Extension(Operation(Sync, "fitness.sync"))),
        )
        .route(
            "/api/v1/fitness/preferences",
            patch(change::<true, true>)
                .layer(Extension(Operation(Preferences, "fitness.preferences"))),
        )
        .route(
            "/api/v1/fitness/exercises",
            post(change::<true, true>).layer(Extension(Operation(
                CreateExercise,
                "fitness.createExercise",
            ))),
        )
        .route(
            "/api/v1/fitness/exercises/{id}",
            put(change::<true, true>)
                .layer(Extension(Operation(EditExercise, "fitness.editExercise"))),
        )
        .route(
            "/api/v1/fitness/exercises/{id}",
            delete(change::<true, false>).layer(Extension(Operation(
                RemoveExercise,
                "fitness.removeExercise",
            ))),
        )
        .route(
            "/api/v1/fitness/live-workout",
            post(change::<true, true>).layer(Extension(Operation(Start, "fitness.start"))),
        )
        .route(
            "/api/v1/fitness/live-workout/{id}",
            put(change::<true, true>).layer(Extension(Operation(Save, "fitness.save"))),
        )
        .route(
            "/api/v1/fitness/live-workout/{id}",
            delete(change::<true, false>).layer(Extension(Operation(Discard, "fitness.discard"))),
        )
        .route(
            "/api/v1/fitness/live-workout/{id}/finish",
            post(change::<true, true>).layer(Extension(Operation(Finish, "fitness.finish"))),
        )
        .route(
            "/api/v1/fitness/workouts",
            post(change::<true, true>).layer(Extension(Operation(Log, "fitness.log"))),
        )
        .route(
            "/api/v1/fitness/workouts/{id}",
            put(change::<true, true>).layer(Extension(Operation(Edit, "fitness.edit"))),
        )
        .route(
            "/api/v1/fitness/workouts/{id}",
            delete(change::<true, false>).layer(Extension(Operation(Delete, "fitness.delete"))),
        )
        .route(
            "/api/v1/fitness/workouts/{id}/refresh",
            post(change::<false, false>).layer(Extension(Operation(Refresh, "fitness.refresh"))),
        )
        .route(
            "/api/v1/fitness/workouts/{id}/retry-hevy-export",
            post(change::<true, false>).layer(Extension(Operation(Retry, "fitness.retry"))),
        )
        .route(
            "/api/v1/fitness/workouts/{id}/save-as-routine",
            post(change::<true, true>).layer(Extension(Operation(Convert, "fitness.convert"))),
        )
        .route(
            "/api/v1/fitness/routines",
            post(change::<true, true>)
                .layer(Extension(Operation(CreateRoutine, "fitness.createRoutine"))),
        )
        .route(
            "/api/v1/fitness/routines/{id}",
            put(change::<true, true>)
                .layer(Extension(Operation(EditRoutine, "fitness.editRoutine"))),
        )
        .route(
            "/api/v1/fitness/routines/{id}",
            delete(change::<true, false>)
                .layer(Extension(Operation(DeleteRoutine, "fitness.deleteRoutine"))),
        )
        .route(
            "/api/v1/fitness/routines/{id}/duplicate",
            post(change::<true, true>).layer(Extension(Operation(Duplicate, "fitness.duplicate"))),
        )
}

async fn change<const KEY: bool, const BODY: bool>(
    State(reader): State<PgPool>,
    Extension(Writer(writer)): Extension<Writer>,
    Extension(user): Extension<User>,
    (Extension(limits), Extension(Operation(op, action))): (
        Extension<std::sync::Arc<crate::public::Limits>>,
        Extension<Operation>,
    ),
    uri: Uri,
    Path(params): Path<HashMap<String, String>>,
    input: AppInput<KEY, BODY>,
) -> Response {
    let Some(writer) = writer else {
        return unavailable();
    };
    if matches!(
        op,
        PostCheck | PatchCheck | RemoveCheck | Reserve | Complete
    ) && std::env::var("KAMILLE_RUST_JOBS").as_deref() == Ok("1")
    {
        return checkins::apply(
            &reader,
            &writer,
            &user,
            op,
            params.get("id").map(String::as_str),
            input,
            &limits,
        )
        .await
        .unwrap_or_else(|r| r);
    }
    if matches!(op, Save | Finish) && std::env::var("KAMILLE_RUST_JOBS").as_deref() == Ok("1") {
        let Some(id) = params.get("id").and_then(|s| parse_uuid(s)) else {
            return op.missing();
        };
        return live::apply(&reader, &writer, &user, op, id, input)
            .await
            .unwrap_or_else(|r| r);
    }
    if op == Preferences && std::env::var("KAMILLE_RUST_JOBS").as_deref() == Ok("1") {
        return preferences(&reader, &writer, &user, input)
            .await
            .unwrap_or_else(|r| r);
    }
    if op == Change::Sync {
        use super::super::app_connections::sync;
        return sync::run(
            reader,
            writer,
            user,
            params
                .get("service")
                .map(String::as_str)
                .unwrap_or_default(),
            sync::Surface::Fitness,
        )
        .await;
    }
    if op == Refresh {
        return services::refresh(
            reader,
            writer,
            user,
            params.get("id").map(String::as_str).unwrap_or_default(),
            uri,
        )
        .await;
    }
    if matches!(op, Connect | Disconnect) {
        return services::connection(
            &reader,
            &writer,
            &user.id,
            params
                .get("service")
                .map(String::as_str)
                .unwrap_or_default(),
            op,
            json!(input.fields),
        )
        .await;
    }
    let params = json!(params);
    if let Some((key, hash)) = &input.receipt {
        let change = Command {
            pool: &writer,
            user: &user,
            op,
            key: *key,
            hash,
            method: input.method.clone(),
            uri,
        };
        let reply = if matches!(op, Edit | Start | Delete | Duplicate | Convert)
            && std::env::var("KAMILLE_RUST_JOBS").as_deref() == Ok("1")
        {
            let fields = json!(input.fields);
            let result = if op == Edit {
                change.edit(&fields, &params).await
            } else {
                change.workout_action(&fields, &params).await
            };
            match result {
                Ok(r) => Some(r),
                Err(r) => return r,
            }
        } else {
            change.execute(&json!(input.fields), &params).await
        };
        if let Some(reply) = reply {
            // Never retry an ambiguous write. Only a confirmed handoff can
            // continue into a worker transaction with the original key.
            if !(reply.status() == StatusCode::NO_CONTENT
                && reply
                    .headers()
                    .get("x-kamille-write")
                    .is_some_and(|v| v == "unexecuted"))
            {
                let receipt = match decode(op, reply).await {
                    Ok(v) => v,
                    Err(e) => return e,
                };
                if receipt["hevyExport"] == true {
                    // The export record is durable. This nudges the normal worker;
                    // failure to schedule a prompt drain cannot undo the change.
                    if let Some(id) = receipt["result"]["id"].as_str().and_then(parse_uuid)
                        && let Ok(mut db) = writer.acquire().await
                    {
                        let _ = super::super::fitness::effects::job(
                            &mut db,
                            &user.id,
                            Some(id),
                            "hevy",
                        )
                        .await;
                    }
                }
                let mut response = answer(op, &reader, &writer, &user, &receipt).await;
                if response.status() == StatusCode::NO_CONTENT && receipt["status"] != 204 {
                    if std::env::var("KAMILLE_RUST_JOBS").as_deref() == Ok("1") {
                        return op.missing();
                    }
                    let Some(read) = op.reload() else {
                        return failed();
                    };
                    response = effects::app(
                        &writer,
                        &user.id,
                        read,
                        json!({"id":receipt["result"]["id"]}),
                        input,
                    )
                    .await;
                }
                if response.status().is_success() {
                    let Some(status) = receipt["status"].as_u64().and_then(|s| match s {
                        200 => Some(StatusCode::OK),
                        201 => Some(StatusCode::CREATED),
                        204 => Some(StatusCode::NO_CONTENT),
                        _ => None,
                    }) else {
                        return failed();
                    };
                    *response.status_mut() = status;
                    if receipt["replayed"] == true {
                        response
                            .headers_mut()
                            .insert("idempotency-replayed", HeaderValue::from_static("true"));
                    }
                }
                return response;
            }
        }
    }
    if std::env::var("KAMILLE_RUST_JOBS").as_deref() == Ok("1") {
        if params.get("id").is_some() && params["id"].as_str().and_then(parse_uuid).is_none() {
            return op.missing();
        }
        return if op == DeleteRoutine {
            problem(
                StatusCode::FORBIDDEN,
                "forbidden",
                "Hevy routines stay in sync. Duplicate this one to edit it.",
            )
        } else {
            invalid(true, "", "Invalid fitness data")
        };
    }
    effects::app(&writer, &user.id, action, params, input).await
}

struct Command<'a> {
    pool: &'a PgPool,
    user: &'a User,
    op: Change,
    key: Uuid,
    hash: &'a str,
    method: Method,
    uri: Uri,
}

impl Command<'_> {
    async fn execute(&self, fields: &Value, params: &Value) -> Option<Response> {
        let state = State(self.pool.clone());
        let verified = Extension(VerifiedWrite {
            user_id: self.user.id.clone(),
            operation_id: Uuid::new_v4(),
        });
        let (method, uri) = (self.method.clone(), self.uri.clone());
        let (key, hash) = (self.key, self.hash);
        if params.get("id").is_some() {
            parse_uuid(params["id"].as_str()?)?;
            if uri.path().contains('%') {
                return None;
            }
        }
        let bytes = |data: Value| {
            json!({"key":key,"hash":hash,"data":data})
                .to_string()
                .into()
        };
        let reply = match self.op {
            Preferences => {
                if fields
                    .get("sendWorkoutsToHevy")
                    .is_some_and(|v| !v.is_null())
                {
                    return None;
                }
                let mut data = json!({});
                if let Some(v) = fields.get("defaultRestSeconds") {
                    let n = v.as_f64()?;
                    if n.fract() != 0. || !(15.0..=900.0).contains(&n) {
                        return None;
                    }
                    data["fitnessRestSeconds"] = json!(n as u32);
                }
                crate::preference_mutations::save_fitness::<true>(
                    self.pool,
                    verified.0,
                    crate::preference_mutations::Command {
                        data,
                        key: Some(key),
                        hash: Some(hash.into()),
                    },
                )
                .await
                .into_response()
            }
            RemoveExercise | CreateExercise | EditExercise => {
                let data = drafts::exercise(self.op, fields)?;
                // Let the app schema report detailed field errors when a draft
                // cannot be validated. No transaction has begun at this point.
                let body: axum::body::Bytes = bytes(data);
                let cmd = crate::custom_exercise_write::command(&method, &uri, &body)?;
                crate::custom_exercise_write::execute(self.pool, verified.0, cmd)
                    .await
                    .into_response()
            }
            PostCheck | PatchCheck | RemoveCheck => {
                let data = drafts::check(self.op, fields)?;
                let body: axum::body::Bytes = bytes(data);
                let cmd = crate::body_mutations::command(&method, &uri, &body)?;
                crate::body_mutations::execute(self.pool, verified.0, cmd).await
            }
            Discard | Delete => {
                crate::workout_delete::write(
                    state,
                    verified,
                    uri,
                    json!({"key":key,"hash":hash}).to_string().into(),
                )
                .await
            }
            DeleteRoutine | Duplicate => {
                let mut envelope = json!({"key":key,"hash":hash});
                if self.op == Duplicate {
                    envelope["id"] = json!(drafts::new_id(fields)?);
                }
                crate::routine_mutations::write(
                    state,
                    verified,
                    method,
                    uri,
                    envelope.to_string().into(),
                )
                .await
            }
            Start | Convert | CreateRoutine | EditRoutine | Log | Edit | Retry => {
                let data = match self.op {
                    Start => drafts::start(fields)?,
                    Log | Edit => drafts::workout(self.op, fields, params)?,
                    Retry => json!({}),
                    Convert => json!({"id":drafts::new_id(fields)?}),
                    _ => drafts::routine(self.op, fields, params)?,
                };
                crate::app_fitness::write(state, verified, method, uri, bytes(data)).await
            }
            // Provider operations, media validation and exercise-aware
            // workout editors must retain their atomic hooks on the worker.
            _ => return None,
        };
        Some(reply)
    }
}

async fn decode(op: Change, reply: Response) -> Result<Value, Response> {
    let status = reply.status();
    let body = to_bytes(reply.into_body(), 4096)
        .await
        .map_err(|_| failed())?;
    let value: Value = serde_json::from_slice(&body).map_err(|_| failed())?;
    if status == StatusCode::OK && value["replayed"].is_boolean() {
        return Ok(value);
    }
    let code = value["code"].as_str().unwrap_or("");
    Err(match code {
        "idempotency_key_reused" => problem(
            StatusCode::CONFLICT,
            code,
            "This Idempotency-Key belongs to another request.",
        ),
        "already_in_progress" => problem(
            StatusCode::CONFLICT,
            code,
            "Another workout is already in progress.",
        ),
        "id_taken" => problem(StatusCode::CONFLICT, code, "That id is already in use."),
        "name_taken" => problem(
            StatusCode::CONFLICT,
            code,
            "You already have an exercise with that name.",
        ),
        "hevy_locked" => problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Hevy routines stay in sync. Duplicate this one to edit it.",
        ),
        "forbidden" => problem(
            StatusCode::FORBIDDEN,
            code,
            "Only the account's own exercises can be changed.",
        ),
        "not_found" => op.missing(),
        "routine_not_found" => crate::mobile::not_found("Routine not found."),
        "bad_request" => invalid(true, "", "Invalid fitness data"),
        _ => failed(),
    })
}

impl Change {
    fn missing(self) -> Response {
        crate::mobile::not_found(match self {
            CreateExercise | EditExercise | RemoveExercise => "Exercise not found.",
            PostCheck | PatchCheck | RemoveCheck => "Check-in not found.",
            CreateRoutine | EditRoutine | DeleteRoutine | Duplicate => "Routine not found.",
            _ => "Workout not found.",
        })
    }
    fn reload(self) -> Option<&'static str> {
        match self {
            CreateExercise | EditExercise => Some("fitness.exercise"),
            PostCheck | PatchCheck => Some("fitness.check"),
            Start => Some("fitness.started"),
            Log | Edit | Retry => Some("fitness.saved"),
            _ => None,
        }
    }
}

async fn answer(
    op: Change,
    pool: &PgPool,
    writer: &PgPool,
    user: &User,
    receipt: &Value,
) -> Response {
    if receipt["status"] == 204 {
        return StatusCode::NO_CONTENT.into_response();
    }
    let state = State(pool.clone());
    let viewer = Extension(user.clone());
    if op == Preferences {
        return crate::mobile::fitness_preferences(state, viewer)
            .await
            .into_response();
    }
    let Some(id) = receipt["result"]["id"].as_str().and_then(parse_uuid) else {
        return failed();
    };
    let target = Path(id.to_string());
    let native = (std::env::var("KAMILLE_RUST_JOBS").as_deref() == Ok("1"))
        .then(|| Extension(crate::exercise_reads::NativeFitness(writer.clone())));
    match op {
        PostCheck | PatchCheck => crate::body_checks::detail(
            Some(Extension(Writer(Some(writer.clone())))),
            state,
            viewer,
            target,
        )
        .await
        .into_response(),
        CreateExercise | EditExercise => {
            crate::exercise_reads::detail(native, state, viewer, target)
                .await
                .into_response()
        }
        CreateRoutine | EditRoutine | Duplicate | Convert => {
            crate::fitness_details::routine(state, viewer, target)
                .await
                .into_response()
        }
        Log | Edit | Retry => {
            let Ok(uri) = format!("/api/v1/fitness/workouts/{id}").parse() else {
                return failed();
            };
            super::super::fitness::details::mobile(
                state,
                Extension(Writer(Some(writer.clone()))),
                viewer,
                target,
                uri,
                axum::extract::Query(vec![]),
            )
            .await
            .into_response()
        }
        Start => {
            let reply = crate::live_workout::mobile(native, state, viewer)
                .await
                .into_response();
            if reply.status() != StatusCode::OK {
                return reply;
            }
            let Ok(bytes) = to_bytes(reply.into_body(), 4 * 1024 * 1024).await else {
                return failed();
            };
            let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
                return failed();
            };
            if value["workout"]["id"] != json!(id) {
                return op.missing();
            }
            Json(value).into_response()
        }
        _ => failed(),
    }
}

// A failed connection check rolls back both the rest setting and receipt.
async fn preferences<const K: bool, const B: bool>(
    reader: &PgPool,
    writer: &PgPool,
    user: &User,
    input: AppInput<K, B>,
) -> Result<Response, Response> {
    use crate::database::PREPARE;
    let (key, hash) = input.receipt.ok_or_else(unavailable)?;
    let rest = input
        .fields
        .get("defaultRestSeconds")
        .map(|v| {
            v.as_i64()
                .filter(|n| (15..=900).contains(n))
                .map(|n| n as i32)
                .ok_or_else(|| invalid(true, "defaultRestSeconds", "Expected 15 to 900 seconds"))
        })
        .transpose()?;
    let hevy = input
        .fields
        .get("sendWorkoutsToHevy")
        .filter(|v| !v.is_null())
        .map(|v| {
            v.as_bool()
                .ok_or_else(|| invalid(true, "sendWorkoutsToHevy", "Expected a boolean"))
        })
        .transpose()?;
    let mut tx = writer.begin().await.map_err(|_| unavailable())?;
    let r: Value = sqlx::query_scalar(
        "SELECT public.kamille_api_write_fitness_preferences($1,$2,NULL,NULL,NULL,$3,$4,$5)",
    )
    .bind(&user.id)
    .bind(Uuid::new_v4())
    .bind(rest)
    .bind(key)
    .bind(hash)
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| {
        if e.as_database_error().and_then(|db| db.code()).as_deref() == Some("K0002") {
            problem(
                StatusCode::CONFLICT,
                "idempotency_key_reused",
                "This Idempotency-Key belongs to another request.",
            )
        } else {
            crate::ApiError::mobile(e).into_response()
        }
    })?;
    let replayed = r["replayed"].as_bool().ok_or_else(failed)?;
    if !replayed && let Some(enabled) = hevy {
        let saved: Value = sqlx::query_scalar(
            "SELECT public.kamille_api_write_integration_switch($1,$2,'hevy',$3)",
        )
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .bind(enabled)
        .persistent(*PREPARE)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| crate::ApiError::mobile(e).into_response())?;
        if saved["code"] == "not_connected" {
            return Err((StatusCode::CONFLICT,Json(json!({"error":{"code":"not_connected","message":"Hevy is not connected.","details":{"service":"hevy"}}}))).into_response());
        }
        if saved["enabled"] != enabled {
            return Err(failed());
        }
    }
    tx.commit().await.map_err(|_| unavailable())?;
    if !replayed
        && hevy == Some(true)
        && let Ok(redis) = std::env::var("REDIS_URL")
        && kamille_api::jobs::effects::hevy_drain(&user.id, &redis)
            .await
            .is_err()
    {
        tracing::warn!("Hevy export deferred to the next scheduled sync");
    }
    let mut response =
        crate::mobile::fitness_preferences(State(reader.clone()), Extension(user.clone()))
            .await
            .into_response();
    if replayed && response.status().is_success() {
        response
            .headers_mut()
            .insert("idempotency-replayed", HeaderValue::from_static("true"));
    }
    Ok(response)
}
