mod recipes;
mod writes;
use super::*;
use crate::{
    ApiError, User,
    database::PREPARE,
    public::{contract, nutrition_routes as routes, streak},
};
use axum::body::Body;
use chrono::NaiveDate;
use tower::ServiceExt;
use uuid::Uuid;

type Result<T> = std::result::Result<T, Value>;
pub(super) fn handles(name: &str) -> bool {
    recipes::handles(name)
        || writes::operation(name).is_some()
        || matches!(
            name,
            "get_nutrition_day"
                | "get_nutrition_summary"
                | "get_nutrition_expenditure"
                | "search_foods"
                | "request_food_photo_upload"
                | "attach_food_photo"
        )
}
fn unavailable() -> Value {
    refused("Could not process this nutrition request. Check the date and fields.")
}
/// For a step before anything is saved, and for a photo: it is attached only
/// once, and another reservation for one does no harm. What is read after a
/// change is saved never fails the tool, see `seen`.
fn lost(e: sqlx::Error) -> Value {
    match state(&e).as_deref() {
        Some(BUSY) => Repeat::Safe.tool(),
        _ => unavailable(),
    }
}
/// The same for a step that the routes share.
fn unread(e: impl IntoResponse, otherwise: fn() -> Value) -> Value {
    match contract::busy(&e.into_response()) {
        Some(_) => Repeat::Safe.tool(),
        None => otherwise(),
    }
}
/// What was read to show beside a change that is saved. The assistant would
/// repeat a change that is answered with an error, so a failure is only left out.
fn seen(read: Result<Value>) -> Option<Value> {
    if read.is_err() {
        tracing::warn!("a saved change could not be read again");
    }
    read.ok()
}
fn id(v: &Value) -> Result<Uuid> {
    v.as_str()
        .and_then(crate::parse_uuid)
        .ok_or_else(unavailable)
}
struct Food<'a> {
    reader: &'a PgPool,
    db: &'a PgPool,
    user: &'a str,
    hash: &'a str,
}
impl Food<'_> {
    // Only internal routes composed below from validated IDs, dates and
    // encoded query pairs. Never forward MCP headers or arbitrary paths.
    async fn call(&self, method: Method, path: &str, body: &Value) -> Result<Value> {
        let req = Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json")
            .body(if body.is_null() {
                Body::empty()
            } else {
                Body::from(body.to_string())
            })
            .map_err(|_| unavailable())?;
        let api = routes::routes()
            .layer(Extension(User {
                id: self.user.to_owned(),
            }))
            .layer(Extension(Writer(Some(self.db.clone()))))
            .with_state(self.reader.clone());
        let res = api.oneshot(req).await.unwrap();
        if contract::busy(&res).is_some() {
            return Err(Repeat::Safe.tool());
        }
        if !res.status().is_success() {
            return Err(refused(match res.status().as_u16() {
                404 => "Item not found.",
                409 => "The request conflicts with a previous change. Refresh and try again.",
                429 => "Too many requests. Wait before trying again.",
                _ => "Could not complete this nutrition request.",
            }));
        }
        let bytes = to_bytes(res.into_body(), 12 * 1024 * 1024)
            .await
            .map_err(|_| unavailable())?;
        serde_json::from_slice(&bytes).map_err(|_| unavailable())
    }
    async fn date(&self, d: &Value) -> Result<NaiveDate> {
        if let Some(raw) = d["localDate"].as_str() {
            raw.parse::<NaiveDate>()
                .ok()
                .filter(|v| v.to_string() == raw && raw >= "0001-01-01")
                .ok_or_else(unavailable)
        } else {
            streak::account_day(self.reader, self.user)
                .await
                .map_err(|e| unread(e, unavailable))
        }
    }
    async fn day(&self, d: &Value) -> Result<Value> {
        let date = self.date(d).await?;
        let mut day = crate::nutrition_day::web_day(self.reader, self.user, date)
            .await
            .map_err(|e| unread(e, unavailable))?;
        let photos = routes::day::photos(self.reader, self.user, date)
            .await
            .map_err(|e| unread(ApiError::mobile(e), unavailable))?;
        let mut linked: HashMap<Value, Vec<Value>> = HashMap::new();
        for p in &photos {
            for key in p["entryIds"].as_array().ok_or_else(unavailable)? {
                linked.entry(key.clone()).or_default().push(p["id"].clone());
            }
        }
        for entry in day["entries"].as_array_mut().ok_or_else(unavailable)? {
            entry["photoIds"] = json!(linked.remove(&entry["id"]).unwrap_or_default());
        }
        day["photos"] = Value::Array(
            photos
                .iter()
                .map(|p| json!({"id":p["id"],"entryIds":p["entryIds"]}))
                .collect(),
        );
        Ok(json!({"day":day}))
    }
    async fn search(&self, d: &Value) -> Result<Value> {
        let term = d["query"].as_str().unwrap_or_default().trim();
        if !(2..=80).contains(&term.encode_utf16().count()) {
            return Err(unavailable());
        }
        if (8..=14).contains(&term.len()) && term.bytes().all(|b| b.is_ascii_digit()) {
            let found = self
                .call(
                    Method::GET,
                    &format!("/api/nutrition/foods/barcode/{term}"),
                    &Value::Null,
                )
                .await?;
            return Ok(json!({"foods":[found["food"]]}));
        }
        let (foods, sources) = routes::providers::find(
            self.reader.clone(),
            User {
                id: self.user.into(),
            },
            term,
        )
        .await
        .map_err(|e| unread(e, unavailable))?;
        Ok(json!({"foods":foods,"sources":sources}))
    }
    async fn reserve(&self, d: &Value) -> Result<Value> {
        let ids = d["entryIds"]
            .as_array()
            .ok_or_else(unavailable)?
            .iter()
            .map(id)
            .collect::<Result<Vec<_>>>()?;
        let entries = sqlx::query_as::<_, (Uuid, NaiveDate, String)>(
            "SELECT id,local_date,food_name FROM nutrition_log_entries WHERE user_id=$1
             AND id=ANY($2) AND deleted_at IS NULL ORDER BY array_position($2,id)",
        )
        .bind(self.user)
        .bind(&ids)
        .persistent(*PREPARE)
        .fetch_all(self.reader)
        .await
        .map_err(lost)?;
        let date = entries.first().ok_or_else(unavailable)?.1;
        if entries.len() != ids.len() || entries.iter().any(|row| row.1 != date) {
            return Err(refused("Select distinct entries from one day."));
        }
        let ticket = self
            .call(Method::POST, "/api/nutrition/photos/uploads", d)
            .await?;
        let expiry = sqlx::query_scalar::<_, chrono::NaiveDateTime>(
            "SELECT expires_at FROM nutrition_meal_photo_uploads WHERE user_id=$1 AND id=$2",
        )
        .bind(self.user)
        .bind(id(&ticket["uploadId"])?)
        .persistent(*PREPARE)
        .fetch_one(self.reader)
        .await
        .map_err(lost)?;
        let url = ticket["putUrl"].as_str().ok_or_else(unavailable)?;
        let mime = ticket["headers"]["Content-Type"]
            .as_str()
            .ok_or_else(unavailable)?;
        let quote = |s: &str| format!("'{}'", s.replace('\'', "'\"'\"'"));
        let curl = format!(
            "curl --fail-with-body -sS -X PUT -H {} -T '/path/to/meal.jpg' {}",
            quote(&format!("Content-Type: {mime}")),
            quote(url)
        );
        let keys = ids
            .iter()
            .map(Uuid::to_string)
            .collect::<Vec<_>>()
            .join("%2C");
        let entries: Vec<_> = entries
            .iter()
            .map(|(id, _, name)| json!({"id":id,"foodName":name}))
            .collect();
        Ok(
            json!({"uploadId":ticket["uploadId"],"upload":{"method":"PUT","url":url,
          "headers":{"Content-Type":mime,"Content-Length":d["sizeBytes"].to_string()}},"curl":curl,
          "expiresAt":ticket["expiresAt"],"attachBy":expiry.and_utc().to_rfc3339_opts(chrono::SecondsFormat::Millis,true),
          "localDate":date,"entries":entries,"addPhotoUrl":format!("{}/dashboard/health?tab=food&date={date}&photo={keys}",kamille_api::origin::public())}),
        )
    }
}

