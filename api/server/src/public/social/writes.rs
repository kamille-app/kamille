use super::*;
use crate::{feed_reactions::update_key, js_trim, parse_uuid};
use chrono::{DateTime, SecondsFormat};
pub(super) fn routes() -> Router<PgPool> {
    let mut router = Router::new().route("/api/activities/create", post(manual));
    for path in [
        "/api/social/friends",
        "/api/social/blocks",
        "/api/activities/{id}/likes",
        "/api/comments/{id}/likes",
        "/api/feed/updates/{key}/likes",
        "/api/feed/update-comments/{id}/likes",
    ] {
        router = router.route(path, post(write).delete(write));
    }
    for path in [
        "/api/social/friend-requests/accept",
        "/api/social/friend-requests/decline",
        "/api/social/friend-requests/cancel",
        "/api/activities/{id}/comments",
        "/api/feed/updates/{key}/comments",
    ] {
        router = router.route(path, post(write));
    }
    for path in [
        "/api/activities/{id}/comments/{commentId}",
        "/api/feed/updates/{key}/comments/{commentId}",
    ] {
        router = router.route(path, axum::routing::delete(write));
    }
    router
}

/// Each change is one statement, and nothing is read after it. So a busy
/// database saved nothing.
async fn write(
    reader: State<PgPool>,
    writer: Extension<Writer>,
    user: Extension<User>,
    req: Request,
) -> Response {
    let reply = change(reader, writer, user, req).await;
    Contract::Web.repeat(reply.unwrap_or_else(|r| r), Repeat::Safe)
}

async fn change(
    State(reader): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    req: Request,
) -> Result<Response, Response> {
    let uri = req.uri().clone();
    let parts = uri
        .path()
        .trim_start_matches("/api/")
        .split('/')
        .collect::<Vec<_>>();
    let add = req.method() == Method::POST;
    let switch = if add { "add" } else { "remove" };
    let absent = |msg| ApiError::not_found(msg).into_response();
    let bad = || invalid().into_response();
    let unavailable = || super::unavailable().into_response();
    let activity = || absent("Activity not found");
    let comment = || absent("Comment not found");
    let update = || absent("Update not found");
    let bucket = match parts.as_slice() {
        ["social", "blocks"] => Some(Kind::Block),
        [.., "likes"] => Some(Kind::Like),
        [.., "comments"] if add => Some(Kind::Comment),
        _ => None,
    };
    if let Some(limited) = bucket.and_then(|k| limit(&user.id, k)) {
        return Err(limited);
    }
    let (kind, mut d) = match parts.as_slice() {
        ["social", "friends"] => ("friend", json!({"action":switch})),
        ["social", "friend-requests", act] => ("friend", json!({"action":act})),
        ["social", "blocks"] => ("block", json!({"action":switch})),
        ["activities", id, "likes"] => (
            "like",
            json!({"activityId":parse_uuid(id).ok_or_else(activity)?,"action":switch}),
        ),
        ["comments", id, "likes"] => (
            "like",
            json!({"commentId":parse_uuid(id).ok_or_else(comment)?,"action":switch}),
        ),
        ["activities", id, "comments", rest @ ..] => (
            "comment",
            json!({"activityId":parse_uuid(id).ok_or_else(activity)?,
            "commentId":rest.first().map(|s|parse_uuid(s).ok_or_else(comment)).transpose()?,"action":if add{"create"}else{"delete"}}),
        ),
        ["feed", "updates", key, "likes"] => (
            "feed",
            json!({"updateKey":update_key(key).ok_or_else(update)?,"action":if add{"like"}else{"unlike"}}),
        ),
        ["feed", "updates", key, "comments", rest @ ..] => (
            "feed",
            json!({"updateKey":update_key(key).ok_or_else(update)?,
            "commentId":rest.first().map(|s|parse_uuid(s).ok_or_else(comment)).transpose()?,"action":if add{"add_comment"}else{"delete_comment"}}),
        ),
        ["feed", "update-comments", id, "likes"] => (
            "feed",
            json!({"commentId":parse_uuid(id).ok_or_else(comment)?,"action":if add{"like_comment"}else{"unlike_comment"}}),
        ),
        _ => return Err(bad()),
    };
    let pool = writer.0.as_ref().ok_or_else(unavailable)?;
    let creating = matches!(d["action"].as_str(), Some("create" | "add_comment"));
    if creating || matches!(kind, "friend" | "block") {
        let input = Input::<false>::from_request(req, &()).await?.fields;
        if creating {
            let body = input
                .get("body")
                .and_then(Value::as_str)
                .filter(|s| (1..=2000).contains(&s.encode_utf16().count()))
                .ok_or_else(bad)?;
            d["body"] = json!(body);
        } else {
            let other = input
                .get("userId")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .ok_or_else(bad)?;
            if other == user.id {
                if kind == "block" && !add {
                    return Ok(Json(json!({"relationship":"none"})).into_response());
                }
                return Err(ApiError::Web(
                    StatusCode::BAD_REQUEST,
                    if kind == "block" {
                        "You can't block yourself"
                    } else {
                        "You can't add yourself as a friend"
                    },
                )
                .into_response());
            }
            if other.len() > 128
                || !other
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
            {
                if kind == "block" && !add {
                    return Ok(Json(json!({"relationship":"none"})).into_response());
                }
                return Err(absent("User not found"));
            }
            d["userId"] = json!(other);
        }
    }
    let avatar = if creating {
        avatars(pool, &user.id, std::slice::from_ref(&user.id), false)
            .await
            .map_err(IntoResponse::into_response)?
            .remove(&user.id)
    } else {
        None
    };
    let provider = kind == "feed"
        && feed::resolve_provider(&reader, pool, &user.id, &mut d)
            .await
            .map_err(IntoResponse::into_response)?;
    let statement = if provider {
        sqlx::query_scalar("SELECT public.kamille_api_social_provider($1,$2,$3)")
            .bind(&user.id)
            .bind(Uuid::new_v4())
            .bind(&d)
    } else {
        sqlx::query_scalar("SELECT public.kamille_api_social($1,$2,$3,$4)")
            .bind(&user.id)
            .bind(Uuid::new_v4())
            .bind(kind)
            .bind(&d)
    };
    let mut reply: Value = statement
        .persistent(*PREPARE)
        .fetch_one(pool)
        .await
        .map_err(
            |e| match e.as_database_error().and_then(|d| d.code()).as_deref() {
                Some("K0004") if matches!(kind, "friend" | "block") => absent("User not found"),
                Some("K0004") if d["commentId"].is_string() => comment(),
                Some("K0006" | "K0004") => activity(),
                Some("22023") => bad(),
                Some("K0007") if provider => update(),
                _ => ApiError::database(e, "Failed to save social action").into_response(),
            },
        )?;
    match reply["code"].as_str() {
        Some("missing_request") => return Err(absent("Friend request not found")),
        Some("not_found") => return Err(update()),
        Some("comment_not_found") => return Err(comment()),
        Some("forbidden") => {
            return Err(ApiError::Web(StatusCode::FORBIDDEN, "Unauthorized").into_response());
        }
        Some("limit") => return Err(Contract::Web.limited(reply["seconds"].as_u64().unwrap_or(60))),
        Some(_) => return Err(unavailable()),
        None => (),
    }
    if creating {
        if reply["comment"]["userId"] != user.id {
            return Err(unavailable());
        }
        reply["comment"]["authorImage"] = json!(avatar);
    }
    Ok(Json(reply).into_response())
}

