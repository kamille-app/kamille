//! The storage of files: signed addresses for a browser, and what the server itself reads
//! and writes there. Resolve authorization before signing, including for anonymous
//! public files.
use crate::{
    cover_store::Covers,
    database::{self, scalar},
    fetch, pictures,
};
use aws_credential_types::Credentials;
use aws_sigv4::{
    http_request::{
        PercentEncodingMode, SignableBody, SignableRequest, SignatureLocation, SigningInstructions,
        SigningParams, SigningSettings, UriPathNormalizationMode, sign,
    },
    sign::v4,
};
use kamille_shared::ids::parse_uuid;
use reqwest::{Method, StatusCode, header};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    collections::HashMap,
    env,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use url::Url;
use uuid::Uuid;

#[derive(Debug)]
pub enum Error {
    /// The storage did not answer, or this server has none.
    Unavailable,
    Missing,
    /// Larger than what was asked for.
    TooLarge,
    Database(database::Error),
}

struct Storage {
    endpoint: Url,
    bucket: String,
    region: String,
    credentials: Credentials,
}

fn append(mut url: Url, key: &str) -> Option<Url> {
    // Only the loopback development configuration may sign local MinIO URLs.
    let local = cfg!(debug_assertions)
        && url.scheme() == "http"
        && url.host_str() == Some("127.0.0.1")
        && url.port().is_some()
        && env::var("KAMILLE_LOCAL_HTTP").as_deref() == Ok("1");
    // The Compose network has a private MinIO endpoint. Browser URLs
    // instead use the configured app origin and the same bucket and key.
    let compose = env::var("KAMILLE_STORAGE_PROXY").as_deref() == Ok("1")
        && (url.origin().ascii_serialization() == "http://storage:9000"
            || url.origin().ascii_serialization() == crate::origin::public());
    if (!local && !compose && url.scheme() != "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || key.split('/').any(|part| matches!(part, "" | "." | ".."))
        || key.contains(['\\', '\r', '\n', '\0'])
    {
        return None;
    }
    url.path_segments_mut()
        .ok()?
        .pop_if_empty()
        .extend(key.split('/'));
    Some(url)
}

/// As the signature counts it, where a form writes a space, `*` and `~` in another way.
fn percent_encoded(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
        .replace('*', "%2A")
        .replace("%7E", "~")
}

impl Storage {
    fn load() -> Option<Self> {
        let var = |name| env::var(name).ok().filter(|v| !v.is_empty());
        Some(Self {
            endpoint: Url::parse(&var("S3_ENDPOINT")?).ok()?,
            region: var("S3_REGION")?,
            bucket: var("S3_BUCKET")?,
            credentials: Credentials::new(
                var("S3_ACCESS_KEY_ID")?,
                var("S3_SECRET_ACCESS_KEY")?,
                None,
                None,
                "environment",
            ),
        })
    }
    fn for_browser() -> Option<Self> {
        let mut config = Self::load()?;
        if env::var("KAMILLE_STORAGE_PROXY").as_deref() == Ok("1") {
            if config.bucket != "kamille-uploads"
                || config.endpoint.as_str() != "http://storage:9000/"
            {
                return None;
            }
            config.endpoint = Url::parse(crate::origin::public()).ok()?;
        }
        Some(config)
    }

    fn get(&self, key: &str, mime: &str, at: u64, ttl: u64) -> Option<String> {
        self.sign("GET", key, Some(mime), None, at, ttl)
    }

    fn sign(
        &self,
        method: &str,
        key: &str,
        mime: Option<&str>,
        length: Option<u64>,
        at: u64,
        ttl: u64,
    ) -> Option<String> {
        let (mut url, signed) = self.signed(method, key, mime, length, at, ttl)?;
        let (_, signature) = signed.into_parts();
        let mut query = url
            .query()
            .map_or(String::new(), |query| format!("{query}&"));
        for (name, value) in &signature {
            query.extend([name, "=", &percent_encoded(value), "&"]);
        }
        query.pop();
        url.set_query(Some(&query));
        Some(url.into())
    }

    /// The address without the signature, and the signature.
    fn signed(
        &self,
        method: &str,
        key: &str,
        mime: Option<&str>,
        length: Option<u64>,
        at: u64,
        ttl: u64,
    ) -> Option<(Url, SigningInstructions)> {
        let mut url = append(append(self.endpoint.clone(), &self.bucket)?, key)?;
        let mut headers = Vec::new();
        let size = length.map(|v| v.to_string());
        match method {
            "GET" => {
                if let Some(mime) = mime {
                    url.query_pairs_mut()
                        .append_pair("response-content-type", mime);
                }
            }
            "PUT" => {
                let mime = mime?;
                header::HeaderValue::from_str(mime).ok()?;
                headers.push(("content-type", mime));
                headers.push(("content-length", size.as_deref()?));
            }
            "HEAD" | "DELETE" => (),
            _ => return None,
        }
        let identity = self.credentials.clone().into();
        let mut settings = SigningSettings::default();
        settings.signature_location = SignatureLocation::QueryParams;
        settings.percent_encoding_mode = PercentEncodingMode::Single;
        settings.uri_path_normalization_mode = UriPathNormalizationMode::Disabled;
        settings.expires_in = Some(Duration::from_secs(ttl));
        let params: SigningParams = v4::SigningParams::builder()
            .identity(&identity)
            .name("s3")
            .region(&self.region)
            .time(UNIX_EPOCH + Duration::from_secs(at))
            .settings(settings)
            .build()
            .ok()?
            .into();
        let req = SignableRequest::new(
            method,
            url.as_str(),
            headers.into_iter(),
            SignableBody::UnsignedPayload,
        )
        .ok()?;
        let signed = sign(req, &params).ok()?.into_parts().0;
        Some((url, signed))
    }
}

fn now() -> Result<u64, Error> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|v| v.as_secs())
        .map_err(|_| Error::Unavailable)
}

