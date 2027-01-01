use super::*;
use sqlx::PgConnection;
use std::time::Duration;

pub(in crate::public) async fn job(
    db: &mut PgConnection,
    user: &str,
    activity: Option<Uuid>,
    action: &str,
) -> Result<Value, ApiError> {
    sqlx::query_scalar("SELECT public.kamille_api_fitness_effect($1,$2,$3,$4)")
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(activity)
        .bind(action)
        .persistent(*PREPARE)
        .fetch_one(db)
        .await
        .map_err(failed)
}

pub(in crate::public) async fn outcome(
    pool: &PgPool,
    user: &str,
    activity: Option<Uuid>,
    job: Value,
    seconds: u64,
) -> Result<Value, ApiError> {
    if job["status"] != "running" && job["status"] != "waiting" {
        return Ok(job);
    }
    let id = job["id"].as_str().and_then(parse_uuid).ok_or_else(bad)?;
    let wait = async {
        loop {
            tokio::time::sleep(Duration::from_millis(350)).await;
            let result = sqlx::query_scalar::<_, Value>(
                "SELECT public.kamille_api_fitness_effect($1,$2,$3,'status')",
            )
            .bind(user)
            .bind(id)
            .bind(activity)
            .persistent(*PREPARE)
            .fetch_one(pool)
            .await
            .map_err(failed)?;
            if result["status"] != "running" && result["status"] != "waiting" {
                return Ok(result);
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(seconds), wait)
        .await
        .map_err(|_| ApiError::Web(StatusCode::GATEWAY_TIMEOUT, "Workout refresh timed out"))?
}

pub(super) async fn exercises(
    State(pool): State<PgPool>,
    Extension(write): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
    Query(params): Query<Params>,
) -> Web {
    let search = uri.path().ends_with("/search");
    if let Some(write) = write.0
        && crate::exercise_reads::needs_linking(&pool, &user.id)
            .await
            .map_err(failed)?
    {
        // The list goes by the names of the sets, so a link changes nothing in it. The
        // search sorts by the last use, which only linked sets have.
        if search {
            link(&write, &user.id).await;
        } else if ask_link(&write, &user.id).await.is_err() {
            tracing::warn!("Exercise linking unavailable");
        }
    }
    let state = State(pool);
    if search {
        crate::exercise_reads::web_search(state, Extension(user), Query(params)).await
    } else {
        crate::exercise_reads::web_list(state, Extension(user), Query(params)).await
    }
}

pub(super) async fn integration(
    Extension(write): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
    Path(raw): Path<String>,
) -> Web {
    let refresh = uri.path().ends_with("/refresh");
    let missing = || {
        ApiError::not_found(if refresh {
            "Activity not found"
        } else {
            "Workout not found"
        })
    };
    let id = parse_uuid(&raw).ok_or_else(missing)?;
    let pool = writer(write)?;
    let mut tx = pool.begin().await.map_err(failed)?;
    let ack = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_workout_integration($1,$2,$3,$4)",
    )
    .bind(&user.id)
    .bind(Uuid::new_v4())
    .bind(id)
    .bind(if refresh { "refresh" } else { "hevy" })
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await
    .map_err(failed)?;
    if ack["code"] == "not_strava" {
        return Err(ApiError::Web(
            StatusCode::BAD_REQUEST,
            "Only Strava activities can be refreshed",
        ));
    }
    if ack["id"] != json!(id) {
        return Err(missing());
    }
    let pending = job(
        &mut tx,
        &user.id,
        Some(id),
        if refresh { "strava" } else { "hevy" },
    )
    .await?;
    if pending["status"] == "missing" {
        return Err(missing());
    }
    tx.commit().await.map_err(failed)?;
    if !refresh {
        return Ok(Json(json!({"ok":true})).into_response());
    }
    // The refresh goes on, and a repeat would ask for another one.
    let outcome = outcome(&pool, &user.id, Some(id), pending, 30)
        .await
        .map_err(|e| e.repeat(Repeat::CheckFirst))?;
    match outcome["status"].as_str(){
   Some("done")=>Ok(Json(json!({"success":true,"photosImported":outcome["photosImported"],"photosFailed":outcome["photosFailed"]})).into_response()),
   Some("busy")=>Err(ApiError::Web(StatusCode::CONFLICT,"Kamille is loading this workout from Strava already.")),
   Some("limited")=>Ok((StatusCode::TOO_MANY_REQUESTS,[("retry-after",outcome["retry"].as_u64().unwrap_or(900).to_string())],Json(json!({"error":"You've refreshed several workouts from Strava just now."}))).into_response()),
   _=>Err(ApiError::Web(StatusCode::BAD_GATEWAY,"Failed to refresh activity"))
 }
}

pub(in crate::public) async fn link(write: &PgPool, user: &str) {
    // Legacy imports may have no linked exercise IDs yet. Linking on read is
    // best effort. Never hold a database connection waiting for the worker.
    {
        let link = async {
            let pending = ask_link(write, user).await?;
            outcome(write, user, None, pending, 3).await
        };
        if link.await.is_err() {
            tracing::warn!("Exercise linking unavailable");
        }
    }
}

/// Ask for the linking. A request that still waits, runs or has just ended counts for this one.
async fn ask_link(write: &PgPool, user: &str) -> Result<Value, ApiError> {
    let mut db = write.acquire().await.map_err(failed)?;
    job(&mut db, user, None, "link").await
}
