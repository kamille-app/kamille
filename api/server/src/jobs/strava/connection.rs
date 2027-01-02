use super::*;
use kamille_platform::{
    connections::waits_until,
    database::scalar,
    jobs::ends::{Recorded, connect},
};

fn grant(key: &Key, j: &Value) -> Option<String> {
    let raw = key.open(j["cipher"].as_str()?, j["nonce"].as_str()?)?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    if j["operation"] != "link"
        || v["operation"] != "link"
        || v["provider"] != "strava"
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
            .post(format!("{}/oauth/token", api.base))
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("client_id", &api.id),
                ("client_secret", &api.secret),
            ])
            .send()
            .await?
            .error_for_status()?,
    )
    .await?;
    let mut stored = api.seal(&t)?;
    let athlete = t["athlete"]["id"]
        .as_u64()
        .filter(|n| *n > 0)
        .ok_or(Error::Failed)?;
    stored["profile"] = json!(athlete.to_string());
    Ok(stored)
}
async fn replaced(db: &PgPool, api: &Provider, v: &Value) -> Result<()> {
    let mut tx = db.begin().await?;
    let allowed: bool = scalar("SELECT public.kamille_worker_strava_may_revoke($1)")
        .bind(text(&v["athlete"]))
        .fetch_one(&mut *tx)
        .await?;
    if !allowed {
        return Ok(());
    }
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
        .post(format!("{}/oauth/deauthorize", api.base))
        .bearer_auth(token)
        .timeout(Duration::from_secs(8))
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}
async fn consume(db: &PgPool) -> Result<bool> {
    let claim = scalar::<Option<Value>>("SELECT public.kamille_worker_strava_claim_link()");
    let Some(j) = claim.fetch_one(db).await? else {
        return Ok(false);
    };
    let until = waits_until(text(&j["cipher"]), text(&j["nonce"]));
    let api = configured().ok().flatten();
    let id: Uuid = serde_json::from_value(j["id"].clone()).map_err(|_| Error::Failed)?;
    let data = match &api {
        Some(api) if j["operation"] == "link" => exchange(api, &j).await.unwrap_or_default(),
        _ => Value::Null,
    };
    let old = connect("Strava", until, || {
        scalar::<Option<Value>>("SELECT public.kamille_worker_strava_link($1,$2)")
            .bind(id)
            .bind(&data)
            .fetch_one(db)
    })
    .await;
    if old == Recorded::Perhaps {
        // Its answer had the tokens of an account that was there before, if there was one.
        tracing::warn!("Strava may still give access to an account that is not connected here");
    }
    if let (Some(api), Recorded::Done(old)) = (api, old)
        && old["athlete"].is_string()
        && !matches!(
            tokio::time::timeout(Duration::from_secs(14), replaced(db, &api, &old)).await,
            Ok(Ok(()))
        )
    {
        tracing::warn!("Strava access removal could not be confirmed after local erasure");
    }
    Ok(true)
}
pub(in crate::jobs) async fn drain(db: &PgPool) -> std::result::Result<bool, ()> {
    consume(db).await.map_err(|_| ())
}