pub fn presign_put(key: &str, mime: &str, length: u64, ttl: u64) -> Result<String, Error> {
    presign_put_at(key, mime, length, now()?, ttl)
}
pub fn presign_put_at(
    key: &str,
    mime: &str,
    length: u64,
    at: u64,
    ttl: u64,
) -> Result<String, Error> {
    if length == 0 || !(1..=600).contains(&ttl) {
        return Err(Error::Unavailable);
    }
    Storage::for_browser()
        .ok_or(Error::Unavailable)?
        .sign("PUT", key, Some(mime), Some(length), at, ttl)
        .ok_or(Error::Unavailable)
}

/// Where a rehearsal keeps the files of `https://storage.invalid`.
#[cfg(feature = "queue-rehearsal")]
pub static FIXTURE: std::sync::OnceLock<std::net::SocketAddr> = std::sync::OnceLock::new();
#[cfg(feature = "queue-rehearsal")]
pub fn fixture_url(url: String) -> String {
    if let Some(address) = FIXTURE.get() {
        assert!(address.ip().is_loopback());
        let path = url.strip_prefix("https://storage.invalid/").unwrap();
        return format!("http://{address}/{path}");
    }
    url
}

async fn object(method: Method, key: &str) -> Result<reqwest::Response, Error> {
    let url = Storage::load()
        .ok_or(Error::Unavailable)?
        .sign(method.as_str(), key, None, None, now()?, 120)
        .ok_or(Error::Unavailable)?;
    #[cfg(feature = "queue-rehearsal")]
    let url = fixture_url(url);
    let response = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| Error::Unavailable)?
        .request(method, url)
        .send()
        .await
        .map_err(|_| Error::Unavailable)?;
    if !response.status().is_success() && response.status() != StatusCode::NOT_FOUND {
        return Err(Error::Unavailable);
    }
    Ok(response)
}

pub async fn head(key: &str) -> Result<Option<(u64, String)>, Error> {
    let r = object(Method::HEAD, key).await?;
    if r.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let value = |name| {
        r.headers()
            .get(name)
            .and_then(|h| h.to_str().ok())
            .ok_or(Error::Unavailable)
    };
    Ok(Some((
        value(header::CONTENT_LENGTH)?
            .parse()
            .map_err(|_| Error::Unavailable)?,
        value(header::CONTENT_TYPE)?.to_ascii_lowercase(),
    )))
}

