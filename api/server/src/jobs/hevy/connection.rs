//! The API encrypted the request for exactly one user, operation and ticket.
//! Discard the packet on claim and store only a fresh encryption of the key.
use super::*;
use kamille_platform::outside;

fn grant(key: &Key, job: &Value) -> Option<String> {
    let raw = key.open(job["cipher"].as_str()?, job["nonce"].as_str()?)?;
    let packet: Value = serde_json::from_str(&raw).ok()?;
    if packet["provider"] != "hevy"
        || packet["operation"] != "link"
        || job["operation"] != "link"
        || packet["user"] != job["user"]
        || packet["id"] != job["id"]
    {
        return None;
    }
    packet["data"]["code"]
        .as_str()
        .filter(|s| {
            !s.is_empty() && s.encode_utf16().count() <= 200 && !s.chars().any(char::is_control)
        })
        .map(String::from)
}
async fn verify(key: &Key, job: &Value, base: &str) -> Option<Value> {
    let secret = grant(key, job)?;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .retry(reqwest::retry::never())
        .build()
        .ok()?;
    for attempt in 0..2 {
        match request(
            &client,
            base,
            &secret,
            Method::GET,
            "/v1/workouts?page=1&pageSize=1",
            None,
        )
        .await
        {
            Ok(_) => {
                let (access, iv) = key.seal(&secret)?;
                return Some(json!({"result":"ok","access":access,"iv":iv}));
            }
            Err(Failure::Refused(401 | 403)) => return Some(json!({"result":"invalid"})),
            Err(Failure::Refused(_)) => break,
            Err(_) if attempt == 0 => tokio::time::sleep(Duration::from_millis(300)).await,
            Err(_) => break,
        }
    }
    Some(json!({"result":"unavailable"}))
}
pub(in crate::jobs) async fn drain(db: &PgPool) -> Result<bool, ()> {
    let Some(job) =
        sqlx::query_scalar::<_, Option<Value>>("SELECT public.kamille_worker_hevy_claim_link()")
            .fetch_one(db)
            .await
            .map_err(|_| ())?
    else {
        return Ok(false);
    };
    let ticket = serde_json::from_value::<Uuid>(job["id"].clone()).map_err(|_| ())?;
    let answer = if job["operation"] == "drain" {
        let actor = job["user"].as_str().ok_or(())?;
        let url = std::env::var("REDIS_URL").map_err(|_| ())?;
        crate::jobs::effects::hevy_drain(actor, &url)
            .await
            .ok()
            .map(|_| json!({"result":"ok"}))
    } else {
        verify(
            &Key::load().ok_or(())?,
            &job,
            outside::service("https://api.hevyapp.com"),
        )
        .await
    };
    let saved: bool = sqlx::query_scalar("SELECT public.kamille_worker_hevy_link($1,$2)")
        .bind(ticket)
        .bind(answer.unwrap_or_else(|| json!({"result":"failed"})))
        .fetch_one(db)
        .await
        .map_err(|_| ())?;
    Ok(saved)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn key_is_checked_before_storage() {
        use axum::{
            Json, Router,
            http::{HeaderMap, StatusCode},
            routing::get,
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new().route(
            "/v1/workouts",
            get(|h: HeaderMap| async move {
                match h["api-key"].to_str().unwrap() {
                    "good" => Ok(Json(json!({"workouts":[]}))),
                    "bad" => Err(StatusCode::UNAUTHORIZED),
                    _ => Err(StatusCode::TOO_MANY_REQUESTS),
                }
            }),
        );
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let key = Key::parse("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=").unwrap();
        for (code, expected) in [("good", "ok"), ("bad", "invalid"), ("slow", "unavailable")] {
            let mut job = json!({"id":"a","user":"alice","provider":"hevy","operation":"link","data":{"code":code}});
            let (cipher, nonce) = key.seal(&job.to_string()).unwrap();
            job.as_object_mut().unwrap().remove("data");
            job["cipher"] = json!(cipher);
            job["nonce"] = json!(nonce);
            let reply = verify(&key, &job, &base).await.unwrap();
            assert_eq!(reply["result"], expected);
            if expected == "ok" {
                assert_eq!(
                    key.open(
                        reply["access"].as_str().unwrap(),
                        reply["iv"].as_str().unwrap()
                    )
                    .as_deref(),
                    Some(code)
                );
            } else {
                assert!(reply.get("access").is_none());
            }
            job["user"] = json!("bob");
            assert!(grant(&key, &job).is_none());
        }
        server.abort();
    }
}
