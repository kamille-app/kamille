//! An unsigned report alone must never trigger erasure. Check the credential
//! directly and condition any write on the exact report and token generation.
use super::*;
use crate::identity::Delivery;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use tokio::time::Instant;

/// No other check begins after this time, because every scheduled job waits for this one. While
/// the database fails, the last check can take 99 seconds more: a save must not be cut off. The
/// other reports wait for the next poll.
const PASS: Duration = Duration::from_secs(30);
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
/// One try to save the tokens of a check, which also ends the report. `old` and `new` are the
/// `iv` of the two access tokens.
async fn renew(
    db: PgPool,
    id: Uuid,
    first: bool,
    v: Value,
    old: String,
    new: String,
) -> Result<Saved> {
    if report(&db, id, "works", &v).await?.is_some() {
        return Ok(Saved::Done);
    }
    Ok(match report(&db, id, "probe", &Value::Null).await? {
        Some(stored) => Saved::compare(text(&stored["original"]), &old, &new),
        // There is no report any more, and so the database does not tell its tokens. Something
        // else has ended it, or an earlier try that has saved these.
        None if first => Saved::Lost,
        None => Saved::Done,
    })
}
async fn probe(db: &PgPool, api: &Provider, id: Uuid, saves: &mut Saves) -> Result<()> {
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
                let old = text(&v["original"]).unwrap_or_default().to_owned();
                let new = text(&v["new"]["iv"]).ok_or(Error::Failed)?.to_owned();
                let (db, tried) = (db.clone(), AtomicBool::new(false));
                let attempt = move |_| {
                    let (v, old, new) = (v.clone(), old.clone(), new.clone());
                    renew(db.clone(), id, !tried.swap(true, Relaxed), v, old, new)
                };
                // This check is over either way. The log says if the tokens are lost.
                saves.save("Strava", None, attempt).await?;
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
    pass(ids, |id| async move {
        probe(db, api, id, &mut Saves::of(id)).await
    })
    .await;
    Ok(())
}
/// Checks one after the other, for as long as there is time and they work.
async fn pass<F>(ids: Vec<Uuid>, mut check: impl FnMut(Uuid) -> F)
where
    F: Future<Output = Result<()>>,
{
    let mut errors = 0;
    let begin = Instant::now();
    for id in ids {
        if !quota::room(80) || errors >= 3 || begin.elapsed() >= PASS {
            break;
        }
        match check(id).await {
            Ok(()) => errors = 0,
            Err(Error::Rate) => break,
            Err(_) => {
                errors += 1;
                tracing::warn!("Strava revocation check deferred")
            }
        }
    }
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
/// Each check takes so many seconds and ends like this. Gives how many began, and how many
/// seconds the pass took.
#[cfg(test)]
async fn passed(checks: &[(u64, Result<()>)]) -> (usize, u64) {
    let (begin, mut began) = (Instant::now(), 0);
    let ids = vec![Uuid::nil(); checks.len()];
    let check = |_| {
        let (seconds, result) = checks[began];
        began += 1;
        async move {
            tokio::time::sleep(Duration::from_secs(seconds)).await;
            result
        }
    };
    pass(ids, check).await;
    (began, begin.elapsed().as_secs())
}
#[tokio::test(start_paused = true)]
async fn a_pass_begins_no_check_after_its_time() {
    assert_eq!(passed(&[(0, Ok(())); 80]).await, (80, 0));
    assert_eq!(passed(&[(10, Ok(())); 5]).await, (3, 30));
    // What has begun is not cut off.
    assert_eq!(passed(&[(99, Err(Error::Failed)); 2]).await, (1, 99));
}
#[tokio::test(start_paused = true)]
async fn a_pass_ends_after_three_errors_in_a_row() {
    let (works, fails) = ((0, Ok(())), (0, Err(Error::Failed)));
    assert_eq!(passed(&[fails; 5]).await.0, 3);
    assert_eq!(passed(&[fails, fails, works, fails, fails]).await.0, 5);
    assert_eq!(passed(&[works, (0, Err(Error::Rate)), works]).await.0, 2);
}
