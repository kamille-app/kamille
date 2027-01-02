//! The photo of a recipe. Its upload goes the way of every photo in `photos`.
use super::*;
use crate::database::PREPARE;
use chrono::Utc;
use food_pictures::db;
use kamille_platform::files;
use photos::{Done, Target, attach_bytes, process, reload, reserve, timestamp};

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/recipes/{id}/photo-upload", post(reserve))
        .route(
            "/api/recipes/{id}/photo",
            get(image).post(attach).put(reload).delete(remove),
        )
}

async fn image(
    State(pool): State<PgPool>,
    Extension(writer): Extension<Writer>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
    Query(params): Query<Vec<(String, String)>>,
) -> Result<Response, ApiError> {
    let id = parse_uuid(&raw).ok_or_else(|| ApiError::not_found("File not found"))?;
    let (file, owner) = direct::image(&pool, &user.id, id).await?;
    let variant = param(&params, "variant");
    let link = files::link(
        writer.0.as_ref(),
        Some(&owner),
        file,
        variant,
        owner != user.id,
    );
    link.await?.redirect()
}

/// What a saved change shows.
async fn view(pool: &PgPool, user: &str, done: Done) -> Web {
    let id = match done {
        Done::Saved(Target::Recipe(id)) => id,
        Done::Answer(response) => return Ok(response),
        Done::Saved(_) => return Err(failed()),
    };
    let seen = find(pool, user, id).await;
    seen.map_err(|r| Contract::Web.repeat(r, Repeat::CheckFirst))
}

async fn find(pool: &PgPool, user: &str, id: Uuid) -> Web {
    let recipe = direct::read(pool, user, id).await.map_err(safe)?;
    if recipe["isOwner"] != true {
        return Err(missing("Recipe not found"));
    }
    Ok(Json(json!({"recipe":recipe})).into_response())
}

async fn attach(
    State(reader): State<PgPool>,
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
    Input { fields, .. }: Input<false>,
) -> Web {
    let id = fields
        .get("uploadId")
        .and_then(Value::as_str)
        .and_then(parse_uuid)
        .ok_or_else(bad)?;
    let target = Target::from(&uri, &fields, id)?;
    let done = process(reader.clone(), pool, user.clone(), target, id).await?;
    view(&reader, &user.id, done).await
}

async fn remove(
    State(reader): State<PgPool>,
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
) -> Web {
    let data = json!({"now":timestamp(Utc::now())});
    let target = Target::from(&uri, &Fields::new(), Uuid::nil())?;
    let mut tx = writer(pool)?.begin().await.map_err(db)?;
    target.action(&mut tx, &user.id, "delete", data).await?;
    tx.commit().await.map_err(db)?;
    view(&reader, &user.id, Done::Saved(target)).await
}

// Reuse reservation, quota, cleanup and final registration. The temporary
// upload is never made public or signed for the caller.
pub(in crate::public) async fn copy(
    reader: &PgPool,
    writer: &PgPool,
    user: &User,
    id: Uuid,
    key: &str,
) -> Web {
    let bytes = files::download(key, 10 * 1024 * 1024)
        .await
        .map_err(IntoResponse::into_response)?;
    attach_photo(reader, writer, user, id, bytes).await
}

pub(in crate::public) async fn attach_photo(
    reader: &PgPool,
    writer: &PgPool,
    user: &User,
    id: Uuid,
    bytes: Vec<u8>,
) -> Web {
    let done = attach_bytes(reader, writer, user, Target::Recipe(id), bytes).await?;
    view(reader, &user.id, done).await
}

pub(super) async fn delete_recipe(writer: PgPool, user: &str, id: Uuid) -> Web {
    let mut tx = writer.begin().await.map_err(db)?;
    Target::Recipe(id)
        .action(
            &mut tx,
            user,
            "delete",
            json!({"now":timestamp(Utc::now())}),
        )
        .await?;
    let reply = sqlx::query_scalar::<_, Value>(
        "SELECT public.kamille_api_delete_recipe($1,$2,$3,NULL,NULL)",
    )
    .bind(user)
    .bind(Uuid::new_v4())
    .bind(id)
    .persistent(*PREPARE)
    .fetch_one(&mut *tx)
    .await
    .map_err(db)?;
    if reply["id"] != id.to_string() {
        return Err(failed());
    }
    tx.commit().await.map_err(db)?;
    Ok(Json(json!({"success":true,"erasingFiles":1})).into_response())
}
