//! Accounts for `kamille demo-seed`. No route and no server process uses this.
use super::email;
use serde_json::json;
use sqlx::{Postgres, Transaction};

const FAILED: &str = "Database operation failed. Check the migration login and schema.";

/// Find one account and take the same lock as sign-in and account deletion.
pub(crate) async fn find(
    tx: &mut Transaction<'_, Postgres>,
    email: &str,
) -> Result<Option<String>, &'static str> {
    let email = email::address(email).ok_or("Invalid email address.")?;
    let mut users = sqlx::query_scalar::<_, String>(
        r#"SELECT id FROM public."user" WHERE lower(email)=$1 LIMIT 2 FOR UPDATE"#,
    )
    .bind(&email)
    .fetch_all(&mut **tx)
    .await
    .map_err(|_| FAILED)?;
    if users.len() > 1 {
        return Err("More than one account has this email address.");
    }
    Ok(users.pop())
}

/// Create an invented friend as a sign-up does, with a private profile. Nobody
/// can sign in as them: the stored password is not a hash, and the address
/// cannot receive a link to set another one.
pub(crate) async fn create(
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
        .ok_or("An invented friend of this account exists already.")?;
    // Written directly, because accounts are only ever created with a confirmed
    // address. Nobody confirmed this one, and mail about likes and comments
    // goes to confirmed addresses only.
    sqlx::query(r#"UPDATE public."user" SET email_verified=false WHERE id=$1"#)
        .bind(&id)
        .execute(&mut **tx)
        .await
        .map_err(|_| FAILED)?;
    Ok(id)
}
