//! A recipe link is a preview, never a write. Do not let a page supply
//! arbitrary browser content, redirects, credentials, or executable markup.
mod html;
mod parse;
use super::*;
use crate::{database::PREPARE, recipe_preview::tracking};
use base64::{Engine, engine::general_purpose::STANDARD};
use kamille_platform::{fetch, pictures};
use std::{
    collections::HashSet,
    sync::{LazyLock, Mutex},
};
use tokio::{sync::Semaphore, time::timeout};
use url::Url;

#[derive(Debug, Clone, Copy)]
enum Error {
    Invalid,
    Blocked,
    Unreachable,
    Refused,
    NotFound,
    Timeout,
    TooLarge,
    Unreadable,
    Slow,
    NoRecipe,
    Busy,
}
impl From<fetch::Error> for Error {
    fn from(error: fetch::Error) -> Self {
        match error {
            fetch::Error::Blocked => Self::Blocked,
            fetch::Error::Unreachable => Self::Unreachable,
            fetch::Error::Refused => Self::Refused,
            fetch::Error::NotFound => Self::NotFound,
            fetch::Error::Timeout => Self::Timeout,
            fetch::Error::TooLarge => Self::TooLarge,
            fetch::Error::Unreadable => Self::Unreadable,
        }
    }
}
impl Error {
    fn response<const APP: bool>(self, source: Option<&str>, duplicates: Vec<Value>) -> Response {
        let (status, code, message) = match self {
            Self::Invalid => (
                400,
                "invalid_url",
                "That isn't a web address. Paste the recipe's link, starting with https://",
            ),
            Self::Blocked => (
                400,
                "blocked",
                "Kamille can only open public web pages. Check the link.",
            ),
            Self::Unreachable => (
                502,
                "unreachable",
                "Kamille couldn't reach that site. Check the link, or try again later.",
            ),
            Self::Refused => (
                502,
                "refused",
                "The site didn't let Kamille read this page. Some sites only open in a browser.",
            ),
            Self::NotFound => (
                502,
                "not_found",
                "The site says this page doesn't exist. Check the link.",
            ),
            Self::Timeout => (504, "timeout", "The page took too long to load."),
            Self::TooLarge => (
                413,
                "too_large",
                "The page is too large for Kamille to read.",
            ),
            Self::Unreadable => (
                422,
                "not_html",
                "That link isn't a web page Kamille can read.",
            ),
            Self::Slow => (
                503,
                "too_slow",
                "This page took too long to read. Try again in a moment, or type the recipe in.",
            ),
            Self::NoRecipe => (
                422,
                "no_recipe",
                "Kamille couldn't find a recipe on this page.",
            ),
            Self::Busy => (
                429,
                "busy",
                "You've brought in a lot of recipes in a short time. Try again later.",
            ),
        };
        if APP {
            let details = json!({"reason":code,"alreadySaved":duplicates});
            let (status, error) = match code {
                "busy" => (
                    StatusCode::TOO_MANY_REQUESTS,
                    json!({"code":"rate_limited","message":message}),
                ),
                "unreachable" | "refused" | "timeout" | "too_slow" => (
                    StatusCode::SERVICE_UNAVAILABLE,
                    json!({"code":"unavailable","message":message,"details":details}),
                ),
                _ => (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    json!({"code":"invalid_request","message":"The request is not valid.","issues":[{"path":"url","message":message}],"details":details}),
                ),
            };
            return (status, Json(json!({"error":error}))).into_response();
        }
        (
            StatusCode::from_u16(status).unwrap(),
            Json(json!({"code":code,"error":message,"sourceUrl":source,"duplicates":duplicates})),
        )
            .into_response()
    }
}
pub(in crate::public) fn link(raw: &str) -> Option<Url> {
    if raw
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return None;
    }
    let mut url = if raw.contains("://") {
        Url::parse(raw)
    } else {
        Url::parse(&format!("https://{raw}"))
    }
    .ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || !url.host_str()?.contains('.')
    {
        return None;
    }
    url.set_fragment(None);
    if url.query_pairs().any(|(n, _)| tracking(&n)) {
        let keep = url
            .query_pairs()
            .filter(|(n, _)| !tracking(n))
            .map(|(n, v)| (n.into_owned(), v.into_owned()))
            .collect::<Vec<_>>();
        url.set_query(None);
        if !keep.is_empty() {
            url.query_pairs_mut().extend_pairs(keep);
        }
    }
    Some(url)
}
fn host(url: &Url) -> &str {
    let name = url.host_str().unwrap_or_default();
    name.strip_prefix("www.").unwrap_or(name)
}
fn key(url: &Url) -> String {
    let mut pairs = url
        .query_pairs()
        .filter(|(k, _)| !tracking(k))
        .collect::<Vec<_>>();
    pairs.sort_by(|a, b| a.0.cmp(&b.0));
    let mut key = host(url).to_owned();
    if let Some(port) = url.port() {
        key.push_str(&format!(":{port}"));
    }
    let path = url.path().trim_end_matches('/');
    key.push_str(if path.is_empty() { "/" } else { path });
    for (i, (name, val)) in pairs.into_iter().enumerate() {
        key.push(if i == 0 { '?' } else { '&' });
        key.push_str(&name);
        key.push('=');
        key.push_str(&val);
    }
    key
}
async fn duplicates(pool: &PgPool, user: &str, urls: &[&Url]) -> Result<Vec<Value>, Response> {
    let patterns: Vec<_> = urls
        .iter()
        .map(|u| format!("%{}%", host(u).replace(['%', '_', '\\'], "")))
        .collect();
    let keys = urls.iter().map(|u| key(u)).collect::<Vec<_>>();
    let rows=sqlx::query_as::<_,(Uuid,String,String)>(
       "SELECT id,name,source_url FROM public.recipes WHERE user_id=$1 AND source_url ILIKE ANY($2::text[]) ORDER BY updated_at DESC,id LIMIT 200"
    ).bind(user).bind(patterns).persistent(*PREPARE).fetch_all(pool).await.map_err(|e|safe(ApiError::database(e,"Failed to compare recipe links")))?;
    Ok(rows
        .into_iter()
        .filter(|(_, _, raw)| Url::parse(raw).is_ok_and(|u| keys.contains(&key(&u))))
        .take(5)
        .map(|(id, name, _)| json!({"id":id,"name":name}))
        .collect())
}
static PAGES: Semaphore = Semaphore::const_new(2);
static IMAGES: Semaphore = Semaphore::const_new(2);
static ACTIVE: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);
struct Turn(String);
impl Drop for Turn {
    fn drop(&mut self) {
        if let Ok(mut set) = ACTIVE.lock() {
            set.remove(&self.0);
        }
    }
}
async fn page(url: &Url, user: &str) -> Result<(Url, Value, bool), Error> {
    let permit = PAGES.try_acquire().map_err(|_| Error::Busy)?;
    if !ACTIVE
        .lock()
        .map_err(|_| Error::Busy)?
        .insert(user.to_owned())
    {
        return Err(Error::Busy);
    }
    let turn = Turn(user.to_owned());
    limits::limit("recipe_import", user, 30, 3600).map_err(|_| Error::Busy)?;
    let (page, bytes) = fetch::get(url.clone(), false).await?;
    let base = page.clone();
    let task = tokio::task::spawn_blocking(move || {
        // Keep both permits until parsing ends, even on a timeout.
        let _permit = permit;
        let _turn = turn;
        parse::read(&String::from_utf8_lossy(&bytes), &base)
    });
    let (recipe, cut) = timeout(parse::TIME, task)
        .await
        .map_err(|_| Error::Slow)?
        .map_err(|_| Error::Unreadable)??;
    Ok((page, recipe, cut))
}
async fn photo(image: Option<&str>) -> Option<Value> {
    let _slot = IMAGES.try_acquire().ok()?;
    let (_, bytes) = fetch::get(Url::parse(image?).ok()?, true).await.ok()?;
    let (webp, width, height) = pictures::webp_with_size(bytes, 2048).await.ok()?;
    Some(
        json!({"width":width,"height":height,"dataUrl":format!("data:image/webp;base64,{}",STANDARD.encode(webp))}),
    )
}
pub(super) async fn preview(
    State(reader): State<PgPool>,
    Extension(user): Extension<User>,
    Input { fields, .. }: Input<false>,
) -> Web {
    load::<false>(reader, user, fields).await
}
pub(in crate::public) async fn load<const APP: bool>(
    reader: PgPool,
    user: User,
    fields: Fields,
) -> Web {
    let raw = optional_text(&fields, "url", 2000)
        .filter(|s| !s.is_empty())
        .ok_or_else(bad)?;
    let source = link(raw).ok_or_else(|| Error::Invalid.response::<APP>(None, vec![]))?;
    let (target, recipe, cut) = match page(&source, &user.id).await {
        Ok(result) => result,
        Err(e) => {
            let found = duplicates(&reader, &user.id, &[&source]).await?;
            return Err(e.response::<APP>(Some(source.as_str()), found));
        }
    };
    let urls = [&source, &target];
    let (picture, found) = tokio::join!(
        photo(recipe["imageUrl"].as_str()),
        duplicates(&reader, &user.id, &urls)
    );
    if APP {
        let nutrients = (!recipe["siteNutrition"].is_null())
            .then(|| crate::nutrition_macros::nutrients(&recipe["siteNutrition"]));
        return Ok(Json(json!({"sourceUrl":source.as_str(),"name":recipe["name"],"description":recipe["description"],
            "prepMinutes":recipe["prepMinutes"],"cookMinutes":recipe["cookMinutes"],"servings":recipe["servings"],
            "servingsText":recipe["yieldText"],"nutrientsOnPage":nutrients,"ingredients":recipe["ingredients"],
            "steps":recipe["steps"],"photoDataUrl":picture.as_ref().map(|p|&p["dataUrl"]),"isCutShort":cut,"alreadySaved":found?})).into_response());
    }
    Ok(Json(json!({"import":{"sourceUrl":source.as_str(),"host":host(&source),"recipe":recipe,"isCutShort":cut,"photo":picture,"duplicates":found?}})).into_response())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cleaned_addresses() {
        assert!(link("javascript:alert(0)").is_none());
        assert!(link("https://test:pass@example.org/").is_none());
        let a = link("www.example.org/bread/?size=1&utm_campaign=foo&b=s#part").unwrap();
        assert_eq!(a.as_str(), "https://www.example.org/bread/?size=1&b=s");
        assert_eq!(
            key(&a),
            key(&link("http://example.org/bread?b=s&size=1").unwrap())
        );
    }
}
