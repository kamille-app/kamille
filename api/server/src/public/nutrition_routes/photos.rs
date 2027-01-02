//! Authenticate first, keep pending keys internal and only attach re-encoded
//! pixels. Commit the original claim and the final registry link together.
pub(in crate::public) mod app;
use super::*;
use crate::{database::PREPARE, pagination::param, recipe_reads::direct};
use axum::extract::Query;
use chrono::{DateTime, SecondsFormat, Utc};
use kamille_platform::{files, pictures, uploads};
use sqlx::{PgConnection, Postgres};
use std::{
    collections::HashMap,
    env,
    sync::{LazyLock, Mutex},
    time::Instant,
};

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/nutrition/photos/uploads", post(reserve))
        .route("/api/nutrition/photos/uploads/{id}/attach", post(meal))
        .route("/api/nutrition/photos/{id}", delete(remove))
        .route("/api/nutrition/food-pictures", put(choose).delete(remove))
        .route("/api/nutrition/food-pictures/own-upload", post(reserve))
        .route("/api/nutrition/food-pictures/own", post(attach))
        .route("/api/recipes/{id}/photo-upload", post(reserve))
        .route("/api/recipes/{id}/photo", post(attach).delete(remove))
}
type Tx = sqlx::Transaction<'static, Postgres>;

static LIMITS: LazyLock<Mutex<HashMap<String, (usize, Instant)>>> = LazyLock::new(Default::default);
pub(in crate::public) fn limit(
    tag: &str,
    user: &str,
    max: usize,
    period: u64,
) -> Result<(), Response> {
    let mut window = LIMITS.lock().map_err(|_| unavailable())?;
    let now = Instant::now();
    if window.len() > 8192 {
        window.retain(|_, (_, end)| *end > now);
    }
    if window.len() > 8192 {
        return Err(unavailable());
    }
    let end = now + std::time::Duration::from_secs(period);
    let row = window.entry(format!("{tag}:{user}")).or_insert((0, end));
    if row.1 <= now {
        *row = (0, end)
    }
    if row.0 >= max {
        let wait = (row.1 - now).as_secs() + 1;
        return Err((StatusCode::TOO_MANY_REQUESTS,[("retry-after",wait.to_string())],Json(json!({"error":format!("Too many requests. Try again in {wait} seconds."),"code":"rate_limited"}))).into_response());
    }
    row.0 += 1;
    Ok(())
}

fn db(e: sqlx::Error) -> Response {
    if e.as_database_error().and_then(|d| d.code()).as_deref() == Some("K0004") {
        return missing("Food not found");
    }
    safe(ApiError::database(e, "Failed to save photo"))
}
fn issue(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({"code":code,"error":message}))).into_response()
}
fn upload_missing() -> Response {
    issue(
        StatusCode::NOT_FOUND,
        "upload_not_found",
        "Upload not found",
    )
}
fn timestamp(now: DateTime<Utc>) -> String {
    now.to_rfc3339_opts(SecondsFormat::Millis, true)
}
fn mime(fields: &Fields) -> Result<&'static str, Response> {
    match optional_text(fields, "contentType", 100)
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("image/jpeg" | "image/jpg") => Ok("image/jpeg"),
        Some("image/png") => Ok("image/png"),
        Some("image/webp") => Ok("image/webp"),
        _ => Err(issue(
            StatusCode::BAD_REQUEST,
            "unsupported_type",
            "Choose a JPEG, PNG or WebP photo.",
        )),
    }
}
fn setting(key: &str) -> Result<String, Response> {
    env::var(key)
        .ok()
        .filter(|s| !s.is_empty())
        .ok_or_else(unavailable)
}
fn storage(now: DateTime<Utc>, mime: &str, size: i32) -> Result<Value, Response> {
    let bucket = setting("S3_BUCKET")?;
    let region = setting("S3_REGION")?;
    let endpoint = setting("S3_ENDPOINT")?;
    let http = format!("{}/{bucket}/", endpoint.trim_end_matches('/'));
    let cdn = setting("S3_PUBLIC_BASE_URL")
        .ok()
        .map(|s| format!("{}/", s.trim_end_matches('/')));
    Ok(
        json!({"day":now.format("%Y/%m/%d").to_string(),"bucket":bucket,"region":region,"httpBase":http,"cdnBase":cdn,"sizeBytes":size,"contentType":mime}),
    )
}