pub(super) async fn run(
    reader: &PgPool,
    db: &PgPool,
    user: &str,
    hash: &str,
    name: &str,
    d: Value,
) -> Result<Value> {
    let ctx = Food {
        reader,
        db,
        user,
        hash,
    };
    if recipes::handles(name) {
        return ctx.recipe(name, d).await;
    }
    if let Some(op) = writes::operation(name) {
        return ctx.write(op, d).await;
    }
    let (msg, data) = match name {
        "get_nutrition_day" => ("Nutrition day.", ctx.day(&d).await?),
        "get_nutrition_expenditure" | "get_nutrition_summary" => {
            let date = ctx.date(&d).await?;
            let summary = ctx
                .call(
                    Method::GET,
                    &format!("/api/nutrition/strategy?today={date}&range=30d"),
                    &Value::Null,
                )
                .await?;
            let msg = if summary["expenditure"].is_null() {
                "Nutrition is not set up yet."
            } else {
                "Nutrition strategy."
            };
            (
                msg,
                if name == "get_nutrition_summary" {
                    json!({"summary":summary})
                } else {
                    json!({"expenditure":summary["expenditure"],"weightUnit":summary["weightUnit"]})
                },
            )
        }
        "search_foods" => ("Food matches.", ctx.search(&d).await?),
        "request_food_photo_upload" => (
            "Use the supplied photo only. Replace the sample path in curl, then call attach_food_photo with uploadId. If upload is unavailable, share addPhotoUrl instead.",
            ctx.reserve(&d).await?,
        ),
        "attach_food_photo" => {
            let upload = id(&d["uploadId"])?;
            (
                "Meal photo attached.",
                ctx.call(
                    Method::POST,
                    &format!("/api/nutrition/photos/uploads/{upload}/attach"),
                    &json!({}),
                )
                .await?,
            )
        }
        _ => return Err(unavailable()),
    };
    Ok(tool(msg.to_owned(), &data))
}
