use crate::{ApiError, database::PREPARE, parse_uuid, public::Repeat};
use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};
use kamille_platform::{
    media_changes::{bad, database, message, missing, unavailable},
    posters::Posters,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(in crate::public) async fn page(
    reader: &PgPool,
    pool: &PgPool,
    user: &str,
    action: &str,
    mut data: Value,
) -> Result<Value, Response> {
    let id = data["id"].as_str().and_then(parse_uuid);
    let films = matches!(action, "letterboxd-match" | "letterboxd-films");
    let posters = if films {
        Some(
            Posters::load(reader)
                .await
                .map_err(|e| ApiError::mobile(e).repeat(Repeat::Safe).into_response())?,
        )
    } else {
        None
    };
    if action == "letterboxd-match" {
        let choice = &data["choice"];
        let decision = if choice["undo"] == true {
            "undo"
        } else if choice["skip"] == true {
            "skip"
        } else {
            "title"
        };
        data = json!({"key":data["key"],"choice":decision,"titleId":choice["titleId"]});
    } else {
        data["push"] = json!(
            std::env::var("KAMILLE_RUST_PUSH").as_deref() == Ok("1")
                || kamille_api::jobs::push::configured()
        );
    }
    let mut reply =
        sqlx::query_scalar::<_, Value>("SELECT public.kamille_api_import_page($1,$2,$3,$4,$5)")
            .bind(user)
            .bind(Uuid::new_v4())
            .bind(action)
            .bind(id)
            .bind(data)
            .persistent(*PREPARE)
            .fetch_one(pool)
            .await
            .map_err(database)?;
    if let Some(Value::Array(items)) = reply.as_object_mut().and_then(|o| o.remove("push")) {
        for item in items {
            kamille_api::jobs::notify_devices(&item).await;
        }
    }
    if let Some(code) = reply["code"].as_str() {
        return Err(match code {
            "not_found" => missing("Import not found"),
            "not_ready" => bad("This import is not ready to review."),
            "closed" => message(
                StatusCode::CONFLICT,
                "This import can no longer be changed.",
            ),
            "film_not_found" => bad("That film cannot be matched."),
            "title_not_found" => bad("That title is not in the catalog."),
            _ => unavailable(),
        });
    }
    if let Some(posters) = posters {
        if let Some(film) = reply.get_mut("film") {
            decorate(film, &posters);
        }
        for key in ["matched", "needs"] {
            if let Some(rows) = reply.get_mut(key).and_then(Value::as_array_mut) {
                for film in rows {
                    decorate(film, &posters);
                }
            }
        }
    }
    if let Some(obj) = reply.get_mut("preview").and_then(Value::as_object_mut) {
        let source = obj.remove("source");
        obj.insert("tagsNote".into(),match source.as_ref().and_then(Value::as_str){
            Some("storygraph")=>json!("StoryGraph tags, moods and content warnings are not imported. For a book you read more than once, only the latest read is kept."),
            _=>json!("Other Goodreads shelves are not imported. Only the exclusive shelf is used.")
        });
    }
    Ok(reply)
}

fn decorate(film: &mut Value, posters: &Posters) {
    if let Some(items) = film["candidates"].as_array_mut() {
        for item in items {
            if let Some(obj) = item.as_object_mut() {
                let path = obj.remove("posterPath");
                obj.insert(
                    "posterUrl".into(),
                    json!(posters.url(path.as_ref().and_then(Value::as_str))),
                );
            }
        }
    }
}
