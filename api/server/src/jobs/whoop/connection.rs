use super::*;
use std::{
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::SystemTime,
};

fn grant(key: &Key, j: &Value) -> Option<String> {
    let raw = key.open(j["cipher"].as_str()?, j["nonce"].as_str()?)?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    if j["operation"] != "link"
        || v["operation"] != "link"
        || v["provider"] != "whoop"
        || v["id"] != j["id"]
        || v["user"] != j["user"]
    {
        return None;
    }
    text(&v["data"]["code"])
        .filter(|s| s.encode_utf16().count() <= 2048 && !s.chars().any(char::is_control))
        .map(String::from)
}
async fn exchange(api: &Provider, j: &Value) -> Result<Value> {
    let code = grant(&api.key, j).ok_or(Error::Auth)?;
    let t = read(
        api.client
            .post(format!("{}/oauth/oauth2/token", api.base))
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("client_id", &api.id),
                ("client_secret", &api.secret),
                ("redirect_uri", crate::origin::callback("whoop").as_str()),
            ])
            .send()
            .await?
            .error_for_status()?,
    )
    .await?;
    let mut stored = api.seal(&t)?;
    let profile = read(
        api.client
            .get(format!("{}/developer/v2/user/profile/basic", api.base))
            .bearer_auth(text(&t["access_token"]).ok_or(Error::Auth)?)
            .send()
            .await?
            .error_for_status()?,
    )
    .await?;
    let id = &profile["user_id"];
    stored["profile"] = json!(if id.is_number() {
        id.to_string()
    } else {
        text(id).ok_or(Error::Auth)?.to_owned()
    });
    Ok(stored)
}
async fn replaced(api: &Provider, v: &Value) -> Result<()> {
    let open = |k: &str, iv: &str| {
        api.key
            .open(
                text(&v[k]).ok_or(Error::Failed)?,
                text(&v[iv]).ok_or(Error::Failed)?,
            )
            .ok_or(Error::Failed)
    };
    let token = if v["fresh"] == true {
        open("access", "iv")?
    } else {
        let t = api.refresh(&open("refresh", "nonce")?).await?;
        text(&t["access_token"]).ok_or(Error::Auth)?.to_owned()
    };
    api.client
        .delete(format!("{}/developer/v2/user/access", api.base))
        .bearer_auth(token)
        .timeout(Duration::from_secs(8))
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}
/// Whether this process has looked once if there are keys that nobody can use any more.
static TIDY: AtomicBool = AtomicBool::new(false);
pub(super) async fn drain(db: &PgPool, link: bool) -> Result<bool> {
    if link {
        disconnect::due(db).await;
        if !TIDY.load(Relaxed) {
            if settings::credentials("whoop").is_none() || Key::load().is_none() {
                disconnect::forget_all(db).await?;
            }
            TIDY.store(true, Relaxed);
        }
    }
    let sql = if link {
        "SELECT public.kamille_worker_whoop_claim_link()"
    } else {
        "SELECT public.kamille_worker_whoop_request()"
    };
    let Some(j) = sqlx::query_scalar::<_, Option<Value>>(sql)
        .fetch_one(db)
        .await?
    else {
        return Ok(false);
    };
    let api = configured().ok().flatten();
    if !link {
        if j["grant"].is_null() {
            return Ok(true);
        }
        let account = serde_json::from_value(j["account"].clone()).map_err(|_| Error::Failed)?;
        let Some(api) = api else {
            let mut data = j["grant"].clone();
            data["code"] = json!("failed");
            let run = serde_json::from_value(data["run"].clone()).map_err(|_| Error::Failed)?;
            end(db, account, "error", data, &Saves::none(run)).await?;
            return Ok(true);
        };
        execute(db, &api, account, &j["grant"], None).await.1?;
        return Ok(true);
    }
    let id: Uuid = serde_json::from_value(j["id"].clone()).map_err(|_| Error::Failed)?;
    let data = match &api {
        Some(api) if j["operation"] == "link" => exchange(api, &j).await.unwrap_or_default(),
        _ => Value::Null,
    };
    let now = SystemTime::now();
    let extra =
        sqlx::query_scalar::<_, Option<Value>>("SELECT public.kamille_worker_whoop_link($1,$2)")
            .bind(id)
            .bind(data)
            .fetch_one(db)
            .await?;
    let Some(extra) = extra else {
        return Ok(true);
    };
    if let Some(mark) = text(&extra["mark"]) {
        let account =
            serde_json::from_value(extra["account"].clone()).map_err(|_| Error::Failed)?;
        disconnect::begin(account, mark, now);
        match &api {
            Some(api) => disconnect::finish(db, api, account, mark.into()).await,
            None => disconnect::forget(db, (account, mark.into()), Saves::none(account)).await,
        }
    } else if let Some(api) = &api
        && extra["refresh"].is_string()
        && replaced(api, &extra).await.is_err()
    {
        tracing::warn!("Could not revoke previous WHOOP authorization")
    }
    Ok(true)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packet_binds_ticket_and_user() {
        let key = Key::parse("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=").unwrap();
        let (cipher,nonce)=key.seal(&json!({"user":"u","id":"j","provider":"whoop","operation":"link","data":{"code":"ok"}}).to_string()).unwrap();
        let mut claim =
            json!({"user":"u","id":"j","operation":"link","cipher":cipher,"nonce":nonce});
        assert_eq!(grant(&key, &claim).as_deref(), Some("ok"));
        claim["id"] = json!("other");
        assert!(grant(&key, &claim).is_none());
        claim["id"] = json!("j");
        claim["user"] = json!("other");
        assert!(grant(&key, &claim).is_none());
    }
}
