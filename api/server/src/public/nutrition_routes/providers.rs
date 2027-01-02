//! Only immutable, normalized provider results are shared between requests.
//! Caller-owned rows, last logged servings and picture rankings remain private.
mod normalize;
pub(in crate::public) mod pictures;
use super::*;
use crate::{
    database::PREPARE,
    food_lookup::{web, written_forms},
    food_search::foods,
    pagination::param,
};
use axum::extract::Query;
use kamille_platform::outside;
use normalize::text;
pub(crate) use pictures::worker::run as food_picture_work;
use reqwest::{Client, RequestBuilder};
use std::{
    collections::{HashMap, HashSet},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

pub(super) fn routes() -> Router<PgPool> {
    Router::new()
        .route("/api/nutrition/foods/search", get(search))
        .route("/api/nutrition/foods/barcode/{code}", get(scan))
        .route("/api/nutrition/food-pictures/search", get(pictures::search))
}
fn off() -> &'static str {
    outside::service("https://world.openfoodfacts.org")
}
fn usda() -> &'static str {
    outside::service("https://api.nal.usda.gov/fdc/v1")
}
static CLIENT: LazyLock<Option<Client>> = LazyLock::new(|| {
    Client::builder()
        // A stand-in on this machine has no certificate.
        .https_only(!cfg!(feature = "queue-rehearsal"))
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(8))
        .user_agent("Kamille/1.0 (nutrition tracker)")
        .build()
        .ok()
});
fn api_key() -> String {
    std::env::var("USDA_FDC_API_KEY")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim().to_owned())
        .unwrap_or_else(|| "DEMO_KEY".into())
}
async fn fetch(request: RequestBuilder) -> Option<Value> {
    // Never propagate provider URLs, queries, keys or response content in errors.
    let mut response = request
        .header("Accept", "application/json")
        .send()
        .await
        .ok()?;
    if response.status() == StatusCode::NOT_FOUND {
        return Some(Value::Null);
    }
    if !response.status().is_success() {
        return None;
    }
    let mut buf = vec![];
    while let Some(chunk) = response.chunk().await.ok()? {
        if buf.len() + chunk.len() > 4 * 1024 * 1024 {
            return None;
        }
        buf.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&buf).ok()
}

fn barcode(code: &str) -> bool {
    (8..=14).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_digit())
}
async fn off_search(term: &str, images: bool) -> Option<Vec<Value>> {
    let (size, fields) = if images {
        (
            "20",
            "code,product_name,product_name_en,brands,image_front_small_url,image_front_url",
        )
    } else {
        (
            "10",
            "code,product_name,product_name_en,brands,nutriments,serving_size,serving_quantity,serving_quantity_unit",
        )
    };
    let body = fetch(
        CLIENT
            .as_ref()?
            .get(format!("{}/cgi/search.pl", off()))
            .query(&[
                ("search_terms", term),
                ("search_simple", "1"),
                ("action", "process"),
                ("json", "1"),
                ("page_size", size),
                ("fields", fields),
            ]),
    )
    .await?;
    let products = body["products"].as_array()?;
    Some(if images {
        products
            .iter()
            .take(20)
            .filter_map(pictures::product)
            .collect()
    } else {
        products
            .iter()
            .take(10)
            .filter_map(normalize::off)
            .collect()
    })
}
async fn usda_search(term: &str, scan: bool) -> Option<Vec<Value>> {
    let types = if scan {
        "Branded"
    } else {
        "Foundation,SR Legacy,Branded"
    };
    let body = fetch(
        CLIENT
            .as_ref()?
            .get(format!("{}/foods/search", usda()))
            .query(&[
                ("api_key", api_key().as_str()),
                ("query", term),
                ("pageSize", "10"),
                ("dataType", types),
            ]),
    )
    .await?;
    Some(
        body["foods"]
            .as_array()?
            .iter()
            .take(10)
            .filter_map(normalize::usda)
            .collect(),
    )
}
async fn off_by_code(code: &str) -> Option<Option<Value>> {
    let mut body = fetch(
        CLIENT
            .as_ref()?
            .get(format!("{}/api/v2/product/{code}.json", off())),
    )
    .await?;
    let Some(product) = body["product"].as_object_mut() else {
        return Some(None);
    };
    product.insert("code".into(), json!(code));
    Some(normalize::off(&body["product"]))
}
async fn usda_by_code(key: &str) -> Option<Value> {
    let body = fetch(
        CLIENT
            .as_ref()?
            .get(format!("{}/food/{key}", usda()))
            .query(&[("api_key", api_key())]),
    )
    .await?;
    normalize::usda(&body).filter(|food| food["externalId"] == key)
}