pub async fn remove(key: &str) -> Result<(), Error> {
    object(Method::DELETE, key).await.map(|_| ())
}

/// The address of a file for a browser, and how long it may keep the answer. Whoever has
/// the address can open the file, so there is no `Debug` that could bring it into a log.
pub struct Link {
    pub url: String,
    pub public: bool,
    pub seconds: u64,
}

/// Where `viewer` finds a file that they may see. `short` is for a private file of
/// somebody else, such as the photo of a shared recipe: callers check that they share it
/// before they ask in the name of its owner.
pub async fn link(
    writer: Option<&PgPool>,
    viewer: Option<&str>,
    id: Uuid,
    variant: Option<&str>,
    short: bool,
) -> Result<Link, Error> {
    let found: Option<Value> = scalar("SELECT public.kamille_api_view_file($1,$2,$3)")
        .bind(viewer)
        .bind(id)
        .bind(variant.filter(|s| matches!(*s, "small" | "medium")))
        .fetch_one(writer.ok_or(Error::Unavailable)?)
        .await
        .map_err(|e| Error::Database(e.into()))?;
    let data = found.ok_or(Error::Missing)?;
    let key = data["key"].as_str().ok_or(Error::Missing)?;
    let mime = data["type"].as_str().ok_or(Error::Missing)?;
    let public = data["public"] == true;
    let shared = public && data["shared"] == true;
    let picture = public && !shared;
    let now = now()?;
    let daily_age = (86399 - now % 86400).max(60);
    if shared
        && let Some(url) = env::var("S3_PUBLIC_BASE_URL")
            .ok()
            .and_then(|s| Url::parse(&s).ok())
            .and_then(|u| append(u, key))
    {
        return Ok(Link {
            url: url.into(),
            public: true,
            seconds: daily_age,
        });
    }
    let (step, ttl, age) = if short && !public {
        (60, 120, 60)
    } else if picture && data["owner"] != true {
        (600, 1200, 300)
    } else {
        (
            86400,
            345600,
            if picture || data["profile"] == true {
                300
            } else {
                daily_age
            },
        )
    };
    let url = Storage::for_browser()
        .and_then(|s| s.get(key, mime, now - now % step, ttl))
        .ok_or(Error::Unavailable)?;
    Ok(Link {
        url,
        public: shared,
        seconds: age.min(ttl - now % step - 31),
    })
}

/// The address of a file that the account may see. Without one a page shows nothing.
pub async fn loadable(
    writer: Option<&PgPool>,
    user: &str,
    id: Option<Uuid>,
    variant: Option<&str>,
) -> Option<String> {
    shown(link(writer, Some(user), id?, variant, false).await)
}

/// Only the address, for a page that shows nothing without one. Nobody is told then why
/// there is none, so a database that failed is logged here.
pub fn shown(link: Result<Link, Error>) -> Option<String> {
    if let Err(Error::Database(database::Error::Database(error))) = &link {
        database::log(error);
    }
    link.ok().map(|link| link.url)
}

/// The cover of a book, `item["coverUrl"]`, if it is a file here. Resolve only registry
/// paths generated from the shelf query. Keep the stable picture ID on the item even if
/// storage or access checks refuse a URL.
pub async fn book_cover(writer: Option<&PgPool>, user: &str, item: &mut Value) {
    let Some(path) = item["coverUrl"]
        .as_str()
        .and_then(|s| s.strip_prefix("/api/files/"))
    else {
        return;
    };
    let id = path.strip_suffix("/view").and_then(parse_uuid);
    item["coverUrl"] = json!(loadable(writer, user, id, None).await);
}

