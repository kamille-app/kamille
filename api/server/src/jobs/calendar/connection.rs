//! Calendar authorization only. This is separate from sign-in. The packet
//! authenticated by the API binds the job, user, provider and operation.
use super::{Error, Google, Key, PgPool, Uuid, Value, json, run_one};
use chrono::Utc;
use kamille_platform::database::PREPARE;
use std::time::Duration;

fn packet(key: &Key, claim: &Value) -> Option<Value> {
    let raw = key.open(claim["cipher"].as_str()?, claim["nonce"].as_str()?)?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    if v["id"] != claim["id"]
        || v["user"] != claim["user"]
        || v["provider"] != "google-calendar"
        || v["operation"] != "link"
        || claim["operation"] != "link"
    {
        return None;
    }
    let code = v["data"]["code"].as_str()?;
    let verifier = v["data"]["verifier"].as_str()?;
    if code.is_empty()
        || code.encode_utf16().count() > 2048
        || code.chars().any(char::is_control)
        || verifier.len() != 43
        || !verifier
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return None;
    }
    Some(v["data"].clone())
}

pub(super) async fn exchange(
    key: &Key,
    google: &Google,
    claim: &Value,
) -> Result<Value, &'static str> {
    let data = packet(key, claim).ok_or("failed")?;
    let reply = google
        .exchange(
            data["code"].as_str().unwrap(),
            data["verifier"].as_str().unwrap(),
        )
        .await
        .map_err(|_| "failed")?;
    let scopes = reply["scope"]
        .as_str()
        .unwrap_or_default()
        .split_ascii_whitespace()
        .collect::<Vec<_>>();
    if ![
        "https://www.googleapis.com/auth/calendar.calendarlist.readonly",
        "https://www.googleapis.com/auth/calendar.events.readonly",
    ]
    .iter()
    .all(|s| scopes.contains(s))
    {
        return Err("google-calendar-scopes");
    }
    let refresh = reply["refresh_token"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("google-calendar-refresh")?;
    let access = reply["access_token"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("failed")?;
    let seconds = reply["expires_in"]
        .as_f64()
        .filter(|s| *s > 0. && *s <= 86400.)
        .ok_or("failed")?;
    let sources = google
        .list(access, None, Utc::now().date_naive())
        .await
        .map_err(|e| {
            if e == Error::Disabled {
                "google-calendar-api"
            } else {
                "failed"
            }
        })?;
    if !sources
        .as_array()
        .is_some_and(|rows| rows.iter().filter(|r| r["is_primary"] == true).count() == 1)
    {
        return Err("failed");
    }
    let (enc, iv) = key.seal(access).ok_or("failed")?;
    let (rotated, nonce) = key.seal(refresh).ok_or("failed")?;
    Ok(
        json!({"access":enc,"iv":iv,"refresh":rotated,"nonce":nonce,"type":reply["token_type"].as_str().unwrap_or("Bearer"),
   "scopes":scopes,"seconds":seconds,"sources":sources}),
    )
}

/// The stored grant of a connected calendar, read before it is deleted. The sync
/// that this starts is rolled back, so it leaves nothing behind.
async fn stored(db: &PgPool, reader: &PgPool, user: &str) -> Result<Option<Value>, sqlx::Error> {
    let account = sqlx::query_as::<_, (Uuid, bool)>(
        "SELECT id,status='connected' FROM public.kamille_api_account_directory
         WHERE user_id=$1 AND provider_slug='google-calendar' AND status IN ('connected','error')",
    )
    .bind(user)
    .persistent(*PREPARE)
    .fetch_optional(reader)
    .await?;
    let Some((account, connected)) = account else {
        return Ok(None);
    };
    // Only one sync runs at a time. Give one that is running a moment to finish.
    // A connection that has to be renewed cannot be read.
    for attempt in 0..if connected { 8 } else { 0 } {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        let mut tx = db.begin().await?;
        let grant: Option<Value> =
            sqlx::query_scalar("SELECT public.kamille_worker_calendar_start($1)")
                .bind(account)
                .persistent(*PREPARE)
                .fetch_one(&mut *tx)
                .await?;
        tx.rollback().await?;
        if grant.is_some() {
            return Ok(grant);
        }
    }
    Err(sqlx::Error::RowNotFound)
}

async fn revoke(google: Option<&Google>, key: Option<&Key>, grant: &Value) -> Option<()> {
    let refresh = key?.open(grant["refresh"].as_str()?, grant["nonce"].as_str()?)?;
    google?.revoke(&refresh).await.ok()
}

/// Disconnect here first. Google is told afterwards, so that it can neither
/// delay nor prevent a disconnection or an account deletion.
async fn unlink(
    db: &PgPool,
    reader: &PgPool,
    google: Option<&Google>,
    key: Option<&Key>,
    claim: &Value,
) -> Result<(), ()> {
    let id: Uuid = serde_json::from_value(claim["id"].clone()).map_err(|_| ())?;
    let grant = stored(db, reader, claim["user"].as_str().ok_or(())?).await;
    let done = finish(db, id, "ok", json!({})).await?.is_some();
    let told = match &grant {
        Ok(None) => return Ok(()),
        Ok(Some(grant)) if done => revoke(google, key, grant).await,
        _ => None,
    };
    if told.is_none() {
        tracing::warn!("Google Calendar revoke could not be confirmed after local disconnect");
    }
    Ok(())
}

async fn finish(db: &PgPool, id: Uuid, code: &str, payload: Value) -> Result<Option<Value>, ()> {
    sqlx::query_scalar("SELECT public.kamille_worker_calendar_link($1,$2,$3)")
        .bind(id)
        .bind(code)
        .bind(payload)
        .fetch_one(db)
        .await
        .map_err(|_| ())
}

pub(in crate::jobs) async fn drain(db: &PgPool, reader: &PgPool) -> Result<bool, ()> {
    drain_with(db, reader, Google::configured().ok().flatten()).await
}

pub(super) async fn drain_with(
    db: &PgPool,
    reader: &PgPool,
    google: Option<Google>,
) -> Result<bool, ()> {
    let Some(claim) = sqlx::query_scalar::<_, Option<Value>>(
        "SELECT public.kamille_worker_calendar_claim_link()",
    )
    .fetch_one(db)
    .await
    .map_err(|_| ())?
    else {
        return Ok(false);
    };
    let id: Uuid = serde_json::from_value(claim["id"].clone()).map_err(|_| ())?;
    let key = Key::load();
    if claim["operation"] == "unlink" {
        unlink(db, reader, google.as_ref(), key.as_ref(), &claim).await?;
        return Ok(true);
    }
    let result = match (claim["operation"].as_str(), &key, &google) {
        (Some("link"), Some(key), Some(google)) => {
            tokio::time::timeout(Duration::from_secs(28), exchange(key, google, &claim))
                .await
                .unwrap_or(Err("failed"))
        }
        _ => Err("failed"),
    };
    let (code, payload) = match result {
        Ok(body) => ("ok", body),
        Err(code) => (code, json!({})),
    };
    let outcome = finish(db, id, code, payload).await?;
    if let (Some(job), Some(google), Some(key)) = (outcome, google, key)
        && job["grant"].is_object()
    {
        let account = serde_json::from_value(job["account"].clone()).map_err(|_| ())?;
        let grant = job["grant"].clone();
        let run = serde_json::from_value(grant["run"].clone()).map_err(|_| ())?;
        // The API can return as soon as the transaction above commits.
        let _ = run_one(db, &google, &key, account, run, grant).await;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_callback_cannot_be_reassigned() {
        let key = Key::parse("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=").unwrap();
        let data = json!({"code":"once","verifier":"x".repeat(43)});
        let (cipher,nonce)=key.seal(&json!({"user":"one","id":"abc","provider":"google-calendar","operation":"link","data":data}).to_string()).unwrap();
        let claim =
            json!({"id":"abc","user":"one","cipher":cipher,"nonce":nonce,"operation":"link"});
        assert_eq!(packet(&key, &claim), Some(data));
        for k in ["user", "id", "operation", "nonce"] {
            let mut other = claim.clone();
            other[k] = json!("another");
            assert!(packet(&key, &other).is_none());
        }
    }
}