struct Cache<T>(Mutex<HashMap<String, (Instant, T)>>);
impl<T: Clone> Cache<T> {
    fn new() -> Self {
        Self(Mutex::default())
    }
    fn get(&self, key: &str) -> Option<T> {
        let cache = self.0.lock().ok()?;
        cache
            .get(key)
            .filter(|(expiry, _)| *expiry > Instant::now())
            .map(|(_, v)| v.clone())
    }
    fn insert(&self, key: String, value: T, max: usize) {
        let Ok(mut cache) = self.0.lock() else { return };
        if cache.len() >= max
            && let Some(old) = cache
                .iter()
                .min_by_key(|(_, entry)| entry.0)
                .map(|(k, _)| k.clone())
        {
            cache.remove(&old);
        }
        cache.insert(key, (Instant::now() + Duration::from_secs(600), value));
    }
}
type Answers = [Option<Vec<Value>>; 2];
static SEARCH: LazyLock<Cache<Answers>> = LazyLock::new(Cache::new);
fn merge(local: Vec<Value>, remote: Answers, skipped: bool) -> (Vec<Value>, Vec<Value>) {
    let sources = ["usda", "open_food_facts"]
        .into_iter()
        .zip(&remote)
        .map(|(name, answer)| {
            let status = if answer.is_some() {
                "answered"
            } else if skipped {
                "not_asked"
            } else {
                "no_answer"
            };
            json!({"source":name,"status":status})
        })
        .collect();
    let mut seen = HashSet::new();
    let mut found = vec![];
    for food in local
        .into_iter()
        .chain(remote.into_iter().flatten().flatten())
    {
        let mut keys = vec![];
        let source = text(&food["source"]).unwrap_or_default();
        if let Some(id) = text(&food["id"]) {
            keys.push(format!("id:{id}"));
        }
        if let Some(code) = text(&food["barcode"]) {
            keys.push(format!("barcode:{code}"));
        }
        if let Some(ext) = text(&food["externalId"]) {
            keys.push(format!("{source}:{ext}"));
        } else if food["barcode"].is_null()
            && let Some(name) = text(&food["name"])
        {
            keys.push(format!("{source}:{}", name.to_lowercase()));
        }
        if !keys.iter().any(|k| seen.contains(k)) {
            seen.extend(keys);
            found.push(food);
            if found.len() == 20 {
                break;
            }
        }
    }
    (found, sources)
}
pub(in crate::public) async fn find(
    reader: PgPool,
    user: User,
    term: &str,
) -> Result<(Vec<Value>, Vec<Value>), Response> {
    let response = foods(
        State(reader),
        Extension(user.clone()),
        Query(vec![("q".into(), term.to_owned())]),
    )
    .await
    .map_err(safe)?;
    let mut result = result(response, "Food not found").await?;
    let local = std::mem::take(result["local"].as_array_mut().ok_or_else(failed)?);
    let key = term
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let stored = SEARCH.get(&key);
    let had = stored.is_some();
    let mut answers = stored.unwrap_or_default();
    if answers.iter().all(Option::is_some) {
        return Ok(merge(local, answers, false));
    }
    if limits::limit("food_search", &user.id, 30, 60).is_err() {
        return Ok(merge(local, answers, !had));
    }
    let [usda, off] = &mut answers;
    tokio::join!(
        async {
            if usda.is_none() {
                *usda = usda_search(term, false).await;
            }
        },
        async {
            if off.is_none() {
                *off = off_search(term, false).await;
            }
        }
    );
    if answers.iter().flatten().any(|v| !v.is_empty())
        && (!had || answers.iter().all(Option::is_some))
    {
        SEARCH.insert(key, answers.clone(), 500);
    }
    Ok(merge(local, answers, false))
}
async fn search(
    State(reader): State<PgPool>,
    Extension(user): Extension<User>,
    Query(query): Query<Vec<(String, String)>>,
) -> Web {
    let term = param(&query, "q").unwrap_or_default().replace('\0', "");
    let (foods, sources) = find(reader, user, js_trim(&term)).await?;
    Ok(Json(json!({"foods":foods,"sources":sources})).into_response())
}

