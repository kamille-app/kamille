//! A BullMQ tick assigns up to 300 keys, looks up one product and tries one
//! copy. No database transaction stays open across a provider or bucket call.
use super::*;
use chrono::NaiveDateTime;
use kamille_platform::{fetch::public, files, pictures};
use reqwest::header;
use tokio::time::timeout;

type Result<T> = std::result::Result<T, sqlx::Error>;
const IMAGE_HOST: &str = "images.openfoodfacts.org";
const MAX: usize = 4 * 1024 * 1024;
const FIELDS: &str =
    "code,product_name,product_name_en,brands,image_front_small_url,image_front_url";

async fn assign(db: &PgPool) -> Result<(usize, i32)> {
    let mut tx = db.begin().await?;
    let entries =
        sqlx::query_as::<_, (Uuid, Value)>("SELECT * FROM public.kamille_worker_food_entries()")
            .fetch_all(&mut *tx)
            .await?;
    let keys = entries
        .iter()
        .map(|(id, entry)| {
            let view = day::names::view(entry);
            json!({"id":id,"key":view.key,"name":view.name,"looking":view.looking})
        })
        .collect::<Vec<_>>();
    let changed = if keys.is_empty() {
        0
    } else {
        sqlx::query_scalar::<_, i32>("SELECT public.kamille_worker_food_keys($1)")
            .bind(Value::Array(keys))
            .fetch_one(&mut *tx)
            .await?
    };
    tx.commit().await?;
    Ok((entries.len(), changed))
}

async fn gate(db: &PgPool, kind: &str, outcome: &str, retry: i32) -> Result<i32> {
    sqlx::query_scalar("SELECT public.kamille_worker_picture_gate($1,$2,$3)")
        .bind(kind)
        .bind(outcome)
        .bind(retry)
        .fetch_one(db)
        .await
}

fn retry_after(response: &reqwest::Response) -> i32 {
    let Some(raw) = response
        .headers()
        .get(header::RETRY_AFTER)
        .and_then(|s| s.to_str().ok())
    else {
        return 0;
    };
    let delay = raw.trim().parse::<i64>().ok().or_else(|| {
        chrono::DateTime::parse_from_rfc2822(raw)
            .ok()
            .map(|time| time.timestamp() - chrono::Utc::now().timestamp())
    });
    delay.unwrap_or(0).clamp(0, 1800) as i32
}

fn backoff(attempts: i32, seconds: i32, cap: i32) -> i32 {
    (seconds << attempts.clamp(0, 12)).min(cap)
}

fn candidate(row: &Value, barcode: Option<&str>) -> Option<Value> {
    let code = barcode.or_else(|| text(&row["code"]))?;
    if !(4..=14).contains(&code.len()) || !code.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let url = image(&row["image_front_url"]).or_else(|| image(&row["image_front_small_url"]))?;
    let name = text(&row["product_name"])
        .or_else(|| text(&row["product_name_en"]))
        .unwrap_or("");
    let brands = text(&row["brands"]).unwrap_or("");
    if name.len() > 800 || brands.len() > 1000 {
        return None;
    }
    let brands = brands
        .split(',')
        .map(js_trim)
        .filter(|s| !s.is_empty())
        .take(6)
        .collect::<Vec<_>>();
    Some(
        json!({"code":code,"name":name,"brands":brands,"brand":brands.first(),"imageUrl":Url::parse(url).ok()?.as_str()}),
    )
}

fn best(term: &str, rows: &[Value]) -> Option<Value> {
    rows.iter()
        .take(20)
        .filter_map(|r| candidate(r, None))
        .filter_map(|p| distance(term, &p).map(|d| (d, p)))
        .min_by_key(|(d, _)| *d)
        .map(|(_, p)| p)
}

#[derive(Debug)]
enum Lookup {
    Waiting,
    Answer(Option<Value>),
    Retry(i32, bool),
}

