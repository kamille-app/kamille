//! Resolve authorization before signing, including for anonymous public files.
use super::{Access, Bucket, Contract, Writer};
use crate::{ApiError, database::PREPARE, pagination::param};
use aws_credential_types::Credentials;
use aws_sigv4::{
    http_request::{
        PercentEncodingMode, SignableBody, SignableRequest, SignatureLocation, SigningParams,
        SigningSettings, UriPathNormalizationMode, sign,
    },
    sign::v4,
};
use axum::{
    Extension,
    extract::{Path, Query, State},
    http::{HeaderMap, Request, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::Value;
use std::{
    env,
    net::IpAddr,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use url::Url;
use uuid::Uuid;

fn unavailable() -> ApiError {
    ApiError::Web(StatusCode::SERVICE_UNAVAILABLE, "File storage unavailable")
}
fn missing() -> ApiError {
    ApiError::not_found("File not found")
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
            || url.origin().ascii_serialization() == kamille_api::origin::public());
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
            config.endpoint = Url::parse(kamille_api::origin::public()).ok()?;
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
        let mut http = Request::builder()
            .method(method)
            .uri(url.as_str())
            .body(())
            .ok()?;
        sign(req, &params)
            .ok()?
            .into_parts()
            .0
            .apply_to_request_http1x(&mut http);
        Some(http.uri().to_string())
    }
}

fn now() -> Result<u64, ApiError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|v| v.as_secs())
        .map_err(|_| unavailable())
}

pub(super) fn presign_put(
    key: &str,
    mime: &str,
    length: u64,
    ttl: u64,
) -> Result<String, ApiError> {
    presign_put_at(key, mime, length, now()?, ttl)
}
pub(super) fn presign_put_at(
    key: &str,
    mime: &str,
    length: u64,
    at: u64,
    ttl: u64,
) -> Result<String, ApiError> {
    if length == 0 || !(1..=600).contains(&ttl) {
        return Err(unavailable());
    }
    Storage::for_browser()
        .ok_or_else(unavailable)?
        .sign("PUT", key, Some(mime), Some(length), at, ttl)
        .ok_or_else(unavailable)
}

#[cfg(all(test, feature = "queue-rehearsal"))]
pub(super) static FIXTURE: std::sync::OnceLock<std::net::SocketAddr> = std::sync::OnceLock::new();
#[cfg(all(test, feature = "queue-rehearsal"))]
pub(super) fn fixture_url(url: String) -> String {
    if let Some(address) = FIXTURE.get() {
        assert!(address.ip().is_loopback());
        let path = url.strip_prefix("https://storage.invalid/").unwrap();
        return format!("http://{address}/{path}");
    }
    url
}

async fn object(method: reqwest::Method, key: &str) -> Result<reqwest::Response, ApiError> {
    let url = Storage::load()
        .ok_or_else(unavailable)?
        .sign(method.as_str(), key, None, None, now()?, 120)
        .ok_or_else(unavailable)?;
    #[cfg(all(test, feature = "queue-rehearsal"))]
    let url = fixture_url(url);
    let response = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| unavailable())?
        .request(method, url)
        .send()
        .await
        .map_err(|_| unavailable())?;
    if !response.status().is_success() && response.status() != StatusCode::NOT_FOUND {
        return Err(unavailable());
    }
    Ok(response)
}

pub(super) async fn head(key: &str) -> Result<Option<(u64, String)>, ApiError> {
    let r = object(reqwest::Method::HEAD, key).await?;
    if r.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let value = |name| {
        r.headers()
            .get(name)
            .and_then(|h| h.to_str().ok())
            .ok_or_else(unavailable)
    };
    Ok(Some((
        value(header::CONTENT_LENGTH)?
            .parse()
            .map_err(|_| unavailable())?,
        value(header::CONTENT_TYPE)?.to_ascii_lowercase(),
    )))
}

pub(super) async fn remove(key: &str) -> Result<(), ApiError> {
    object(reqwest::Method::DELETE, key).await.map(|_| ())
}

fn redirect_to(url: String, public: bool, age: u64) -> Result<Response, ApiError> {
    let mut r = StatusCode::FOUND.into_response();
    let h = r.headers_mut();
    h.insert(header::LOCATION, url.parse().map_err(|_| unavailable())?);
    let scope = if public { "public" } else { "private" };
    h.insert(
        header::CACHE_CONTROL,
        format!("{scope}, max-age={age}").parse().unwrap(),
    );
    if !public {
        h.insert(header::VARY, header::HeaderValue::from_static("Cookie"));
    }
    Ok(r)
}

