use super::*;
use crate::{feed_reactions::update_key, js_trim};

fn github_line(counts: &Value) -> String {
    [
        ("commits", "commit", "commits"),
        ("prsOpened", "pull request opened", "pull requests opened"),
        ("prsMerged", "pull request merged", "pull requests merged"),
        ("reviews", "review", "reviews"),
        ("comments", "comment", "comments"),
        ("issuesOpened", "issue opened", "issues opened"),
    ]
    .into_iter()
    .filter_map(|(key, one, many)| {
        let n = counts[key].as_u64().filter(|n| *n > 0)?;
        let mut digits = n.to_string();
        for i in (1..digits.len()).rev().skip(2).step_by(3) {
            digits.insert(i, ',');
        }
        Some(format!("{digits} {}", if n == 1 { one } else { many }))
    })
    .collect::<Vec<_>>()
    .join(", ")
}

fn snapshot(row: &Value) -> Result<Value, ApiError> {
    let review = row["review"]
        .as_str()
        .map(js_trim)
        .filter(|s| !s.is_empty());
    Ok(match row["type"].as_str() {
        Some("book") => {
            json!({"type":"book","event":row["event"],"title":row["title"],"authors":row["authors"].as_str().filter(|s|!s.is_empty()),"rating":row["rating"],"review":review})
        }
        Some("watch") => {
            json!({"type":"watch","event":row["event"],"kind":row["kind"],"title":row["title"],"year":row["year"],"episodes":row["episodeLabel"],"rating":row["rating"],"review":review})
        }
        Some("github") => {
            json!({"type":"github_week","monday":row["monday"],"totals":github_line(&row["counts"])})
        }
        Some("playlist") => json!({"type":"music","day":row["day"],"songCount":row["songCount"]}),
        _ => return Err(unavailable()),
    })
}

async fn missing(kind: &str, start: Instant) -> ApiError {
    // A hidden report is retained. Its response must be indistinguishable
    // from a missing target, including the 500ms response holding interval.
    let delay = Duration::from_millis(500 - (start.elapsed().as_millis() % 500) as u64);
    tokio::time::sleep(delay).await;
    ApiError::not_found(match kind {
        "person" => "User not found",
        "post" => "Post not found",
        _ => "Comment not found",
    })
}

pub(super) async fn report(
    State(reader): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    input: Input<false>,
) -> Result<Response, ApiError> {
    if let Some(r) = limit(&user.id, Kind::Report) {
        return Ok(r);
    }
    let writer = writer.0.as_ref().ok_or_else(unavailable)?;
    let start = Instant::now();
    let data = prepare(&reader, writer, &user, input.fields, start)
        .await
        .map_err(|e| e.repeat(Repeat::Safe))?;
    let kind = data["kind"].as_str().ok_or_else(invalid)?;
    let result: Value = sqlx::query_scalar("SELECT public.kamille_api_social_report($1,$2,$3)")
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .bind(&data)
        .persistent(*PREPARE)
        .fetch_one(writer)
        .await
        .map_err(|e| ApiError::database(e, "Failed to submit report").repeat(Repeat::Safe))?;
    match result["code"].as_str() {
        Some("missing") => Err(missing(kind, start).await),
        Some("self") => Err(ApiError::Web(
            StatusCode::BAD_REQUEST,
            "You can't report yourself",
        )),
        None if result["alreadyReported"].is_boolean() => Ok(Json(result).into_response()),
        _ => Err(unavailable()),
    }
}

async fn prepare(
    reader: &PgPool,
    writer: &PgPool,
    user: &User,
    fields: serde_json::Map<String, Value>,
    start: Instant,
) -> Result<Value, ApiError> {
    let target = fields.get("target").ok_or_else(invalid)?;
    let kind = target["type"]
        .as_str()
        .filter(|s| matches!(*s, "person" | "post" | "comment"))
        .ok_or_else(invalid)?;
    let id = target[if kind == "person" { "userId" } else { "postId" }]
        .as_str()
        .filter(|s| (1..=200).contains(&s.encode_utf16().count()))
        .ok_or_else(invalid)?;
    let reason = fields
        .get("reason")
        .and_then(Value::as_str)
        .filter(|s| {
            matches!(
                *s,
                "spam" | "harassment" | "sexual" | "violence" | "impersonation" | "other"
            )
        })
        .ok_or_else(invalid)?;
    let note = match fields.get("note") {
        Some(Value::Null) => None,
        Some(Value::String(s)) => Some(js_trim(s)).filter(|s| !s.is_empty()),
        _ => return Err(invalid()),
    };
    if note.is_some_and(|s| s.contains('\0') || s.encode_utf16().count() > 1000) {
        return Err(invalid());
    }
    let block = fields
        .get("alsoBlock")
        .and_then(Value::as_bool)
        .ok_or_else(invalid)?;
    let mut data = json!({"kind":kind,"targetId":id,"reason":reason,"note":note,"alsoBlock":block});
    if kind == "person" {
        if id.contains('\0') {
            return Err(missing(kind, start).await);
        }
    } else {
        let key = if let Some(workout) = id.strip_prefix("workout:") {
            let Ok(uuid) = Uuid::parse_str(workout) else {
                return Err(missing(kind, start).await);
            };
            if uuid.to_string() != workout.to_ascii_lowercase() {
                return Err(missing(kind, start).await);
            }
            format!("workout:{uuid}")
        } else if let Some(k) = update_key(id).filter(|s| s == id) {
            if let Some(row) = feed::updates(reader, writer, &user.id, None, None, Some(&k))
                .await?
                .first()
            {
                data["owner"] = row["userId"].clone();
                data["post"] = snapshot(row)?;
            }
            k
        } else {
            return Err(missing(kind, start).await);
        };
        data["postId"] = json!(key);
        data["targetId"] = if kind == "comment" {
            json!(
                target["commentId"]
                    .as_str()
                    .and_then(crate::parse_uuid)
                    .ok_or_else(invalid)?
            )
        } else {
            json!(key)
        };
    }

    Ok(data)
}

