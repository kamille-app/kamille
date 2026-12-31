//! Used by the local operator binary. No HTTP routes or privileged service login.
use super::{Caller, Identity, email};
use axum::http::HeaderMap;
use serde_json::json;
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

/// The features that an operator can switch on for one account.
pub const FEATURES: [(&str, &str); 2] = [
    (
        "bowel_movement_tracking",
        "Bowel movement log through connected assistants, with a count on the dashboard",
    ),
    ("google_calendar", "Google Calendar connection"),
];

type Tx<'a> = sqlx::Transaction<'a, sqlx::Postgres>;

/// Lock the account, like sign-in does, and return its id if there is one.
pub(super) async fn find(tx: &mut Tx<'_>, email: &str) -> Result<Option<String>, &'static str> {
    let mut users = sqlx::query_scalar::<_, String>(
        r#"SELECT id FROM public."user" WHERE lower(email)=$1 LIMIT 2 FOR UPDATE"#,
    )
    .bind(email)
    .fetch_all(&mut **tx)
    .await
    .map_err(|_| FAILED)?;
    if users.len() > 1 {
        return Err("More than one account has this email address.");
    }
    Ok(users.pop())
}

async fn account(tx: &mut Tx<'_>, email: &str) -> Result<String, &'static str> {
    find(tx, email)
        .await?
        .ok_or("No account has this email address.")
}

/// Make an account an administrator. Returns whether that changed anything, and
/// the account's name and address, so that a mistyped address is noticed.
pub async fn add_admin(
    auth: &Identity,
    email: &str,
) -> Result<(bool, String, String), &'static str> {
    let email = email::address(email).ok_or("Invalid email address.")?;
    let mut tx = auth.pool.begin().await.map_err(|_| FAILED)?;
    let id = account(&mut tx, &email).await?;
    let changed = set_role(&mut tx, &id, "admin").await?;
    let (name, email) = sqlx::query_as(r#"SELECT name,email FROM public."user" WHERE id=$1"#)
        .bind(&id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| FAILED)?;
    tx.commit().await.map_err(|_| FAILED)?;
    Ok((changed, name, email))
}

/// Make an administrator a regular account again. Returns whether that changed
/// anything. Someone has to stay who can sign in, unless `last` allows otherwise.
pub async fn remove_admin(auth: &Identity, email: &str, last: bool) -> Result<bool, &'static str> {
    let email = email::address(email).ok_or("Invalid email address.")?;
    let mut tx = auth.pool.begin().await.map_err(|_| FAILED)?;
    // Account deletion locks these rows first and in the same order.
    let admins = sqlx::query_as::<_, (String, bool)>(
        r#"SELECT id,disabled_at IS NULL FROM public."user"
           WHERE account_type='admin' ORDER BY id FOR UPDATE"#,
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| FAILED)?;
    let id = account(&mut tx, &email).await?;
    if !admins.iter().any(|(admin, _)| *admin == id) {
        return Ok(false);
    }
    if !last
        && !admins
            .iter()
            .any(|(admin, enabled)| *admin != id && *enabled)
    {
        return Err(
            "No other enabled account is an administrator. Add --last to remove this one anyway. Nothing changed.",
        );
    }
    let changed = set_role(&mut tx, &id, "free").await?;
    tx.commit().await.map_err(|_| FAILED)?;
    Ok(changed)
}

async fn set_role(tx: &mut Tx<'_>, id: &str, role: &str) -> Result<bool, &'static str> {
    sqlx::query(
        r#"UPDATE public."user" SET account_type=$2,updated_at=timezone('utc',now())
           WHERE id=$1 AND account_type<>$2"#,
    )
    .bind(id)
    .bind(role)
    .execute(&mut **tx)
    .await
    .map(|done| done.rows_affected() == 1)
    .map_err(|_| FAILED)
}

/// Switch a feature on or off for an account. Returns whether that changed anything.
/// Google Calendar stays on while it is connected, unless `connected` allows
/// otherwise: the person can disconnect it only while they see it.
pub async fn set_feature(
    auth: &Identity,
    email: &str,
    feature: &str,
    on: bool,
    connected: bool,
) -> Result<bool, &'static str> {
    if !FEATURES.iter().any(|(name, _)| *name == feature) {
        return Err("Unknown feature. See `kamille features list`. Nothing changed.");
    }
    let email = email::address(email).ok_or("Invalid email address.")?;
    let mut tx = auth.pool.begin().await.map_err(|_| FAILED)?;
    let id = account(&mut tx, &email).await?;
    if !on && !connected && feature == "google_calendar" {
        // Connecting takes a share lock on the same row.
        let on = sqlx::query(
            "SELECT FROM public.account_feature_flags WHERE user_id=$1 AND flag=$2 FOR UPDATE",
        )
        .bind(&id)
        .bind(feature)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|_| FAILED)?;
        let calendar = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT FROM public.integration_accounts
               WHERE user_id=$1 AND provider_slug='google-calendar'
                 AND deleted_at IS NULL AND status IN ('connected','error'))",
        )
        .bind(&id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|_| FAILED)?;
        if on.is_some() && calendar {
            return Err(
                "Google Calendar is still connected. Ask the person to disconnect it first, or add --connected to switch it off anyway. Nothing changed.",
            );
        }
    }
    let changed = sqlx::query(if on {
        "INSERT INTO public.account_feature_flags(user_id,flag,enabled_at)
         VALUES($1,$2,now()) ON CONFLICT DO NOTHING"
    } else {
        "DELETE FROM public.account_feature_flags WHERE user_id=$1 AND flag=$2"
    })
    .bind(&id)
    .bind(feature)
    .execute(&mut *tx)
    .await
    .map_err(|_| FAILED)?
    .rows_affected();
    tx.commit().await.map_err(|_| FAILED)?;
    Ok(changed == 1)
}

/// The names of the features that are on for an account.
pub async fn features(auth: &Identity, email: &str) -> Result<Vec<String>, &'static str> {
    let email = email::address(email).ok_or("Invalid email address.")?;
    let mut tx = auth.pool.begin().await.map_err(|_| FAILED)?;
    let id = account(&mut tx, &email).await?;
    sqlx::query_scalar(
        "SELECT flag FROM public.account_feature_flags WHERE user_id=$1 ORDER BY flag",
    )
    .bind(&id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|_| FAILED)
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
    // Take the same lock as sign-in before changing credentials or revoking sessions.
    let id = &account(&mut tx, &email).await?;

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
fn features_match_the_names_in_the_database() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../migrations");
    let mut used = std::collections::BTreeSet::new();
    for file in std::fs::read_dir(folder).unwrap() {
        let sql = std::fs::read_to_string(file.unwrap().path())
            .unwrap()
            .replace(' ', "");
        for (_, rest) in sql
            .match_indices("flag='")
            .map(|(at, name)| sql.split_at(at + name.len()))
        {
            used.insert(rest.split('\'').next().unwrap().to_owned());
        }
    }
    assert!(used.iter().eq(FEATURES.iter().map(|(name, _)| name)));
}

#[test]
fn only_explicit_modes_override_the_default() {
    assert_eq!(registration_policy(None), Ok(true));
    assert_eq!(registration_policy(Some("open")), Ok(true));
    assert_eq!(registration_policy(Some("closed")), Ok(false));
    assert!(registration_policy(Some("")).is_err());
    assert!(registration_policy(Some("clsoed")).is_err());
}