pub(super) async fn view(
    State(access): State<Access>,
    Extension(writer): Extension<Writer>,
    Extension(ip): Extension<IpAddr>,
    Path(raw): Path<String>,
    Query(query): Query<Vec<(String, String)>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let id = crate::parse_uuid(&raw).ok_or_else(missing)?;
    let session = access
        .identity
        .session_for_request(&headers, false, false)
        .await
        .map_err(|_| unavailable())?;
    let (viewer, cookies) = session
        .map(|(s, h, _)| (Some(s.user_id), h))
        .unwrap_or_default();
    let bucket = viewer
        .as_ref()
        .map(|id| Bucket::Read(id.clone()))
        .unwrap_or(Bucket::SignedOut(ip));
    if let Some(wait) = access.limits.hit(bucket) {
        return Ok(Contract::Web.limited(wait));
    }
    let mut response = resolve(
        &writer,
        viewer.as_deref(),
        id,
        param(&query, "variant"),
        false,
    )
    .await?;
    if !cookies.is_empty() {
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("private, no-store"),
        );
        response.headers_mut().extend(cookies);
    }
    Ok(response)
}

// Resolve only registry paths generated from the shelf query. Keep the stable
// picture ID on the item even if storage or access checks refuse a URL.
pub(crate) async fn book_cover(writer: &Writer, user: &str, item: &mut Value) {
    let Some(path) = item["coverUrl"]
        .as_str()
        .and_then(|s| s.strip_prefix("/api/files/"))
    else {
        return;
    };
    let id = path.strip_suffix("/view").and_then(crate::parse_uuid);
    item["coverUrl"] = serde_json::json!(loadable(writer, user, id, None).await);
}

pub(crate) async fn loadable(
    writer: &Writer,
    user: &str,
    id: Option<Uuid>,
    variant: Option<&str>,
) -> Option<String> {
    let response = redirect(writer, user, id?, variant, false).await.ok()?;
    Some(
        response
            .headers()
            .get(header::LOCATION)?
            .to_str()
            .ok()?
            .to_owned(),
    )
}

pub(crate) async fn avatar(writer: &Writer, user: &str, url: &str) -> Option<String> {
    let Some(rest) = url.strip_prefix("/api/files/") else {
        return Some(url.to_owned());
    };
    let (path, variant) = rest
        .strip_suffix("?variant=small")
        .map_or((rest, None), |file| (file, Some("small")));
    let id = path.strip_suffix("/view").and_then(crate::parse_uuid);
    loadable(writer, user, id, variant).await
}

// Callers verify recipe sharing before resolving the owner's private photo.
pub(super) async fn redirect(
    writer: &Writer,
    owner_id: &str,
    id: Uuid,
    variant: Option<&str>,
    short_link: bool,
) -> Result<Response, ApiError> {
    resolve(writer, Some(owner_id), id, variant, short_link).await
}

async fn resolve(
    writer: &Writer,
    viewer: Option<&str>,
    id: Uuid,
    variant: Option<&str>,
    short: bool,
) -> Result<Response, ApiError> {
    let pool = writer.0.as_ref().ok_or_else(unavailable)?;
    let data =
        sqlx::query_scalar::<_, Option<Value>>("SELECT public.kamille_api_view_file($1,$2,$3)")
            .bind(viewer)
            .bind(id)
            .bind(variant.filter(|s| matches!(*s, "small" | "medium")))
            .persistent(*PREPARE)
            .fetch_one(pool)
            .await
            .map_err(|e| ApiError::database(e, "Could not load file"))?
            .ok_or_else(missing)?;
    let key = data["key"].as_str().ok_or_else(missing)?;
    let mime = data["type"].as_str().ok_or_else(missing)?;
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
        return redirect_to(url.into(), true, daily_age);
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
        .ok_or_else(unavailable)?;
    redirect_to(url, shared, age.min(ttl - now % step - 31))
}

/// The key and type of a file that the account itself owns. A public file of
/// someone else is not enough.
pub(super) async fn own(writer: &Writer, user: &str, id: Uuid) -> Option<(String, String)> {
    let data =
        sqlx::query_scalar::<_, Option<Value>>("SELECT public.kamille_api_view_file($1,$2,NULL)")
            .bind(user)
            .bind(id)
            .persistent(*PREPARE)
            .fetch_one(writer.0.as_ref()?)
            .await
            .map_err(ApiError::log_database_error)
            .ok()??;
    if data["owner"] != true {
        return None;
    }
    Some((data["key"].as_str()?.into(), data["type"].as_str()?.into()))
}