enum Target {
    Meal(Uuid),
    Food(String),
    Recipe(Uuid),
}
impl Target {
    fn kind(&self) -> &'static str {
        match self {
            Self::Meal(_) => "meal",
            Self::Recipe(_) => "recipe",
            Self::Food(_) => "food",
        }
    }
    fn from(uri: &Uri, fields: &Fields, upload: Uuid) -> Result<Self, Response> {
        if uri.path().starts_with("/api/recipes/") {
            let recipe = uri
                .path()
                .split('/')
                .nth(3)
                .and_then(parse_uuid)
                .ok_or_else(|| missing("Recipe not found"))?;
            Ok(Self::Recipe(recipe))
        } else if uri.path().starts_with("/api/nutrition/food-pictures") {
            let key = optional_text(fields, "key", 200)
                .filter(|k| !k.is_empty())
                .ok_or_else(bad)?;
            Ok(Self::Food(key.to_owned()))
        } else {
            Ok(Self::Meal(upload))
        }
    }
    async fn action(
        &self,
        conn: &mut PgConnection,
        user: &str,
        action: &str,
        data: Value,
    ) -> Result<Value, Response> {
        let op = Uuid::new_v4();
        let query = match self {
            Self::Meal(id) => sqlx::query_scalar::<_, Value>(
                "SELECT public.kamille_api_nutrition_photo($1,$2,$3,$4,$5)",
            )
            .bind(user)
            .bind(op)
            .bind(id),
            Self::Recipe(id) => sqlx::query_scalar::<_, Value>(
                "SELECT public.kamille_api_recipe_photo($1,$2,$3,$4,$5)",
            )
            .bind(user)
            .bind(op)
            .bind(id),
            Self::Food(key) => sqlx::query_scalar::<_, Value>(
                "SELECT public.kamille_api_food_picture($1,$2,$3,$4,$5)",
            )
            .bind(user)
            .bind(op)
            .bind(key),
        };
        let reply = query
            .bind(action)
            .bind(data)
            .persistent(*PREPARE)
            .fetch_one(conn)
            .await
            .map_err(db)?;
        if reply["code"] == "not_found" {
            return Err(missing(if matches!(self, Self::Recipe(_)) {
                "Recipe not found"
            } else {
                "Food not found"
            }));
        }
        if reply["code"] == "photo_not_found" {
            return Err(issue(
                StatusCode::NOT_FOUND,
                "photo_not_found",
                "Photo not found",
            ));
        }
        if reply["code"] == "unexecuted" {
            return Err(if action == "attach" {
                issue(
                    StatusCode::CONFLICT,
                    "photo_limit",
                    "The entries were removed or already have the maximum number of photos.",
                )
            } else {
                issue(
                    StatusCode::CONFLICT,
                    "storage_full",
                    "Not enough storage for this photo.",
                )
            });
        }
        Ok(reply)
    }

    /// What a saved change shows.
    async fn view(&self, pool: &PgPool, user: &str) -> Web {
        let seen = self.find(pool, user).await;
        seen.map_err(|r| Contract::Web.repeat(r, Repeat::CheckFirst))
    }

    async fn find(&self, pool: &PgPool, user: &str) -> Web {
        match self {
            Self::Recipe(id) => {
                let recipe = direct::read(pool, user, *id).await.map_err(safe)?;
                if recipe["isOwner"] != true {
                    return Err(missing("Recipe not found"));
                }
                Ok(Json(json!({"recipe":recipe})).into_response())
            }
            Self::Food(key) => {
                let picture = day::views(pool, user, &[key])
                    .await
                    .map_err(db)?
                    .remove(key)
                    .ok_or_else(|| missing("Food not found"))?;
                Ok(Json(json!({"picture":picture})).into_response())
            }
            _ => Err(failed()),
        }
    }
}