/// Where the profile pictures of these people are, by their ID. One that the viewer may not
/// see is left out. `avatar` makes an address here into one that an app can load. `notices` is
/// for the website's list of notices, which shows only whole pictures that are files here.
pub async fn avatars(
    writer: &PgPool,
    viewer: &str,
    ids: &[String],
    notices: bool,
) -> Result<HashMap<String, String>, database::Error> {
    let mut result = HashMap::new();
    for batch in ids.chunks(500) {
        let map = scalar::<Value>("SELECT public.kamille_api_avatars($1,$2,$3)")
            .bind(viewer)
            .bind(batch)
            .bind(notices)
            .fetch_one(writer)
            .await?;
        for (id, url) in map.as_object().into_iter().flatten() {
            if let Some(s) = url.as_str().filter(|s| safe_image(s, notices)) {
                result.insert(id.to_owned(), s.to_owned());
            }
        }
    }
    Ok(result)
}

fn safe_image(s: &str, notices: bool) -> bool {
    if let Some(path) = s.strip_prefix("/api/files/") {
        return path
            .strip_suffix("/view")
            .or_else(|| {
                (!notices)
                    .then(|| path.strip_suffix("/view?variant=small"))
                    .flatten()
            })
            .and_then(parse_uuid)
            .is_some();
    }
    if notices
        || s.contains("/users/")
        || env::var("S3_PUBLIC_BASE_URL").is_ok_and(|base| !base.is_empty() && s.starts_with(&base))
    {
        return false;
    }
    let Ok(url) = Url::parse(s) else {
        return false;
    };
    let endpoint = env::var("S3_ENDPOINT").ok().and_then(|e| {
        if e.contains("://") {
            Url::parse(&e).ok()
        } else {
            Url::parse(&format!("https://{e}")).ok()
        }
    });
    matches!(url.scheme(), "https" | "http")
        && url.host_str().is_some()
        && url.host_str() != endpoint.as_ref().and_then(Url::host_str)
        && url.username().is_empty()
        && url.password().is_none()
}

/// A profile picture, which can also be at another address.
pub async fn avatar(writer: Option<&PgPool>, user: &str, url: &str) -> Option<String> {
    let Some(rest) = url.strip_prefix("/api/files/") else {
        return Some(url.to_owned());
    };
    let (path, variant) = rest
        .strip_suffix("?variant=small")
        .map_or((rest, None), |file| (file, Some("small")));
    let id = path.strip_suffix("/view").and_then(parse_uuid);
    loadable(writer, user, id, variant).await
}

/// Where everybody can load the public files, if this server has such an address.
pub fn public_base() -> Option<String> {
    let mut base = env::var("S3_PUBLIC_BASE_URL")
        .ok()
        .filter(|s| !s.is_empty())?;
    if base.ends_with('/') {
        base.pop();
    }
    Some(base)
}

