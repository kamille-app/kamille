pub(crate) mod worker;
use super::food_names::singular;
use super::*;
use food_names::normalize;
use regex::Regex;
use url::Url;

static IMAGES: LazyLock<Cache<Vec<Value>>> = LazyLock::new(Cache::new);
fn image(v: &Value) -> Option<&str> {
    let raw = text(v).filter(|s| s.len() <= 500)?;
    let url = Url::parse(raw).ok()?;
    (url.scheme() == "https"
        && url.host_str() == Some("images.openfoodfacts.org")
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none())
    .then_some(raw)
}
pub(super) fn product(row: &Value) -> Option<Value> {
    let code = text(&row["code"])
        .filter(|s| (4..=14).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()))?;
    let full = image(&row["image_front_url"])?;
    let thumb = image(&row["image_front_small_url"]).unwrap_or(full);
    let name = text(&row["product_name"])
        .or_else(|| text(&row["product_name_en"]))
        .unwrap_or("Product");
    let brands = text(&row["brands"]).unwrap_or_default();
    if name.len() > 800 || brands.len() > 1000 {
        return None;
    }
    let brands = brands
        .split(',')
        .map(js_trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    Some(
        json!({"name":name,"code":code,"brand":brands.first(),"brands":brands,"imageUrl":thumb,"productUrl":format!("https://world.openfoodfacts.org/product/{code}")}),
    )
}

fn words(raw: &str) -> Vec<String> {
    normalize(raw)
        .split_whitespace()
        .map(|s| {
            if s.bytes().all(|b| b.is_ascii_lowercase()) {
                singular(s)
            } else {
                s.to_owned()
            }
        })
        .collect()
}
fn likely(name: &str, p: &Value) -> bool {
    distance(name, p).is_some()
}
fn distance(name: &str, p: &Value) -> Option<usize> {
    const STOP: &str = "a an and by de del des di du et for from in la le of on the to with w";
    const FILLER: &str = "brand co company corp corporation food gmbh group holding inc international llc ltd signature the usa";
    const NEUTRAL: &str = "beverage bottle can carbonated drink edition energy fitness flavor flavored flavour flavoured fl juice multipack natural naturally oz pack pop protein shake soda sparkling style water";
    static SIZE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\d+(?:\.\d+)?(?:floz|oz|ml|cl|dl|l|g|kg|mg|lb|kcal)$").unwrap()
    });
    let contains = |list: &str, word: &str| list.split_whitespace().any(|s| s == word);
    let descriptive = |word: &str| {
        !contains(STOP, word)
            && !contains(NEUTRAL, word)
            && !word.bytes().all(|b| b.is_ascii_digit() || b == b'.')
    };
    let entry = words(name);
    let product = words(text(&p["name"]).unwrap_or_default());
    let mut named = HashSet::new();
    let mut all = HashSet::new();
    for b in p["brands"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(text)
    {
        let mut parts = words(b);
        parts.retain(|s| !contains(STOP, s) && !contains(FILLER, s));
        if parts.is_empty() {
            continue;
        }
        let joined = parts.concat();
        if entry.windows(parts.len()).any(|w| w == parts)
            || (joined.chars().count() >= 4
                && (1..=4).any(|i| entry.windows(i).any(|w| w.concat() == joined)))
        {
            named.insert(joined);
            named.extend(parts.iter().cloned());
        }
        all.extend(parts);
    }
    if named.is_empty() {
        return None;
    }
    let mut details = entry
        .iter()
        .filter(|w| descriptive(w) && !named.contains(*w))
        .peekable();
    let accepted = details.peek().is_some()
        && details.all(|w| all.contains(w) || product.contains(w))
        && product
            .iter()
            .all(|w| !descriptive(w) || all.contains(w) || SIZE.is_match(w) || entry.contains(w));
    accepted.then(|| {
        let product_only = product
            .iter()
            .filter(|w| !entry.contains(w) && !all.contains(*w))
            .count();
        let entry_only = entry
            .iter()
            .filter(|w| !product.contains(w) && !all.contains(*w) && !named.contains(*w))
            .count();
        product_only + entry_only
    })
}
pub(in crate::public) async fn search(
    State(reader): State<PgPool>,
    Extension(pool): Extension<Writer>,
    Extension(user): Extension<User>,
    Query(query): Query<Vec<(String, String)>>,
) -> Web {
    let key = param(&query, "key")
        .filter(|s| !s.is_empty() && s.encode_utf16().count() <= 200 && normalize(s) == *s)
        .ok_or_else(|| missing("Food not found"))?;
    let term = param(&query, "q")
        .unwrap_or_default()
        .replace('\0', "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if !(2..=100).contains(&term.encode_utf16().count()) {
        return Err(
            ApiError::Web(StatusCode::BAD_REQUEST, "Search with 2 to 100 characters")
                .into_response(),
        );
    }
    food_pictures::require_product_pictures()?;
    let State(writer) = writer(pool)?;
    let db = |e| safe(ApiError::database(e, "Failed to look up pictures"));
    let mut tx = writer.begin().await.map_err(db)?;
    food_pictures::ensure(&reader, &mut tx, &user.id, key, None).await?;
    tx.commit().await.map_err(db)?;
    let row = food_pictures::views(&reader, &user.id, &[key])
        .await
        .map_err(db)?
        .remove(key)
        .ok_or_else(|| missing("Food not found"))?;
    let name = text(&row["name"]).unwrap_or(&term);
    let cache_key = normalize(&term);
    let products = if let Some(cached) = IMAGES.get(&cache_key) {
        cached
    } else {
        limits::limit("picture_search", &user.id, 20, 600)?;
        limits::limit("picture_global", "all", 4, 60)?;
        let result = off_search(&term, true).await.ok_or_else(|| {
            ApiError::Web(
                StatusCode::SERVICE_UNAVAILABLE,
                "Open Food Facts isn't answering right now. Try again later.",
            )
            .into_response()
        })?;
        IMAGES.insert(cache_key, result.clone(), 300);
        result
    };
    let mut seen = HashSet::new();
    let mut candidates = vec![];
    for mut p in products {
        if seen.insert(p["code"].clone()) {
            p["likely"] = json!(likely(name, &p));
            p.as_object_mut().unwrap().remove("brands");
            candidates.push(p)
        }
    }
    candidates.sort_by_key(|p| p["likely"] != true);
    candidates.truncate(12);
    Ok(Json(json!({"candidates":candidates})).into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pictures_require_trusted_host_and_flavour() {
        let mut raw = json!({"code":"12345678","product_name":"Lemon Sparkling Drink","brands":"Aqua","image_front_url":"https://images.openfoodfacts.org.evil.test/bad"});
        assert!(product(&raw).is_none());
        raw["image_front_url"] = json!("https://images.openfoodfacts.org/ok.jpg");
        let p = product(&raw).unwrap();
        assert!(likely("Aqua lemon", &p));
        assert!(!likely("Aqua drink", &p));
        assert!(!likely("Aqua lime", &p));
    }
}