async fn request(
    term: &str,
    barcode: Option<&str>,
) -> std::result::Result<Option<Value>, (&'static str, i32)> {
    let unavailable = ("outage", 0);
    let client = CLIENT.as_ref().ok_or(unavailable)?;
    let request = if let Some(code) = barcode {
        if !(4..=14).contains(&code.len()) || !code.bytes().all(|c| c.is_ascii_digit()) {
            return Ok(None);
        }
        client
            .get(format!("{}/api/v2/product/{code}.json", off()))
            .query(&[("fields", FIELDS)])
    } else {
        let term = day::names::cut(term.trim(), 120);
        if term.encode_utf16().count() < 2 {
            return Ok(None);
        }
        client.get(format!("{}/cgi/search.pl", off())).query(&[
            ("search_terms", term),
            ("search_simple", "1"),
            ("action", "process"),
            ("json", "1"),
            ("page_size", "20"),
            ("fields", FIELDS),
        ])
    };
    let network = |e: reqwest::Error| {
        if e.is_timeout() {
            ("timeout", 0)
        } else {
            unavailable
        }
    };
    let mut response = request
        .timeout(Duration::from_secs(20))
        .header(header::ACCEPT, "application/json")
        .send()
        .await
        .map_err(network)?;
    if barcode.is_some() && response.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !response.status().is_success() {
        let why = match response.status().as_u16() {
            403 | 429 => "limited",
            503 => "busy",
            _ => "outage",
        };
        return Err((why, retry_after(&response)));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(network)? {
        if bytes.len() + chunk.len() > MAX {
            return Err(unavailable);
        }
        bytes.extend_from_slice(&chunk);
    }
    let body: Value = serde_json::from_slice(&bytes).map_err(|_| unavailable)?;
    if !body.is_object() {
        return Err(unavailable);
    }
    if barcode.is_some() {
        return Ok(if body["status"] == 1 {
            candidate(&body["product"], barcode)
        } else {
            None
        });
    }
    Ok(best(term, body["products"].as_array().ok_or(unavailable)?))
}

async fn query(db: &PgPool, term: &str, barcode: Option<&str>, attempts: i32) -> Result<Lookup> {
    let kind = if barcode.is_some() { "read" } else { "search" };
    if gate(db, kind, "claim", 0).await? < 0 {
        return Ok(Lookup::Waiting);
    }
    match request(term, barcode).await {
        Ok(answer) => {
            gate(db, kind, "ok", 0).await?;
            Ok(Lookup::Answer(answer))
        }
        Err((why, retry)) => {
            let pause = gate(db, kind, why, retry).await?;
            let count = matches!(why, "timeout" | "busy" | "outage");
            let wait = if why == "timeout" {
                backoff(attempts, 300, 86400)
            } else {
                let food = if count && attempts >= 10 {
                    backoff(attempts - 10, 300, 86400)
                } else {
                    120
                };
                food.max(pause.min(1800))
            };
            tracing::info!(kind, why, pause, "product lookup deferred");
            Ok(Lookup::Retry(wait, count))
        }
    }
}

#[derive(sqlx::FromRow)]
struct Food {
    actor: String,
    identity_key: String,
    term: String,
    code: Option<String>,
    attempts: i32,
    stamp: NaiveDateTime,
}

async fn lookup(db: &PgPool) -> Result<(&'static str, Option<Uuid>)> {
    let Some(row) =
        sqlx::query_as::<_, Food>("SELECT * FROM public.kamille_worker_picture_lookup()")
            .fetch_optional(db)
            .await?
    else {
        return Ok(("idle", None));
    };
    let (answer, wait, increment) =
        match query(db, &row.term, row.code.as_deref(), row.attempts).await? {
            Lookup::Waiting => return Ok(("waiting", None)),
            Lookup::Answer(value) => (value, 0, false),
            Lookup::Retry(wait, count) => (None, wait, count),
        };
    let id = sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT public.kamille_worker_picture_match($1,$2,$3,$4,$5,$6)",
    )
    .bind(row.actor)
    .bind(row.identity_key)
    .bind(row.stamp)
    .bind(&answer)
    .bind(wait)
    .bind(increment)
    .fetch_one(db)
    .await?;
    let state = if wait > 0 {
        "outage"
    } else if id.is_some() {
        "found"
    } else if answer.is_some() {
        "overridden"
    } else {
        "none"
    };
    Ok((state, id))
}

