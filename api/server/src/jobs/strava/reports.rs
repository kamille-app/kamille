//! An unsigned report alone must never trigger erasure. Check the credential
//! directly and condition any write on the exact report and token generation.
use super::*;
use crate::identity::{Delivery, notification_email};
async fn report(db: &PgPool, id: Uuid, op: &str, v: &Value) -> Result<Option<Value>> {
    Ok(
        sqlx::query_scalar("SELECT public.kamille_worker_strava_report($1,$2,$3)")
            .bind(id)
            .bind(op)
            .bind(v)
            .fetch_one(db)
            .await?,
    )
}
fn ended(v: &Value) -> bool {
    let Some(errors) = v["errors"].as_array() else {
        return false;
    };
    let mut lost = false;
    for e in errors {
        let lower = |key: &str| text(&e[key]).unwrap_or_default().to_ascii_lowercase();
        let resource = lower("resource");
        let field = lower("field");
        if matches!(resource.as_str(), "client" | "application")
            || matches!(field.as_str(), "client_id" | "client_secret")
        {
            return false;
        }
        lost |= matches!(resource.as_str(), "athlete" | "accesstoken")
            && field == "access_token"
            && lower("code") == "invalid";
    }
    lost
}
async fn probe(db: &PgPool, api: &Provider, id: Uuid) -> Result<()> {
    let Some(mut v) = report(db, id, "probe", &Value::Null).await? else {
        return Ok(());
    };
    let open = |cipher: &str, nonce: &str| -> Result<String> {
        api.key
            .open(
                text(&v[cipher]).ok_or(Error::Failed)?,
                text(&v[nonce]).ok_or(Error::Failed)?,
            )
            .ok_or(Error::Failed)
    };
    if v["fresh"] == true && v["access"].is_string() && v["original"].is_string() {
        let access = open("access", "original")?;
        quota::count();
        let res = api
            .client
            .get(format!("{}/api/v3/athlete", api.base))
            .bearer_auth(access)
            .send()
            .await?;
        quota::sample(res.headers());
        let op = match res.status().as_u16() {
            200..=299 => {
                read(res).await?;
                "works"
            }
            401 => {
                if !ended(&read(res).await?) {
                    return Err(Error::Failed);
                }
                "ended"
            }
            429 => return Err(Error::Rate),
            _ => return Err(Error::Failed),
        };
        report(db, id, op, &v).await?;
        return Ok(());
    }
    if v["refresh"].is_string() && v["nonce"].is_string() {
        let token = open("refresh", "nonce")?;
        match api.refresh(&token).await {
            Ok(t) => {
                v["new"] = api.seal(&t)?;
                report(db, id, "works", &v).await?;
                return Ok(());
            }
            Err(Error::Auth) => (),
            Err(e) => return Err(e),
        }
    }
    if let Some(warning) = report(db, id, "refused", &v).await?
        && warning["warn"] == true
    {
        if let Some(to) = text(&warning["to"]) {
            let day = (Utc::now() + chrono::Days::new(6)).format("%B %-d");
            let message = format!(
                "Kamille could not verify your Strava connection. Reconnect before {day} to keep your imported Strava activities and photos. If access stays disconnected, Kamille will remove the copies it holds."
            );
            if notification_email(
                to,
                "Reconnect Strava to keep your workouts",
                &message,
                "View connections",
                &format!("{}/dashboard/integrations", crate::origin::public()),
            )
            .await
                != Delivery::Sent
            {
                return Err(Error::Failed);
            }
        }
        report(db, id, "warned", &v).await?;
    }
    Ok(())
}
pub(super) async fn check(db: &PgPool, api: &Provider) -> Result<()> {
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT * FROM public.kamille_worker_strava_reports()")
        .fetch_all(db)
        .await?;
    let mut errors = 0;
    for id in ids {
        if !quota::room(80) || errors >= 3 {
            break;
        }
        match probe(db, api, id).await {
            Ok(()) => errors = 0,
            Err(Error::Rate) => break,
            Err(_) => {
                errors += 1;
                tracing::warn!("Strava revocation check deferred")
            }
        }
    }
    Ok(())
}
#[test]
fn only_invalid_athlete_access_proves_revocation() {
    let fault = json!({"resource":"Athlete","field":"access_token","code":"invalid"});
    assert!(ended(&json!({"errors":[fault]})));
    for body in [
        json!({"errors":[fault,{"resource":"application"}]}),
        json!({"message":"unauthorized"}),
        json!({"errors":[{"field":"refresh_token","resource":"RefreshToken","code":"invalid"}]}),
    ] {
        assert!(!ended(&body));
    }
}
