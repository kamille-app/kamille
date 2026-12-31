//! Used by the local operator binary. No HTTP routes or privileged service login.
use super::{Caller, Identity, email};
use axum::http::HeaderMap;
use serde_json::json;
use sqlx::{Postgres, Transaction};
use std::env;

fn registration_policy(value: Option<&str>) -> Result<bool, &'static str> {
    match value {
        None | Some("open") => Ok(true),
        Some("closed") => Ok(false),
        _ => Err("KAMILLE_REGISTRATION must be open or closed"),
    }
}

pub fn registration_from_env() -> Result<bool, &'static str> {
    match env::var("KAMILLE_REGISTRATION") {
        Err(env::VarError::NotPresent) => registration_policy(None),
        Err(_) => Err("Invalid KAMILLE_REGISTRATION"),
        Ok(value) => registration_policy(Some(&value)),
    }
}

const FAILED: &str = "Account update failed. Check the database, migrations and permissions.";

pub async fn create(
    auth: &Identity,
    email: &str,
    username: &str,
    first: &str,
    last: &str,
    password: &str,
) -> Result<(), &'static str> {
    let email = email::address(email).ok_or("Invalid email address.")?;
    let body = json!({"username":username,"firstName":first,"lastName":last,"password":password});
    let signup = email::codes::signup_input(&body)?;
    let mut slot = auth.hash_slot(Caller::Known).await.map_err(|_| FAILED)?;
    let hash = slot.hash(signup.password).await.map_err(|_| FAILED)?;
    drop(slot);
    let mut tx = auth.pool.begin().await.map_err(|_| FAILED)?;
    email::codes::create_account(&mut tx, &email, signup, &hash)
        .await
        .map_err(|_| FAILED)?
        .ok_or("Email address or username is already taken.")?;
    tx.commit().await.map_err(|_| FAILED)
}

/// Find one account and take the same lock as sign-in.
pub(crate) async fn lock(
    tx: &mut Transaction<'_, Postgres>,
    email: &str,
) -> Result<String, &'static str> {
    let email = email::address(email).ok_or("Invalid email address.")?;
    let users = sqlx::query_scalar::<_, String>(
        r#"SELECT id FROM public."user" WHERE lower(email)=$1 LIMIT 2 FOR UPDATE"#,
    )
    .bind(&email)
    .fetch_all(&mut **tx)
    .await
    .map_err(|_| FAILED)?;
    let [id] = users.as_slice() else {
        return Err("Expected exactly one account for this email address.");
    };
    Ok(id.clone())
}

/// An invented person for the demo data. Nobody can sign in as them: the
/// stored password is not a hash, and the address cannot receive a reset link.
pub(crate) async fn create_demo_person(
    tx: &mut Transaction<'_, Postgres>,
    email: &str,
    username: &str,
    first: &str,
    last: &str,
) -> Result<String, &'static str> {
    let body = json!({"username":username,"firstName":first,"lastName":last,"password":"not a real password"});
    let signup = email::codes::signup_input(&body)?;
    let id = email::codes::create_account(tx, email, signup, "nobody can sign in")
        .await
        .map_err(|_| FAILED)?
        .ok_or("A demo friend already exists.")?;
    // Notification mail goes only to verified addresses.
    sqlx::query(r#"UPDATE public."user" SET email_verified=false WHERE id=$1"#)
        .bind(&id)
        .execute(&mut **tx)
        .await
        .map_err(|_| FAILED)?;
    Ok(id)
}

pub enum Change<'a> {
    Enable,
    Disable,
    ResetPassword(&'a str),
}

pub async fn change(auth: &Identity, email: &str, change: Change<'_>) -> Result<(), &'static str> {
    let email = email::address(email).ok_or("Invalid email address.")?;
    let hash = match change {
        Change::ResetPassword(password) => {
            if !(8..=128).contains(&password.encode_utf16().count()) {
                return Err("Use a password of 8 to 128 characters.");
            }
            let mut slot = auth.hash_slot(Caller::Known).await.map_err(|_| FAILED)?;
            Some(slot.hash(password).await.map_err(|_| FAILED)?)
        }
        _ => None,
    };
    let mut tx = auth.pool.begin().await.map_err(|_| FAILED)?;
    // Lock before changing credentials or revoking sessions.
    let id = &lock(&mut tx, &email).await?;

    if let Some(hash) = hash {
        let changed = sqlx::query(
            "UPDATE public.account SET password=$2,updated_at=timezone('utc',now())
             WHERE user_id=$1 AND provider_id='credential'",
        )
        .bind(id)
        .bind(&hash)
        .execute(&mut *tx)
        .await
        .map_err(|_| FAILED)?;
        match changed.rows_affected() {
            0 => email::add_credential(&mut tx, id, &hash)
                .await
                .map_err(|_| FAILED)?,
            1 => (),
            _ => return Err("Multiple credentials found. Password unchanged."),
        }
    } else {
        sqlx::query(
            r#"UPDATE public."user"
               SET disabled_at=CASE WHEN $2 THEN coalesce(disabled_at,timezone('utc',now())) END,
                   updated_at=timezone('utc',now())
               WHERE id=$1"#,
        )
        .bind(id)
        .bind(matches!(change, Change::Disable))
        .execute(&mut *tx)
        .await
        .map_err(|_| FAILED)?;
    }
    if !matches!(change, Change::Enable) {
        auth.revoke_access(&mut tx, id, &email)
            .await
            .map_err(|_| FAILED)?;
        auth.forget_devices(&mut tx, id, &HeaderMap::new())
            .await
            .map_err(|_| FAILED)?;
    }
    tx.commit().await.map_err(|_| FAILED)
}

#[test]
fn only_explicit_modes_override_the_default() {
    assert_eq!(registration_policy(None), Ok(true));
    assert_eq!(registration_policy(Some("open")), Ok(true));
    assert_eq!(registration_policy(Some("closed")), Ok(false));
    assert!(registration_policy(Some("")).is_err());
    assert!(registration_policy(Some("clsoed")).is_err());
}