#[derive(sqlx::FromRow)]
struct Picture {
    id: Uuid,
    code: String,
    address: Option<String>,
    attempts: i32,
    stamp: NaiveDateTime,
}
impl Picture {
    async fn retry(&self, db: &PgPool, mode: &'static str, wait: i32) -> Result<&'static str> {
        sqlx::query("SELECT public.kamille_worker_picture_retry($1,$2,$3,$4)")
            .bind(self.id)
            .bind(self.stamp)
            .bind(mode)
            .bind(wait)
            .execute(db)
            .await?;
        Ok(if mode == "gone" { "refresh" } else { mode })
    }
}

#[derive(Debug, PartialEq)]
enum Problem {
    Gone,
    Invalid,
    Limited,
    Network,
    Busy,
}
type Image = (Vec<u8>, u32, u32);
type Download = std::result::Result<Image, Problem>;

async fn pixels(bytes: Vec<u8>, mime: &str) -> Download {
    use image::{ImageFormat, ImageReader};
    let format = match mime {
        "image/webp" => ImageFormat::WebP,
        "image/png" => ImageFormat::Png,
        "image/jpeg" => ImageFormat::Jpeg,
        _ => return Err(Problem::Invalid),
    };
    if bytes.len() > MAX || image::guess_format(&bytes).ok() != Some(format) {
        return Err(Problem::Invalid);
    }
    let (w, h) = ImageReader::with_format(std::io::Cursor::new(&bytes), format)
        .into_dimensions()
        .map_err(|_| Problem::Invalid)?;
    if !(1..=12_000_000).contains(&(u64::from(w) * u64::from(h))) {
        return Err(Problem::Invalid);
    }
    pictures::webp_with_size(bytes, 800)
        .await
        .map_err(|e| match e {
            pictures::Error::Unreadable | pictures::Error::TooManyPixels => Problem::Invalid,
            _ => Problem::Busy,
        })
}

async fn fetch(address: &str) -> Download {
    let value = json!(address);
    let url = image(&value).ok_or(Problem::Invalid)?;
    let mut url = url.to_owned();
    let mut client = Client::builder();
    if cfg!(feature = "queue-rehearsal") {
        // A stand-in on this machine has the pictures. It has no certificate.
        let (_, path) = url.split_once(IMAGE_HOST).unwrap_or_default();
        url = outside::service("https://images.openfoodfacts.org").to_owned() + path;
    } else {
        let sockets = tokio::net::lookup_host(("images.openfoodfacts.org.", 443))
            .await
            .map_err(|_| Problem::Network)?
            .collect::<Vec<_>>();
        if sockets.is_empty() || sockets.iter().any(|s| !public(s.ip())) {
            return Err(Problem::Network);
        }
        client = client.resolve_to_addrs(IMAGE_HOST, &sockets);
    }
    let mut response = client
        .https_only(!cfg!(feature = "queue-rehearsal"))
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("Kamille/1.0 (nutrition tracker)")
        .build()
        .map_err(|_| Problem::Network)?
        .get(url)
        .send()
        .await
        .map_err(|_| Problem::Network)?;
    match response.status().as_u16() {
        200..=299 => {}
        404 | 410 => return Err(Problem::Gone),
        403 | 429 => return Err(Problem::Limited),
        500..=599 => return Err(Problem::Network),
        _ => return Err(Problem::Invalid),
    }
    let mime = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|s| s.to_str().ok())
        .and_then(|s| s.split(';').next())
        .ok_or(Problem::Invalid)?
        .trim()
        .to_ascii_lowercase();
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Problem::Network)? {
        if bytes.len() + chunk.len() > MAX {
            return Err(Problem::Invalid);
        }
        bytes.extend_from_slice(&chunk);
    }
    pixels(bytes, &mime).await
}

async fn copy(db: &PgPool, preferred: Option<Uuid>) -> Result<&'static str> {
    let Some(pic) =
        sqlx::query_as::<_, Picture>("SELECT * FROM public.kamille_worker_picture_due($1)")
            .bind(preferred)
            .fetch_optional(db)
            .await?
    else {
        return Ok("idle");
    };
    if gate(db, "image", "claim", 0).await? < 0 {
        return Ok("waiting");
    }
    let address = match pic.address.clone() {
        Some(a) => a,
        None => match query(db, "", Some(&pic.code), pic.attempts).await? {
            Lookup::Waiting => return Ok("waiting"),
            Lookup::Retry(wait, count) => {
                return pic
                    .retry(db, if count { "retry" } else { "outage" }, wait)
                    .await;
            }
            Lookup::Answer(Some(p)) => p["imageUrl"].as_str().unwrap_or_default().to_owned(),
            Lookup::Answer(None) => return pic.retry(db, "broken", 0).await,
        },
    };
    let wait = backoff(pic.attempts, 120, 43200);
    let downloaded = timeout(Duration::from_secs(60), fetch(&address))
        .await
        .unwrap_or(Err(Problem::Network));
    let host = match &downloaded {
        Err(Problem::Network) => "outage",
        Err(Problem::Limited) => "limited",
        _ => "ok",
    };
    gate(db, "image", host, 0).await?;
    let (bytes, w, h) = match downloaded {
        Ok(img) => img,
        Err(Problem::Gone) if pic.address.is_some() => return pic.retry(db, "gone", 0).await,
        Err(Problem::Gone | Problem::Invalid) => return pic.retry(db, "broken", 0).await,
        Err(_) => return pic.retry(db, "retry", wait).await,
    };
    let Ok(mut meta) = files::location() else {
        return pic.retry(db, "retry", wait).await;
    };
    meta["size"] = json!(bytes.len());
    meta["width"] = json!(w);
    meta["height"] = json!(h);
    meta["address"] = json!(address);
    let Some((token, key)) = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT * FROM public.kamille_worker_picture_reserve($1,$2,$3)",
    )
    .bind(pic.id)
    .bind(pic.stamp)
    .bind(&meta)
    .fetch_optional(db)
    .await?
    else {
        return Ok("overridden");
    };
    if files::put(&key, "image/webp", bytes.clone()).await.is_err() {
        return pic.retry(db, "retry", wait).await;
    }
    files::catalog_variants(&key, &bytes, &mut meta).await;
    let stored =
        sqlx::query_scalar::<_, bool>("SELECT public.kamille_worker_picture_save($1,$2,$3,$4)")
            .bind(pic.id)
            .bind(pic.stamp)
            .bind(token)
            .bind(meta)
            .fetch_one(db)
            .await?;
    Ok(if stored { "stored" } else { "overridden" })
}

