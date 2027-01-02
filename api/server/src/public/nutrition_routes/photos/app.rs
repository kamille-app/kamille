use super::*;
use crate::public::{app_nutrition::diary, effects::AppInput};
use axum::body::to_bytes;

pub(in crate::public) struct Receipt {
    key: Uuid,
    hash: String,
    kind: &'static str,
    id: Uuid,
    upload: Option<Uuid>,
    food: Option<String>,
}
fn invalid_photo() -> Response {
    invalid(true, "", "Invalid picture request.")
}
fn miss(kind: &str) -> Response {
    crate::not_found(match kind {
        "recipe" => "Recipe not found.",
        "meal" => "Photo not found.",
        _ => "Entry not found.",
    })
}
impl Receipt {
    pub(super) async fn check(
        &self,
        db: &mut PgConnection,
        user: &str,
        finish: bool,
    ) -> Result<Option<Value>, Response> {
        sqlx::query_scalar::<_,Option<Value>>("SELECT public.kamille_api_app_picture($1,$2,$3,$4,$5,$6,$7,$8,$9)")
            .bind(user).bind(Uuid::new_v4()).bind(self.key).bind(&self.hash).bind(self.kind).bind(self.id)
            .bind(self.upload).bind(&self.food).bind(finish).persistent(*PREPARE).fetch_one(db).await
            .map_err(|e|match e.as_database_error().and_then(|d|d.code()).as_deref(){
                Some("K0002")=>(StatusCode::CONFLICT,Json(json!({"error":{"code":"idempotency_key_reused","message":"This Idempotency-Key belongs to another request."}}))).into_response(),
                Some("K0004")=>miss(self.kind),
                _=>ApiError::mobile(e).into_response()
            })
    }
    async fn answer(&self, reader: &PgPool, pool: &Writer, user: &str, receipt: Value) -> Web {
        let response = match self.kind {
            "remove" => StatusCode::NO_CONTENT.into_response(),
            "food" => diary::by_ids(reader, pool, user, &[self.id], false).await?,
            _ => {
                let result = &receipt["result"];
                let id = result["photoId"]
                    .as_str()
                    .and_then(parse_uuid)
                    .ok_or_else(failed)?;
                let (mut photo,file)=sqlx::query_as::<_,(Value,Uuid)>(
                    r#"SELECT jsonb_build_object('id',p.id,'width',p.width,'height',p.height,
                       'createdAt',to_char(p.created_at,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
                       'entryIds',jsonb_agg(e.id ORDER BY e.id)),p.file_id
                       FROM nutrition_meal_photos p JOIN nutrition_meal_photo_entries m ON m.photo_id=p.id
                       JOIN nutrition_log_entries e ON e.id=m.entry_id AND e.user_id=p.user_id AND e.deleted_at IS NULL
                       WHERE p.user_id=$1 AND p.id=$2 GROUP BY p.id,p.width,p.height,p.created_at,p.file_id"#)
                   .bind(user).bind(id).persistent(*PREPARE).fetch_optional(reader).await.map_err(|e|ApiError::mobile(e).into_response())?.ok_or_else(||miss("meal"))?;
                let (url, thumb) = diary::links(pool, user, file).await;
                photo["url"] = json!(url);
                photo["thumbnailUrl"] = json!(thumb);
                Json(json!({"photo":photo,"skippedEntryIds":result["skippedEntryIds"]}))
                    .into_response()
            }
        };
        Ok(repeated(response, &receipt))
    }
}
/// Say so when the same request was answered before.
pub(in crate::public) fn repeated(mut response: Response, receipt: &Value) -> Response {
    if response.status().is_success() && receipt["replayed"] == true {
        response.headers_mut().insert(
            "idempotency-replayed",
            axum::http::HeaderValue::from_static("true"),
        );
    }
    response
}

pub(in crate::public) async fn apply<const K: bool, const B: bool>(
    reader: PgPool,
    pool: Writer,
    user: User,
    action: &str,
    raw: &str,
    input: AppInput<K, B>,
) -> Web {
    let (request, receipt) = save(&reader, &pool, &user, action, raw, input).await?;
    request.answer(&reader, &pool, &user.id, receipt).await
}
/// Save it once. A recipe is then shown by whoever asked.
pub(in crate::public) async fn save<const K: bool, const B: bool>(
    reader: &PgPool,
    pool: &Writer,
    user: &User,
    action: &str,
    raw: &str,
    input: AppInput<K, B>,
) -> Result<(Receipt, Value), Response> {
    let writer = pool.0.as_ref().ok_or_else(unavailable)?;
    let (key, hash) = input.receipt.ok_or_else(invalid_photo)?;
    let kind = match action {
        "nutrition.putRecipePhoto" => "recipe",
        "nutrition.attachPhotoUpload" => "meal",
        "nutrition.deleteFoodPicture" => "remove",
        _ => "food",
    };
    let id = parse_uuid(raw).ok_or_else(|| miss(kind))?;
    let product = input.fields.get("productCode");
    let upload = match kind {
        "meal" => Some(id),
        "remove" => None,
        "food" if product.is_some() && !input.fields.contains_key("uploadId") => None,
        _ => Some(
            input
                .fields
                .get("uploadId")
                .and_then(Value::as_str)
                .and_then(parse_uuid)
                .ok_or_else(invalid_photo)?,
        ),
    };
    if kind == "food" && upload.is_some() && product.is_some() {
        return Err(invalid_photo());
    }
    let target = match kind {
        "recipe" => Target::Recipe(id),
        "meal" => Target::Meal(id),
        _ => {
            let row=sqlx::query_scalar::<_,Value>("SELECT jsonb_build_object('foodName',food_name,'brand',brand) FROM nutrition_log_entries WHERE user_id=$1 AND id=$2 AND deleted_at IS NULL")
              .bind(&user.id).bind(id).persistent(*PREPARE).fetch_optional(reader).await.map_err(db)?.ok_or_else(||miss(kind))?;
            Target::Food(food_names::view(&row).key)
        }
    };
    let food = if let Target::Food(k) = &target {
        Some(k.clone())
    } else {
        None
    };
    let request = Receipt {
        key,
        hash,
        kind,
        id,
        upload,
        food,
    };
    let mut tx = writer.begin().await.map_err(db)?;
    let receipt = if let Some(found) = request.check(&mut tx, &user.id, false).await? {
        tx.commit().await.map_err(db)?;
        found
    } else if let Some(upload) = upload {
        // Never hold a database connection while a browser upload is being verified.
        tx.rollback().await.map_err(db)?;
        let result = process_for(
            reader.clone(),
            pool.clone(),
            user.clone(),
            target,
            upload,
            Some(&request),
        )
        .await;
        match result {
            Ok(done) => {
                let response = done.answer()?;
                let bytes = to_bytes(response.into_body(), 16384)
                    .await
                    .map_err(|_| failed())?;
                let value: Value = serde_json::from_slice(&bytes).map_err(|_| failed())?;
                if value.get("result").is_some() {
                    value
                } else {
                    // A second meal attachment won the race during preparation.
                    request
                        .check(&mut *writer.acquire().await.map_err(db)?, &user.id, false)
                        .await?
                        .ok_or_else(failed)?
                }
            }
            Err(response) => {
                if let Some(found) = request
                    .check(&mut *writer.acquire().await.map_err(db)?, &user.id, false)
                    .await?
                {
                    found
                } else {
                    return Err(translate(response).await);
                }
            }
        }
    } else {
        let food = request.food.as_deref().ok_or_else(failed)?;
        let mut data = json!({"now":timestamp(Utc::now())});
        let op = if kind == "remove" {
            ensure(reader, &mut tx, &user.id, food, None).await?;
            "delete"
        } else {
            let code = product
                .and_then(Value::as_str)
                .filter(|v| (4..=14).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_digit()))
                .ok_or_else(invalid_photo)?;
            require_product_pictures()
                .map_err(|_| Contract::App.error(StatusCode::SERVICE_UNAVAILABLE))?;
            let product = ensure(reader, &mut tx, &user.id, food, Some(code))
                .await?
                .ok_or_else(invalid_photo)?;
            data["pictureId"] = json!(product);
            data["code"] = json!(code);
            "pick"
        };
        target.action(&mut tx, &user.id, op, data).await?;
        let done = request
            .check(&mut tx, &user.id, true)
            .await?
            .ok_or_else(failed)?;
        tx.commit().await.map_err(db)?;
        done
    };
    Ok((request, receipt))
}
async fn translate(response: Response) -> Response {
    if contract::busy(&response).is_some() {
        return response;
    }
    let status = response.status();
    if status == StatusCode::NOT_FOUND {
        return crate::not_found("Upload not found.");
    }
    if status == StatusCode::GONE {
        return (StatusCode::CONFLICT,Json(json!({"error":{"code":"upload_expired","message":"This upload has expired. Start a new one."}}))).into_response();
    }
    if status == StatusCode::CONFLICT
        && let Ok(bytes) = to_bytes(response.into_body(), 16384).await
        && let Ok(value) = serde_json::from_slice::<Value>(&bytes)
    {
        if value["error"].is_object() {
            return (status, Json(value)).into_response();
        }
        return (
            status,
            Json(json!({"error":{"code":value["code"],"message":value["error"]}})),
        )
            .into_response();
    }
    if status.is_client_error() {
        invalid_photo()
    } else {
        Contract::App.error(StatusCode::SERVICE_UNAVAILABLE)
    }
}

