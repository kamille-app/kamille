//! Water, and the goal for drinking.
use super::*;

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/nutrition/water", post(log_water))
        .route("/api/nutrition/water/{id}", delete(delete_water))
        .route("/api/nutrition/fluid-goal", put(fluid_goal))
}

fn water(fields: &Fields) -> Option<Value> {
    let mut data = json!({
        "localDate":fields.get("localDate")?.as_str()?,
        "loggedHour":integer(fields,"loggedHour",23)?,
        "loggedMinute":if fields.contains_key("loggedMinute") {integer(fields,"loggedMinute",59)?}else{0},
        "volumeTenthsMl":(number(fields,"volumeMl",0.,5000.)?*10.).round() as i32,
    });
    if fields.contains_key("clientRequestId") {
        data["clientRequestId"] = json!(optional_text(fields, "clientRequestId", 200)?);
    }
    Some(data)
}

async fn log_water(
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
    Input { fields, .. }: Input<false>,
) -> Web {
    let data = water(&fields).ok_or_else(bad)?;
    let Json(reply) =
        crate::mutations::log_water(writer(pool)?, operation(&user), uri, command(data))
            .await
            .map_err(|e| {
                if e.1.0["code"] == "request_conflict" {
                    ApiError::Web(StatusCode::CONFLICT, contract::REUSED_ID).into_response()
                } else {
                    error(e, "That water log was removed.")
                }
            })?;
    let status = match reply["replayed"].as_bool() {
        Some(true) => StatusCode::OK,
        Some(false) => StatusCode::CREATED,
        None => return Err(failed()),
    };
    Ok((status, Json(reply)).into_response())
}

async fn delete_water(
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
    Path(id): Path<String>,
) -> Web {
    const MISSING: &str = "Water log not found";
    let id = parse_uuid(&id).ok_or_else(|| missing(MISSING))?;
    let Json(value) = crate::mutations::water(
        writer(pool)?,
        operation(&user),
        Path(id.to_string()),
        Method::DELETE,
        uri,
        command(json!({})),
    )
    .await
    .map_err(|e| error(e, MISSING))?;
    if value["id"] != id.to_string() {
        return Err(failed());
    }
    Ok(Json(json!({"water":value})).into_response())
}

async fn fluid_goal(
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    Input { fields, .. }: Input<false>,
) -> Web {
    let goal = number(&fields, "goalMl", 500., 8000.)
        .ok_or_else(bad)?
        .round() as i32;
    let reply = crate::fluid_mutations::write::<false>(
        writer(pool)?,
        operation(&user),
        command(json!({"goalMl":goal})),
    )
    .await
    .map_err(|e| error(e, "Fluid goal not found"))?;
    Ok(reply.into_response())
}