pub(crate) async fn run(db: PgPool) -> Result<Value> {
    let (keyed, changed) = assign(&db).await?;
    let (lookup, id) = lookup(&db).await?;
    let copy = copy(&db, id).await?;
    Ok(json!({"keyed":keyed,"changed":changed,"lookup":lookup,"copy":copy}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore = "requires the isolated queue-maintenance databases"]
    async fn consume_picture_fixture() {
        let db = std::env::var("KAMILLE_JOBS_DATABASE_URL").unwrap();
        let redis = std::env::var("REDIS_URL").unwrap();
        assert!(db.starts_with("postgres://km_test_worker:") && db.contains("@127.0.0.1:"));
        assert!(redis.starts_with("redis://:") && redis.contains("@127.0.0.1:"));
        let runtime = kamille_api::jobs::start_pictures(true, run)
            .await
            .unwrap()
            .unwrap();
        let conn = bullmq::options::RedisConnectionOptions::new().url(redis);
        let q = kamille_api::jobs::schedules::connect("kamille-pictures", &conn)
            .await
            .unwrap();
        timeout(Duration::from_secs(10), async {
            loop {
                let job = q.get_job("picture-probe").await.unwrap().unwrap();
                if !job.returnvalue().is_empty() {
                    let result: Value = serde_json::from_str(job.returnvalue()).unwrap();
                    assert_eq!(result["lookup"], "waiting");
                    assert_eq!(result["copy"], "idle");
                    assert!(result["keyed"].as_u64().unwrap() > 0);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(75)).await;
            }
        })
        .await
        .unwrap();
        runtime.stop().await;
        q.close().await;
    }

    #[test]
    fn full_image_of_nearest_flavour() {
        let rows = ["Lime", "Lemon drink", "Lemon"].map(|name| {
            json!({
              "code":"01234567","product_name":name,"brands":"Aqua",
              "image_front_url":"https://images.openfoodfacts.org/full.jpg",
              "image_front_small_url":"https://images.openfoodfacts.org/small.jpg"
            })
        });
        let product = best("Aqua lemon", &rows).unwrap();
        assert_eq!(product["name"], "Lemon");
        assert_eq!(
            product["imageUrl"],
            "https://images.openfoodfacts.org/full.jpg"
        );
        assert!(best("Aqua", &rows).is_none());
        assert!(best("Aqua mango", &rows).is_none());
        assert_eq!(
            candidate(&rows[0], Some("00000000")).unwrap()["code"],
            "00000000"
        );
        assert_eq!(backoff(40, 120, 43200), 43200);
    }
    #[tokio::test]
    async fn requires_catalogue_host_and_matching_pixels() {
        for bad in [
            "https://127.0.0.1/",
            "https://images.openfoodfacts.org@localhost/",
            "http://images.openfoodfacts.org/p",
            "https://images.openfoodfacts.org:8443/",
        ] {
            assert_eq!(fetch(bad).await, Err(Problem::Invalid));
        }
        let mut data = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(1600, 80)
            .write_to(&mut data, image::ImageFormat::Png)
            .unwrap();
        let bytes = data.into_inner();
        assert_eq!(
            pixels(bytes.clone(), "image/jpeg").await,
            Err(Problem::Invalid)
        );
        let (webp, w, h) = pixels(bytes, "image/png").await.unwrap();
        assert_eq!((w, h), (800, 40));
        assert_eq!(
            image::guess_format(&webp).unwrap(),
            image::ImageFormat::WebP
        );
    }
}