async fn remember(writer: &PgPool, user: &str, verified: &Value) -> Result<Uuid, Response> {
    sqlx::query_scalar::<_, Uuid>("SELECT public.kamille_api_provider_food($1,$2,$3)")
        .bind(user)
        .bind(Uuid::new_v4())
        .bind(verified)
        .persistent(*PREPARE)
        .fetch_one(writer)
        .await
        .map_err(|e| safe(ApiError::database(e, "Failed to save food")))
}
pub(in crate::public) async fn resolve(
    writer: &PgPool,
    user: &str,
    source: &str,
    key: &str,
) -> Result<Uuid, Response> {
    let verified = lookup(user, source, key).await?;
    remember(writer, user, &verified).await
}
pub(in crate::public) async fn lookup(
    user: &str,
    source: &str,
    key: &str,
) -> Result<Value, Response> {
    limits::limit("lookup_short", user, 30, 600)?;
    limits::limit("lookup_daily", user, 200, 86400)?;
    let verified = match source {
        "usda" if (1..=12).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_digit()) => {
            usda_by_code(key).await
        }
        "open_food_facts" if barcode(key) => off_by_code(key).await.flatten(),
        _ => None,
    }
    .ok_or_else(|| {
        ApiError::Web(
            StatusCode::BAD_GATEWAY,
            "We couldn't confirm that food with its source. Try again in a moment.",
        )
        .into_response()
    })?;
    Ok(verified)
}
pub(in crate::public) async fn scan_provider(
    writer: &PgPool,
    user: &str,
    code: &str,
) -> Result<Uuid, Response> {
    limits::limit("food_search", user, 30, 60)?;
    let off = off_by_code(code).await;
    let verified = match off {
        Some(Some(f)) => f,
        _ => {
            let forms = written_forms(code);
            let found = usda_search(code, true).await;
            let unavailable = off.is_none() || found.is_none();
            found.into_iter().flatten().find(|f|text(&f["barcode"]).is_some_and(|s|forms.iter().any(|form|form==s))).ok_or_else(||if unavailable{
                ApiError::Web(StatusCode::SERVICE_UNAVAILABLE,"Couldn't look up that barcode: the food database didn't answer. Try again in a moment.").into_response()
            }else{missing("No food found for that barcode")})?
        }
    };
    remember(writer, user, &verified).await
}
async fn scan(
    State(reader): State<PgPool>,
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    Path(raw): Path<String>,
) -> Web {
    let code: String = raw.chars().filter(char::is_ascii_digit).collect();
    let stored = web(
        State(reader.clone()),
        Extension(user.clone()),
        Path(code.clone()),
    )
    .await
    .map_err(safe)?;
    if stored.status() != StatusCode::NO_CONTENT {
        return Ok(stored);
    }
    let State(writer) = writer(pool)?;
    let id = scan_provider(&writer, &user.id, &code).await?;
    // A catalog row may already exist under the same external ID with
    // an older barcode. Resolve the ID the writer actually returned.

    let food=sqlx::query_as::<_,crate::nutrition::Food>(&format!(
      "SELECT {} FROM nutrition_foods f LEFT JOIN LATERAL (
        SELECT log.serving_label, log.serving_quantity, log.gram_weight, log.volume_ml
          FROM nutrition_log_entries log WHERE log.user_id=$1 AND log.food_id=f.id AND log.deleted_at IS NULL
          ORDER BY log.created_at DESC,log.id DESC LIMIT 1
       ) e ON true WHERE f.id=$2 AND f.user_id IS NULL AND f.deleted_at IS NULL",crate::nutrition::FOOD_COLUMNS))
       .bind(&user.id).bind(id).persistent(*PREPARE).fetch_optional(&reader).await
       .map_err(|e|safe(ApiError::database(e,"Failed to look up barcode")))?
       .ok_or_else(||missing("No food found for that barcode"))?;
    Ok(Json(json!({"food":food})).into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A build without the feature sends nothing unencrypted. A refused connection is another error.
    #[cfg(not(feature = "queue-rehearsal"))]
    #[tokio::test]
    async fn only_an_encrypted_address_is_asked() {
        let client = CLIENT.as_ref().unwrap();
        let error = client.get("http://127.0.0.1:1/").send().await.unwrap_err();
        assert!(error.is_builder(), "{error:?}");
    }
    #[test]
    fn caller_food_wins_and_unanswered_sources_are_visible() {
        let local =
            json!({"id":"self","source":"custom","barcode":"12345678","name":"Personal entry"});
        let external = json!({"id":null,"source":"usda","externalId":"23","barcode":"12345678","name":"Shared"});
        let (found, sources) = merge(vec![local.clone()], [Some(vec![external]), None], false);
        assert_eq!(found, [local]);
        assert_eq!(sources[0]["status"], "answered");
        assert_eq!(sources[1]["status"], "no_answer");
    }
}