pub(super) async fn ensure(
    reader: &PgPool,
    tx: &mut Tx,
    user: &str,
    key: &str,
    code: Option<&str>,
) -> Result<Option<Uuid>, Response> {
    let existing = day::views(reader, user, &[key]).await.map_err(db)?;
    let mut entry = None;
    let mut name = None;
    let mut looking = false;
    if !existing.contains_key(key) {
        let rows=sqlx::query_as::<_,(Uuid,String,Option<String>,Option<String>)>(
            "SELECT id,food_name,brand,food_key FROM nutrition_log_entries WHERE user_id=$1 AND deleted_at IS NULL
            AND (food_key=$2 OR food_key IS NULL) ORDER BY created_at DESC,id DESC LIMIT 500")
            .bind(user).bind(key).persistent(*PREPARE).fetch_all(reader).await.map_err(db)?;
        for (id, title, brand, stored) in rows {
            let n = day::names::view(&json!({"foodName":title,"brand":brand}));
            if stored.as_deref().unwrap_or(&n.key) == key {
                entry = Some(id);
                name = Some(n.name);
                looking = n.looking && !kamille_api::jobs::schedules::pictures_disabled();
                break;
            }
        }
        if entry.is_none() {
            return Err(missing("Food not found"));
        }
    } else if code.is_none() {
        return Ok(None);
    }
    sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT public.kamille_api_picture_choice($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(user)
    .bind(Uuid::new_v4())
    .bind(key)
    .bind(entry)
    .bind(name)
    .bind(looking)
    .bind(code)
    .persistent(*PREPARE)
    .fetch_one(&mut **tx)
    .await
    .map_err(db)
}

pub(super) fn require_product_pictures() -> Result<(), Response> {
    if kamille_api::jobs::schedules::pictures_disabled() {
        return Err(issue(
            StatusCode::SERVICE_UNAVAILABLE,
            "pictures_disabled",
            "Product pictures are turned off. You can still upload your own photo.",
        ));
    }
    Ok(())
}

async fn choose(
    State(reader): State<PgPool>,
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
    Input { fields, .. }: Input<false>,
) -> Web {
    let target = Target::from(&uri, &fields, Uuid::nil())?;
    let Target::Food(key) = &target else {
        return Err(bad());
    };
    let code = fields
        .get("code")
        .and_then(Value::as_str)
        .filter(|s| (4..=14).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()))
        .ok_or_else(bad)?;
    require_product_pictures()?;
    let mut tx = writer(pool)?.begin().await.map_err(db)?;
    let product = ensure(&reader, &mut tx, &user.id, key, Some(code))
        .await?
        .ok_or_else(failed)?;
    target
        .action(
            &mut tx,
            &user.id,
            "pick",
            json!({"now":timestamp(Utc::now()),"code":code,"pictureId":product}),
        )
        .await?;
    tx.commit().await.map_err(db)?;
    target.view(&reader, &user.id).await
}

async fn remove(
    State(reader): State<PgPool>,
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
    Query(params): Query<Vec<(String, String)>>,
) -> Web {
    let meal = uri.path().starts_with("/api/nutrition/photos/");
    let mut data = json!({"now":timestamp(Utc::now())});
    let target = if meal {
        let id = uri
            .path()
            .rsplit('/')
            .next()
            .and_then(parse_uuid)
            .ok_or_else(|| missing("Photo not found"))?;
        let entry = param(&params, "entryId")
            .map(|id| parse_uuid(id).ok_or_else(|| missing("Photo not found")))
            .transpose()?;
        data["entryId"] = json!(entry);
        Target::Meal(id)
    } else if uri.path().starts_with("/api/recipes/") {
        Target::from(&uri, &Fields::new(), Uuid::nil())?
    } else {
        let key = param(&params, "key")
            .filter(|k| !k.is_empty() && k.encode_utf16().count() <= 200)
            .ok_or_else(|| missing("Food not found"))?;
        Target::Food(key.into())
    };
    let mut tx = writer(pool)?.begin().await.map_err(db)?;
    if let Target::Food(key) = &target {
        ensure(&reader, &mut tx, &user.id, key, None).await?;
    }
    let reply = target.action(&mut tx, &user.id, "delete", data).await?;
    tx.commit().await.map_err(db)?;
    if meal {
        return Ok(Json(json!({"deleted":!reply["fileId"].is_null(),"remainingEntryIds":reply["remainingEntryIds"]})).into_response());
    }
    target.view(&reader, &user.id).await
}

async fn registry(
    conn: &mut PgConnection,
    user: &str,
    target: &Target,
    upload: Uuid,
    copy: Option<(Uuid, i32)>,
    claim: Option<&str>,
) -> Result<Value, Response> {
    let detail = sqlx::query_scalar::<_, Option<Value>>(
        "SELECT public.kamille_api_nutrition_image($1,$2,$3,$4,$5,$6,$7::text::timestamptz)",
    )
    .bind(user)
    .bind(Uuid::new_v4())
    .bind(target.kind())
    .bind(upload)
    .bind(copy.map(|v| v.0))
    .bind(copy.map(|v| v.1))
    .bind(claim)
    .persistent(*PREPARE)
    .fetch_one(conn)
    .await
    .map_err(db)?
    .ok_or_else(upload_missing)?;
    if detail["expired"] == true {
        return Err(issue(
            StatusCode::GONE,
            "expired",
            "This upload expired. Request another upload.",
        ));
    }
    Ok(detail)
}
async fn meal_ids(reader: &PgPool, user: &str, fields: &Fields) -> Result<Vec<Uuid>, Response> {
    let rows = fields
        .get("entryIds")
        .and_then(Value::as_array)
        .filter(|a| (1..=20).contains(&a.len()))
        .ok_or_else(bad)?;
    let mut ids = Vec::new();
    for value in rows {
        let id = value.as_str().and_then(parse_uuid).ok_or_else(bad)?;
        if !ids.contains(&id) {
            ids.push(id)
        }
    }
    let matches=sqlx::query_as::<_,(chrono::NaiveDate,i64)>(
        "SELECT e.local_date,(SELECT count(*) FROM nutrition_meal_photo_entries l WHERE l.entry_id=e.id)
         FROM nutrition_log_entries e WHERE e.user_id=$1 AND e.id=ANY($2) AND e.deleted_at IS NULL")
        .bind(user).bind(&ids).persistent(*PREPARE).fetch_all(reader).await.map_err(db)?;
    if matches.len() != ids.len() {
        return Err(issue(
            StatusCode::NOT_FOUND,
            "entry_not_found",
            "Entry not found. Use entry ids from log_food_entry, log_quick_add, or get_nutrition_day.",
        ));
    }
    if matches.iter().any(|(d, _)| *d != matches[0].0) {
        return Err(issue(
            StatusCode::BAD_REQUEST,
            "different_days",
            "All entries in one photo must be on the same day.",
        ));
    }
    if matches.iter().any(|(_, n)| *n >= 4) {
        return Err(issue(
            StatusCode::CONFLICT,
            "photo_limit",
            "An entry already has 4 photos. Remove one in Kamille first.",
        ));
    }
    Ok(ids)
}

async fn reserve(
    State(reader): State<PgPool>,
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    uri: Uri,
    Input { fields, .. }: Input<false>,
) -> Web {
    let upload = Uuid::new_v4();
    let target = Target::from(&uri, &fields, upload)?;
    let mime = mime(&fields)?;
    let size = integer(&fields, "sizeBytes", i32::MAX)
        .filter(|n| *n > 0)
        .ok_or_else(bad)?;
    if size > 10 * 1024 * 1024 {
        return Err(issue(
            if matches!(target, Target::Meal(_)) {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::PAYLOAD_TOO_LARGE
            },
            "too_large",
            "This photo is too large. Choose a smaller one.",
        ));
    }
    limit(target.kind(), &user.id, 30, 3600)?;
    let ids = if matches!(target, Target::Meal(_)) {
        meal_ids(&reader, &user.id, &fields).await?
    } else {
        vec![]
    };
    let now = Utc::now();
    let mut data = storage(now, mime, size)?;
    let mut tx = writer(pool)?.begin().await.map_err(db)?;
    if matches!(target, Target::Meal(_)) {
        let reply = sqlx::query_scalar::<_, Value>(
            "SELECT public.kamille_api_reserve_meal($1,$2,$3,$4,$5)",
        )
        .bind(&user.id)
        .bind(Uuid::new_v4())
        .bind(upload)
        .bind(ids)
        .bind(data)
        .persistent(*PREPARE)
        .fetch_one(&mut *tx)
        .await
        .map_err(db)?;
        if reply["code"] == "unexecuted" {
            return Err(issue(
                StatusCode::CONFLICT,
                "too_many_open_uploads",
                "Cannot reserve another photo. Finish open uploads or check your available storage.",
            ));
        }
        if reply["id"] != upload.to_string() {
            return Err(failed());
        }
    } else {
        if let Target::Food(key) = &target {
            ensure(&reader, &mut tx, &user.id, key, None).await?;
        }
        data["now"] = json!(timestamp(now));
        data["uploadId"] = json!(upload);
        target.action(&mut tx, &user.id, "reserve", data).await?;
    }
    let detail = registry(&mut tx, &user.id, &target, upload, None, None).await?;
    let key = detail["key"].as_str().ok_or_else(failed)?;
    let url =
        files::presign_put(key, mime, size as u64, 600).map_err(IntoResponse::into_response)?;
    tx.commit().await.map_err(db)?;
    Ok(Json(json!({"uploadId":upload,"putUrl":url,"headers":{"Content-Type":mime},"expiresAt":detail["expiresAt"]})).into_response())
}

async fn meal(
    State(reader): State<PgPool>,
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Web {
    let id = parse_uuid(&raw).ok_or_else(upload_missing)?;
    process(reader, pool, user, Target::Meal(id), id).await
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
    process(reader, pool, user, target, id).await
}

fn meal_response(detail: &Value, photo: &Value, replayed: bool) -> Web {
    if photo.is_null() {
        return Err(issue(
            StatusCode::GONE,
            "removed",
            "This photo has been removed.",
        ));
    }
    let entries = photo["entryIds"].as_array().ok_or_else(failed)?;
    let skipped: Vec<_> = detail["entryIds"]
        .as_array()
        .ok_or_else(failed)?
        .iter()
        .filter(|v| !entries.contains(v))
        .collect();
    Ok(Json(json!({"photo":photo,"skippedEntryIds":skipped,"replayed":replayed})).into_response())
}

async fn process(reader: PgPool, pool: Writer, user: User, target: Target, upload: Uuid) -> Web {
    process_for(reader, pool, user, target, upload, None).await
}

async fn process_for(
    reader: PgPool,
    pool: Writer,
    user: User,
    target: Target,
    upload: Uuid,
    app: Option<&app::Receipt>,
) -> Web {
    let State(writer) = writer(pool)?;
    let detail = {
        let mut conn = writer.acquire().await.map_err(db)?;
        registry(&mut conn, &user.id, &target, upload, None, None).await?
    };
    if detail["attached"] == true {
        return meal_response(&detail, &detail["photo"], true);
    }
    let key = detail["key"].as_str().ok_or_else(failed)?;
    if detail["bucket"] != setting("S3_BUCKET")? {
        return Err(unavailable());
    }
    let size = detail["sizeBytes"]
        .as_u64()
        .filter(|n| (1..=10485760).contains(n))
        .ok_or_else(bad)?;
    let mime = detail["contentType"].as_str().ok_or_else(failed)?;
    let (actual, content_type) = files::head(key)
        .await
        .map_err(IntoResponse::into_response)?
        .ok_or_else(|| {
            issue(
                StatusCode::CONFLICT,
                "not_uploaded",
                "Upload the file before attaching it.",
            )
        })?;
    if actual != size || content_type != mime {
        return Err(issue(
            StatusCode::BAD_REQUEST,
            "rejected",
            "The uploaded file did not match the expected size or type.",
        ));
    }
    let bytes = files::download(key, size as usize)
        .await
        .map_err(IntoResponse::into_response)?;
    if bytes.len() != size as usize
        || image::guess_format(&bytes)
            .ok()
            .is_none_or(|f| f.to_mime_type() != mime)
    {
        return Err(issue(
            StatusCode::BAD_REQUEST,
            "rejected",
            "The uploaded file did not match the expected image type.",
        ));
    }
    let (clean, width, height) = pictures::webp_with_size(bytes, 2048)
        .await
        .map_err(IntoResponse::into_response)?;
    let copy = Uuid::new_v4();
    let stage = Some((copy, clean.len() as i32));
    let staged = {
        let mut conn = writer.acquire().await.map_err(db)?;
        registry(&mut conn, &user.id, &target, upload, stage, None).await?
    };
    if staged["attached"] == true {
        return meal_response(&staged, &staged["photo"], true);
    }
    let destination = staged["key"].as_str().ok_or_else(failed)?;
    files::put(destination, "image/webp", clean.clone())
        .await
        .map_err(IntoResponse::into_response)?;
    let now = timestamp(Utc::now());
    let mut tx = writer.begin().await.map_err(db)?;
    if let Some(request) = app
        && let Some(receipt) = request.check(&mut tx, &user.id, false).await?
    {
        tx.commit().await.map_err(db)?;
        return Ok(Json(receipt).into_response());
    }
    if app.is_some()
        && let Target::Food(key) = &target
    {
        ensure(&reader, &mut tx, &user.id, key, None).await?;
    }
    let meal = matches!(target, Target::Meal(_));
    let mut data = json!({"now":now});
    if !meal {
        data["uploadId"] = json!(upload)
    }
    let claim = target
        .action(&mut tx, &user.id, "claim", data.clone())
        .await?;
    if claim["kind"] == "attached" {
        let existing = registry(&mut tx, &user.id, &target, upload, None, None).await?;
        return meal_response(&existing, &existing["photo"], true);
    }
    if claim["kind"] != "claimed" && claim["claimed"] != true {
        return Err(issue(
            StatusCode::CONFLICT,
            "in_progress",
            "This photo has already been claimed.",
        ));
    }
    let registered = registry(&mut tx, &user.id, &target, upload, stage, Some(&now)).await?;
    if registered["key"] != destination {
        return Err(failed());
    }
    if meal {
        data["originalId"] = detail["id"].clone()
    }
    data["copyId"] = json!(copy);
    data["width"] = json!(width);
    data["height"] = json!(height);
    let reply = target.action(&mut tx, &user.id, "attach", data).await?;
    let receipt = if let Some(request) = app {
        Some(
            request
                .check(&mut tx, &user.id, true)
                .await?
                .ok_or_else(failed)?,
        )
    } else {
        None
    };
    tx.commit().await.map_err(db)?;
    // The durable erasure also runs after the original PUT link expires.
    let _ = files::remove(key).await;
    uploads::variants(&writer, &user.id, copy, destination, &clean).await;
    if let Some(receipt) = receipt {
        return Ok(Json(receipt).into_response());
    }
    if meal {
        meal_response(
            &detail,
            &json!({"id":reply["photoId"],"entryIds":reply["entryIds"],"width":width,"height":height}),
            false,
        )
    } else {
        target.view(&reader, &user.id).await
    }
}

// Reuse reservation, quota, cleanup and final registration. The temporary
// upload is never made public or signed for the caller.
pub(in crate::public) async fn copy_recipe(
    reader: &PgPool,
    writer: &PgPool,
    user: &User,
    id: Uuid,
    key: &str,
) -> Web {
    let bytes = files::download(key, 10 * 1024 * 1024)
        .await
        .map_err(IntoResponse::into_response)?;
    attach_recipe(reader, writer, user, id, bytes).await
}
pub(in crate::public) async fn attach_recipe(
    reader: &PgPool,
    writer: &PgPool,
    user: &User,
    id: Uuid,
    bytes: Vec<u8>,
) -> Web {
    let target = Target::Recipe(id);
    let now = Utc::now();
    let upload = Uuid::new_v4();
    let mut data = storage(now, "image/webp", bytes.len() as i32)?;
    data["now"] = json!(timestamp(now));
    data["uploadId"] = json!(upload);
    let mut tx = writer.begin().await.map_err(db)?;
    target.action(&mut tx, &user.id, "reserve", data).await?;
    let detail = registry(&mut tx, &user.id, &target, upload, None, None).await?;
    tx.commit().await.map_err(db)?;
    files::put(
        detail["key"].as_str().ok_or_else(failed)?,
        "image/webp",
        bytes,
    )
    .await
    .map_err(IntoResponse::into_response)?;
    process(
        reader.clone(),
        Writer(Some(writer.clone())),
        user.clone(),
        target,
        upload,
    )
    .await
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

pub(in crate::public) async fn open(reader: &PgPool, writer: &Writer, user: &str) -> Web {
    let uploads=sqlx::query_as::<_,(Uuid,chrono::NaiveDateTime)>(
        "SELECT u.id,u.expires_at FROM nutrition_meal_photo_uploads u JOIN storage_files f ON f.id=u.file_id
         WHERE u.user_id=$1 AND u.status IN ('pending','processing') AND f.deleted_at IS NULL
           AND u.expires_at>clock_timestamp() AT TIME ZONE 'UTC' ORDER BY u.created_at,u.id LIMIT 10")
        .bind(user).persistent(*PREPARE).fetch_all(reader).await.map_err(|e|ApiError::mobile(e).into_response())?;
    let mut items = vec![];
    if !uploads.is_empty() {
        let mut db = writer
            .0
            .as_ref()
            .ok_or_else(|| super::super::Contract::App.error(StatusCode::SERVICE_UNAVAILABLE))?
            .acquire()
            .await
            .map_err(|e| ApiError::mobile(e).into_response())?;
        for (id, deadline) in uploads {
            let detail = match registry(&mut db, user, &Target::Meal(id), id, None, None).await {
                Ok(d) if d["attached"] != true => d,
                Ok(_) => continue,
                Err(e) if matches!(e.status(), StatusCode::NOT_FOUND | StatusCode::GONE) => {
                    continue;
                }
                Err(e) if contract::busy(&e).is_some() => return Err(e),
                Err(_) => {
                    return Err(super::super::Contract::App.error(StatusCode::SERVICE_UNAVAILABLE));
                }
            };
            items.push(
                ticket(id, &detail, Some(deadline)).map_err(|_| {
                    super::super::Contract::App.error(StatusCode::SERVICE_UNAVAILABLE)
                })?,
            );
        }
    }
    Ok(Json(json!({"items":items,"nextCursor":null})).into_response())
}

// Re-sign at the original reservation time, never at list or retry time.
fn ticket(
    id: Uuid,
    detail: &Value,
    deadline: Option<chrono::NaiveDateTime>,
) -> Result<Value, ApiError> {
    let fail = || ApiError::Mobile;
    let mime = detail["contentType"].as_str().ok_or_else(fail)?;
    let put = detail["expiresAt"]
        .as_str()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .ok_or_else(fail)?;
    if detail["bucket"] != env::var("S3_BUCKET").map_err(|_| fail())? {
        return Err(fail());
    }
    let at = u64::try_from(put.timestamp() - 600).map_err(|_| fail())?;
    let url = files::presign_put_at(
        detail["key"].as_str().ok_or_else(fail)?,
        mime,
        detail["sizeBytes"].as_u64().ok_or_else(fail)?,
        at,
        600,
    )?;
    let mut out = json!({"id":id,"putUrl":url,"headers":{"Content-Type":mime},"putExpiresAt":detail["expiresAt"]});
    if let Some(end) = deadline {
        out["attachBefore"] = json!(timestamp(end.and_utc()));
        out["entryIds"] = detail["entryIds"].clone();
    } else {
        out["useBefore"] = json!(timestamp(
            put.with_timezone(&Utc) + chrono::Duration::minutes(40)
        ));
    }
    Ok(out)
}

pub(in crate::public) fn app_reservation(
    user: &str,
    fields: &Fields,
    kind: &str,
) -> Result<Value, Response> {
    let invalid = || crate::public::input::invalid(true, "", "Invalid photo upload.");
    let mime = mime(fields).map_err(|_| invalid())?;
    let size = integer(fields, "sizeBytes", 10 * 1024 * 1024)
        .filter(|n| *n > 0)
        .ok_or_else(invalid)?;
    let mut data = storage(Utc::now(), mime, size)?;
    data["id"] = json!(Uuid::new_v4());
    if kind == "meal" {
        let rows = fields
            .get("entryIds")
            .and_then(Value::as_array)
            .filter(|a| (1..=20).contains(&a.len()))
            .ok_or_else(invalid)?;
        let mut ids = Vec::new();
        for row in rows {
            let id = row.as_str().and_then(parse_uuid).ok_or_else(invalid)?;
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        data["entryIds"] = json!(ids);
    }
    if kind == "recipe" {
        data["action"] = json!("reserve");
        data["now"] = json!(timestamp(Utc::now()));
        data["uploadId"] = data.as_object_mut().unwrap().remove("id").unwrap();
    }
    limit(kind, user, 30, 3600)?;
    Ok(data)
}

pub(in crate::public) async fn app_ticket(
    reader: &PgPool,
    pool: &PgPool,
    user: &str,
    id: Uuid,
    kind: &str,
) -> Web {
    let target = if kind == "meal" {
        Target::Meal(id)
    } else if kind == "recipe" {
        Target::Recipe(id)
    } else {
        Target::Food(String::new())
    };
    let mut conn = pool.acquire().await.map_err(db)?;
    let expired = || {
        (StatusCode::CONFLICT,Json(json!({"error":{"code":"upload_expired","message":"This upload has expired. Start a new one."}}))).into_response()
    };
    let detail = registry(&mut conn, user, &target, id, None, None)
        .await
        .map_err(|r| {
            if r.status() == StatusCode::GONE {
                expired()
            } else if contract::busy(&r).is_some() {
                r
            } else {
                crate::not_found("Upload not found.")
            }
        })?;
    if detail["attached"] == true {
        return Err(expired());
    }
    let deadline = if kind == "meal" {
        Some(
            sqlx::query_scalar::<_, chrono::NaiveDateTime>(
                "SELECT expires_at FROM nutrition_meal_photo_uploads WHERE user_id=$1 AND id=$2",
            )
            .bind(user)
            .bind(id)
            .persistent(*PREPARE)
            .fetch_one(reader)
            .await
            .map_err(db)?,
        )
    } else {
        None
    };
    Ok(Json(ticket(id, &detail, deadline).map_err(|e| e.into_response())?).into_response())
}