pub(super) async fn download(key: &str, max: usize) -> Result<Vec<u8>, ApiError> {
    let mut response = object(reqwest::Method::GET, key).await?;
    if response.status() == StatusCode::NOT_FOUND {
        return Err(missing());
    }
    let too_large = || {
        ApiError::Web(
            StatusCode::BAD_REQUEST,
            "Uploaded file exceeds the approved size",
        )
    };
    if response.content_length().is_some_and(|n| n > max as u64) {
        return Err(too_large());
    }
    let mut out = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
        if chunk.len() > max - out.len() {
            return Err(too_large());
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

pub(super) async fn put(key: &str, mime: &str, bytes: Vec<u8>) -> Result<(), ApiError> {
    write_object(key, mime, bytes, false).await
}

async fn write_object(
    key: &str,
    mime: &str,
    bytes: Vec<u8>,
    private: bool,
) -> Result<(), ApiError> {
    let url = Storage::load()
        .ok_or_else(unavailable)?
        .sign(
            "PUT",
            key,
            Some(mime),
            Some(bytes.len() as u64),
            now()?,
            600,
        )
        .ok_or_else(unavailable)?;
    #[cfg(all(test, feature = "queue-rehearsal"))]
    let url = fixture_url(url);
    let mut request = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| unavailable())?
        .put(url);
    if private {
        request = request.header(header::CACHE_CONTROL, "private, max-age=86400");
    }
    let r = request
        .header(header::CONTENT_TYPE, mime)
        .body(bytes)
        .send()
        .await
        .map_err(|_| unavailable())?;
    if !r.status().is_success() {
        return Err(unavailable());
    }
    Ok(())
}

pub(super) fn location() -> Result<Value, ApiError> {
    let s = Storage::load().ok_or_else(unavailable)?;
    let base = append(s.endpoint, &s.bucket).ok_or_else(unavailable)?;
    let cdn = env::var("S3_PUBLIC_BASE_URL")
        .ok()
        .filter(|s| !s.is_empty())
        .map(|s| format!("{}/", s.trim_end_matches('/')));
    Ok(
        serde_json::json!({"bucket":s.bucket,"region":s.region,"day":chrono::Utc::now().format("%Y/%m/%d").to_string(),"httpBase":format!("{base}/"),"cdnBase":cdn}),
    )
}

pub(super) async fn variants(
    writer: &sqlx::PgPool,
    user_id: &str,
    id: Uuid,
    key: &str,
    clean: &[u8],
) -> Vec<Value> {
    let mut out = Vec::new();
    for (name, side) in [("small", 64), ("medium", 256)] {
        let Ok((bytes, _, _)) = super::pictures::webp_with_size(clean.to_vec(), side).await else {
            continue;
        };
        let mut data = serde_json::json!({"size":bytes.len(),"variant":name,"key":key});
        let Ok(row) = super::uploads::record(writer, user_id, id, "variant", data.clone()).await
        else {
            continue;
        };
        let Some(variant) = row["key"].as_str() else {
            continue;
        };
        if put(variant, "image/webp", bytes).await.is_err() {
            let _ = remove(variant).await;
            continue;
        }
        data["id"] = row["id"].clone();
        if let Ok(row) = super::uploads::record(writer, user_id, id, "promote", data).await {
            out.push(row);
        }
    }
    out
}

use kamille_api::jobs::storage::{Copies, MoveFailure, Store};

pub(crate) struct FileStore;
fn move_error(err: ApiError) -> MoveFailure {
    match err {
        ApiError::Web(StatusCode::NOT_FOUND | StatusCode::BAD_REQUEST, _) => {
            MoveFailure::Unreadable
        }
        _ => MoveFailure::Retry,
    }
}
pub(super) async fn catalog_variants(key: &str, bytes: &[u8], meta: &mut Value) {
    for (name, side) in [("small", 64), ("medium", 256)] {
        let Ok((variant, _, _)) = super::pictures::webp_with_size(bytes.to_vec(), side).await
        else {
            continue;
        };
        let size = variant.len();
        let saved = put(&format!("{key}.{name}.webp"), "image/webp", variant)
            .await
            .is_ok();
        meta[name] = serde_json::json!(if saved { size } else { 0 });
    }
}
impl Store for FileStore {
    async fn cover(&self, url: &str) -> Option<(Value, Vec<u8>)> {
        let bytes = super::nutrition_routes::recipes::import::fetch::cover(url).await?;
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
        let mut info = serde_json::json!({});
        catalog_variants(key, &bytes, &mut info).await;
        Some(info)
    }
    fn bucket(&self) -> Option<String> {
        Storage::load().map(|s| s.bucket)
    }
    async fn erase(&self, key: &str) -> bool {
        remove(key).await.is_ok()
    }
    async fn copy(&self, source: &str, next: &str) -> Result<Copies, MoveFailure> {
        let raw = download(source, 32 * 1024 * 1024)
            .await
            .map_err(move_error)?;
        let (bytes, ext, _) = super::picture_changes::clean_bytes(raw)
            .await
            .map_err(move_error)?;
        let mime = if ext == "gif" {
            "image/gif"
        } else {
            "image/webp"
        };
        let mut sizes = [bytes.len() as i64, 0, 0];
        for (i, name, side) in [(1, "small", 64), (2, "medium", 256)] {
            let (thumbnail, _, _) = super::pictures::webp_with_size(bytes.clone(), side)
                .await
                .map_err(move_error)?;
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
}