pub(in crate::public) async fn app_report(
    reader: &PgPool,
    writer: &PgPool,
    user: &User,
    fields: serde_json::Map<String, Value>,
    receipt: Option<(Uuid, String)>,
    delay: Option<i32>,
) -> Response {
    use crate::{not_found, public::input::invalid};
    let start = Instant::now();
    let failed = || Contract::App.error(StatusCode::SERVICE_UNAVAILABLE);
    let Some((key, hash)) = receipt else {
        return failed();
    };
    let Some(id) = fields
        .get("id")
        .and_then(Value::as_str)
        .and_then(crate::parse_uuid)
        .filter(|u| u.get_version_num() == 4)
    else {
        return invalid(true, "id", "Expected a new UUID");
    };
    let kind = fields
        .get("target")
        .and_then(|t| t["type"].as_str())
        .unwrap_or("")
        .to_owned();
    let absent = || {
        not_found(match kind.as_str() {
            "person" => "Person not found.",
            "post" => "Post not found.",
            _ => "Comment not found.",
        })
    };
    let data = match prepare(reader, writer, user, fields, start).await {
        Ok(d) => d,
        Err(ApiError::Web(StatusCode::NOT_FOUND, _)) => return absent(),
        Err(ApiError::Web(StatusCode::BAD_REQUEST, _)) => {
            return invalid(true, "target", "Invalid report");
        }
        Err(e @ (ApiError::Waited(_) | ApiError::Busy(..))) => return e.into_response(),
        Err(_) => return failed(),
    };
    let result = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_app_report($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(&user.id)
    .bind(Uuid::new_v4())
    .bind(id)
    .bind(data)
    .bind(key)
    .bind(hash)
    .bind(delay)
    .persistent(*PREPARE)
    .fetch_one(writer)
    .await;
    let mut result = match result {
        Ok(v) => v,
        Err(e) => return ApiError::mobile(e).into_response(),
    };
    match result["code"].as_str() {
        Some("missing") => {
            let _ = missing(&kind, start).await;
            return absent();
        }
        Some("self") => return invalid(true, "target", "This is the account's own"),
        Some("limit") => return Contract::App.limited(result["seconds"].as_u64().unwrap_or(60)),
        Some(code @ ("id_taken" | "idempotency_key_reused")) => {
            let msg = if code == "id_taken" {
                "That id is already in use."
            } else {
                "This Idempotency-Key belongs to another request."
            };
            return (
                StatusCode::CONFLICT,
                Json(json!({"error":{"code":code,"message":msg}})),
            )
                .into_response();
        }
        Some(_) => return failed(),
        None => {}
    }
    let answer = result["answer"].take();
    let status = match (
        result["status"].as_u64(),
        answer["alreadyReported"].as_bool(),
    ) {
        (Some(201), Some(false)) => StatusCode::CREATED,
        (Some(200), Some(true)) => StatusCode::OK,
        _ => return failed(),
    };
    let Some(id) = answer["id"].as_str().and_then(crate::parse_uuid) else {
        return failed();
    };
    let Some(blocked) = answer["isBlocked"].as_bool() else {
        return failed();
    };
    let mut res = (
        status,
        Json(json!({"id":id,"isBlocked":blocked,"alreadyReported":status==StatusCode::OK})),
    )
        .into_response();
    if result["replayed"] == true {
        res.headers_mut().insert(
            "idempotency-replayed",
            axum::http::HeaderValue::from_static("true"),
        );
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reports_omit_playlist_names_and_provider_content() {
        let data = json!({"type":"playlist","day":"2026-12-25","songCount":12,"playlist":{"name":"private"},"songs":[{"name":"private"}]});
        assert_eq!(
            snapshot(&data).ok().unwrap(),
            json!({"type":"music","day":"2026-12-25","songCount":12})
        );
        assert_eq!(
            github_line(&json!({"commits":10000,"comments":1})),
            "10,000 commits, 1 comment"
        );
    }
}