pub async fn download(key: &str, max: usize) -> Result<Vec<u8>, Error> {
    let mut response = object(Method::GET, key).await?;
    if response.status() == StatusCode::NOT_FOUND {
        return Err(Error::Missing);
    }
    if response.content_length().is_some_and(|n| n > max as u64) {
        return Err(Error::TooLarge);
    }
    let mut out = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Error::Unavailable)? {
        if chunk.len() > max - out.len() {
            return Err(Error::TooLarge);
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

pub async fn put(key: &str, mime: &str, bytes: Vec<u8>) -> Result<(), Error> {
    write_object(key, mime, bytes, false).await
}

async fn write_object(key: &str, mime: &str, bytes: Vec<u8>, private: bool) -> Result<(), Error> {
    let url = Storage::load()
        .ok_or(Error::Unavailable)?
        .sign(
            "PUT",
            key,
            Some(mime),
            Some(bytes.len() as u64),
            now()?,
            600,
        )
        .ok_or(Error::Unavailable)?;
    #[cfg(feature = "queue-rehearsal")]
    let url = fixture_url(url);
    let mut request = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| Error::Unavailable)?
        .put(url);
    if private {
        request = request.header(header::CACHE_CONTROL, "private, max-age=86400");
    }
    let r = request
        .header(header::CONTENT_TYPE, mime)
        .body(bytes)
        .send()
        .await
        .map_err(|_| Error::Unavailable)?;
    if !r.status().is_success() {
        return Err(Error::Unavailable);
    }
    Ok(())
}

pub fn location() -> Result<Value, Error> {
    let s = Storage::load().ok_or(Error::Unavailable)?;
    let base = append(s.endpoint, &s.bucket).ok_or(Error::Unavailable)?;
    let cdn = env::var("S3_PUBLIC_BASE_URL")
        .ok()
        .filter(|s| !s.is_empty())
        .map(|s| format!("{}/", s.trim_end_matches('/')));
    Ok(
        json!({"bucket":s.bucket,"region":s.region,"day":chrono::Utc::now().format("%Y/%m/%d").to_string(),"httpBase":format!("{base}/"),"cdnBase":cdn}),
    )
}

/// A file at its new place, with the sizes of the picture and its two smaller ones.
pub struct Copies {
    pub mime: &'static str,
    pub sizes: [i64; 3],
}
/// Why a file is not at its new place.
pub enum MoveFailure {
    Retry,
    Unreadable,
}
/// `Covers` with what only the jobs of the server do, for the files of every feature: erase
/// one, or copy it to a new place.
pub trait Store: Covers {
    fn bucket(&self) -> Option<String>;
    fn erase(&self, key: &str) -> impl Future<Output = bool> + Send;
    fn copy(
        &self,
        source: &str,
        next: &str,
    ) -> impl Future<Output = Result<Copies, MoveFailure>> + Send;
}

/// The storage of this server.
pub struct FileStore;

impl From<Error> for MoveFailure {
    fn from(error: Error) -> Self {
        match error {
            Error::Missing | Error::TooLarge => Self::Unreadable,
            Error::Unavailable | Error::Database(_) => Self::Retry,
        }
    }
}
impl From<pictures::Error> for MoveFailure {
    fn from(error: pictures::Error) -> Self {
        match error {
            pictures::Error::Unreadable | pictures::Error::TooManyPixels => Self::Unreadable,
            pictures::Error::Busy => Self::Retry,
        }
    }
}

/// The two smaller ones of a picture that belongs to nobody, and their sizes in `meta`.
pub async fn catalog_variants(key: &str, bytes: &[u8], meta: &mut Value) {
    for (name, side) in [("small", 64), ("medium", 256)] {
        let Ok((variant, _, _)) = pictures::webp_with_size(bytes.to_vec(), side).await else {
            continue;
        };
        let size = variant.len();
        let saved = put(&format!("{key}.{name}.webp"), "image/webp", variant)
            .await
            .is_ok();
        meta[name] = json!(if saved { size } else { 0 });
    }
}
impl Covers for FileStore {
    async fn cover(&self, url: &str) -> Option<(Value, Vec<u8>)> {
        let bytes = fetch::cover(url).await?;
        let mime = match image::guess_format(&bytes).ok()? {
            image::ImageFormat::Jpeg => "image/jpeg",
            image::ImageFormat::Png => "image/png",
            image::ImageFormat::WebP => "image/webp",
            _ => return None,
        };
        let mut meta = location().ok()?;
        meta["mime"] = Value::from(mime);
        meta["size"] = Value::from(bytes.len());
        Some((meta, bytes))
    }
    async fn upload_cover(&self, key: &str, mime: &str, bytes: Vec<u8>) -> Option<Value> {
        put(key, mime, bytes.clone()).await.ok()?;
        let mut info = json!({});
        catalog_variants(key, &bytes, &mut info).await;
        Some(info)
    }
}
impl Store for FileStore {
    fn bucket(&self) -> Option<String> {
        Storage::load().map(|s| s.bucket)
    }
    async fn erase(&self, key: &str) -> bool {
        remove(key).await.is_ok()
    }
    async fn copy(&self, source: &str, next: &str) -> Result<Copies, MoveFailure> {
        let raw = download(source, 32 * 1024 * 1024).await?;
        let (bytes, ext, _) = pictures::clean_bytes(raw).await?;
        let mime = if ext == "gif" {
            "image/gif"
        } else {
            "image/webp"
        };
        let mut sizes = [bytes.len() as i64, 0, 0];
        for (i, name, side) in [(1, "small", 64), (2, "medium", 256)] {
            let (thumbnail, _, _) = pictures::webp_with_size(bytes.clone(), side).await?;
            sizes[i] = thumbnail.len() as i64;
            write_object(
                &format!("{next}.{name}.webp"),
                "image/webp",
                thumbnail,
                true,
            )
            .await
            .map_err(|_| MoveFailure::Retry)?;
        }
        write_object(next, mime, bytes, true)
            .await
            .map_err(|_| MoveFailure::Retry)?;
        Ok(Copies { mime, sizes })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signs_only_an_object_under_the_configured_bucket() {
        let s = Storage {
            endpoint: Url::parse("https://storage.example.org").unwrap(),
            bucket: "images".into(),
            region: "auto".into(),
            credentials: Credentials::new("example", "example-secret", None, None, "test"),
        };
        let url = s
            .get("users/sample/food/a ?#%.jpg", "image/jpeg", 1700000000, 120)
            .unwrap();
        let u = Url::parse(&url).unwrap();
        assert_eq!(u.path(), "/images/users/sample/food/a%20%3F%23%25.jpg");
        let q = u.query_pairs().collect::<std::collections::HashMap<_, _>>();
        assert_eq!(q["X-Amz-Expires"], "120");
        assert_eq!(q["response-content-type"], "image/jpeg");
        assert_eq!(q["X-Amz-Signature"].len(), 64);
        assert!(!url.contains("example-secret"));
        let put = |size| {
            s.sign(
                "PUT",
                "file",
                Some("image/png"),
                Some(size),
                1700000000,
                600,
            )
            .unwrap()
        };
        assert_ne!(put(50), put(51));
        assert!(Url::parse(&put(50)).unwrap().query_pairs().any(|(k,v)| k=="X-Amz-SignedHeaders" && v=="content-length;content-type;host"));
        assert!(s.get("../other/a", "image/jpeg", 1700000000, 120).is_none());
    }

    #[test]
    fn a_picture_is_a_file_here_or_at_a_plain_address() {
        let file = "/api/files/00000000-0000-4000-8000-000000000001/view";
        let small = format!("{file}?variant=small");
        let outside = "https://pictures.example.org/a.png";
        assert!([file, &small, outside].iter().all(|s| safe_image(s, false)));
        assert!(safe_image(file, true));
        assert!(![&small, outside].iter().any(|s| safe_image(s, true)));
        let refused = [
            "/api/files/1/view",
            "/api/other",
            "data:image/png;base64,AA",
            "https://sam@pictures.example.org/a.png",
            "https://pictures.example.org/users/sam/a.png",
        ];
        assert!(!refused.iter().any(|s| safe_image(s, false)));
    }

    /// Also with a key ID or a region that has characters which a form writes differently. No
    /// check at the start refuses them.
    #[test]
    fn an_address_is_written_as_the_signing_library_does() {
        let odd = [
            "plain",
            "a b",
            "a*b",
            "a~b",
            "a+b/c=d%20&e;f,g:h@i",
            "ä(1)!'<>[]{}|^`?#",
        ];
        let requests = [
            ("GET", Some("image/jpeg"), None),
            ("PUT", Some("image/png"), Some(50)),
            ("HEAD", None, None),
        ];
        for name in odd {
            let s = Storage {
                endpoint: Url::parse("https://storage.example.org").unwrap(),
                bucket: "images".into(),
                region: name.into(),
                credentials: Credentials::new(name, "example-secret", None, None, "test"),
            };
            for (method, mime, size) in requests {
                let at = (1700000000, 120);
                let (url, signed) = s.signed(method, "a b.jpg", mime, size, at.0, at.1).unwrap();
                let http = axum::http::Request::builder().uri(url.as_str());
                let mut http = http.body(()).unwrap();
                signed.apply_to_request_http1x(&mut http);
                let url = s.sign(method, "a b.jpg", mime, size, at.0, at.1).unwrap();
                assert_eq!(url, http.uri().to_string(), "{method} {name}");
            }
        }
    }
}