async fn manual(
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    input: Input<false>,
) -> Result<Response, ApiError> {
    let f = input.fields;
    let mut data = json!({"id":f.get("id").cloned().unwrap_or_else(||json!(Uuid::new_v4())),
        "sport":f.get("sport"),"visibility":f.get("visibility").cloned().unwrap_or_else(||json!("followers"))});
    for k in [
        "title",
        "notes",
        "startTime",
        "endTime",
        "durationSec",
        "distanceM",
        "elevationGainM",
        "caloriesKcal",
        "avgHr",
        "maxHr",
        "rpe",
    ] {
        data[k] = match f.get(k) {
            None => Value::Null,
            Some(Value::String(s)) if matches!(k, "title" | "notes") => {
                json!(Some(js_trim(s)).filter(|s| !s.is_empty()))
            }
            Some(Value::String(s)) if matches!(k, "startTime" | "endTime") => json!(
                DateTime::parse_from_rfc3339(s)
                    .map_err(|_| invalid())?
                    .to_utc()
                    .to_rfc3339_opts(SecondsFormat::Millis, true)
            ),
            Some(n)
                if n.as_f64()
                    .is_some_and(|v| v.fract() == 0.0 && (0.0..=i32::MAX as f64).contains(&v)) =>
            {
                json!(n.as_f64().unwrap() as u64)
            }
            _ => return Err(invalid()),
        };
    }
    let (id, mut content) =
        crate::workout_log::manual_command(data.to_string().as_bytes()).ok_or_else(invalid)?;
    let receipt: Value =
        sqlx::query_scalar("SELECT public.kamille_api_manual_activity($1,$2,$3,$4)")
            .bind(&user.id)
            .bind(Uuid::new_v4())
            .bind(id)
            .bind(&content)
            .persistent(*PREPARE)
            .fetch_one(writer.0.as_ref().ok_or_else(unavailable)?)
            .await
            .map_err(|e| ApiError::database(e, "Failed to create activity").repeat(Repeat::Safe))?;
    if receipt["code"] == "unexecuted" {
        let prior = sqlx::query_scalar::<_, Option<Value>>(
            "SELECT public.kamille_api_manual_replay($1,$2)",
        )
        .bind(&user.id)
        .bind(id)
        .persistent(*PREPARE)
        .fetch_one(writer.0.as_ref().ok_or_else(unavailable)?)
        .await
        // The ID was taken, so nothing was saved.
        .map_err(|e| ApiError::database(e, "Failed to load activity").repeat(Repeat::Safe))?;
        if let Some(row) = prior
            && row["source"] == "manual"
            && content
                .as_object()
                .is_some_and(|fields| fields.iter().all(|(k, v)| row.get(k) == Some(v)))
        {
            return Ok((StatusCode::CREATED, Json(row)).into_response());
        }
        return Err(ApiError::Web(
            StatusCode::CONFLICT,
            "This id was already used for another workout. Send a new one.",
        ));
    }
    if receipt["id"] != id.to_string() || !receipt["createdAt"].is_string() {
        return Err(unavailable());
    }
    content.as_object_mut().ok_or_else(unavailable)?.extend(json!({"id":id,"userId":user.id,"providerSlug":null,"externalId":null,"source":"manual",
        "routePolyline":null,"status":"active","providerData":{},"providerVisibilitySource":null,"likesCount":0,"commentsCount":0,
        "deletedAt":null,"createdAt":receipt["createdAt"],"updatedAt":receipt["createdAt"]}).as_object().unwrap().clone());
    Ok((StatusCode::CREATED, Json(content)).into_response())
}