// A declined reservation hasn't saved an upload. Diagnose it only after the
// receipt lookup, so a retry is independent of subsequent entry edits.
pub(in crate::public) async fn declined(
    reader: &PgPool,
    user: &str,
    fields: &Fields,
    action: &str,
) -> Response {
    let conflict = |code: &str, message: &str| {
        (
            StatusCode::CONFLICT,
            Json(json!({"error":{"code":code,"message":message}})),
        )
            .into_response()
    };
    match action {
        "nutrition.removePhotoUpload" => {
            return conflict("in_progress", "The photo is being attached.");
        }
        "nutrition.postPhotoUpload" => {
            if let Err(err) = meal_ids(reader, user, fields).await {
                if contract::busy(&err).is_some() {
                    return err;
                }
                return match err.status() {
                    StatusCode::NOT_FOUND => crate::not_found("Entry not found."),
                    StatusCode::CONFLICT => {
                        conflict("photo_limit", "An entry already has 4 photos.")
                    }
                    StatusCode::BAD_REQUEST => crate::public::input::invalid(
                        true,
                        "entryIds",
                        "The entries must be on the same day.",
                    ),
                    _ => failed(),
                };
            }
            match sqlx::query_scalar::<_,bool>("SELECT count(*)>=10 FROM nutrition_meal_photo_uploads WHERE user_id=$1 AND status IN ('pending','processing') AND expires_at>clock_timestamp() AT TIME ZONE 'UTC'")
                .bind(user).persistent(*PREPARE).fetch_one(reader).await{
                Ok(true)=>return (StatusCode::TOO_MANY_REQUESTS,[("retry-after","60")],Json(json!({"error":{"code":"rate_limited","message":"Too many requests. Try again later."}}))).into_response(),
                Err(e)=>return ApiError::mobile(e).into_response(),
                Ok(false)=>{}
            }
        }
        "nutrition.postFoodPictureUpload" | "nutrition.postRecipePhotoUpload" => {}
        _ => return crate::public::input::invalid(true, "", "Invalid nutrition request."),
    }
    conflict("storage_full", "Not enough storage for this photo.")
}
