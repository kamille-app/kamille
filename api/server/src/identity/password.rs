use super::{CheckError, Identity};
use scrypt::{Params, scrypt};
use subtle::ConstantTimeEq;
use tokio::sync::Semaphore;
use unicode_normalization::UnicodeNormalization;

// Each legacy scrypt evaluation uses 32 MiB. Keep the permit inside the
// blocking task so cancellation of its caller cannot free it prematurely.
static HASH_SLOTS: Semaphore = Semaphore::const_new(2);

use rand::{RngCore, rngs::OsRng};

impl Identity {
    pub async fn check_password(
        &self,
        email: &str,
        password: &str,
    ) -> Result<Option<String>, CheckError> {
        Ok(self.credential(email, password).await?.map(|(id, _)| id))
    }

    pub(super) async fn credential(
        &self,
        email: &str,
        password: &str,
    ) -> Result<Option<(String, String)>, CheckError> {
        let mut rows = sqlx::query_as::<_, (String, String)>(
            "SELECT user_id,password FROM kamille_auth.passwords WHERE email=$1 LIMIT 2",
        )
        .bind(email.to_lowercase())
        .fetch_all(&self.pool)
        .await?;
        let candidate = if rows.len() == 1 { rows.pop() } else { None };
        let matches =
            verify_password(password, candidate.as_ref().map_or("", |x| x.1.as_str())).await?;
        Ok(candidate.filter(|_| matches))
    }
}

async fn derive(password: &str, salt: String) -> Result<[u8; 64], CheckError> {
    let permit = HASH_SLOTS.try_acquire().map_err(|_| CheckError::Busy)?;
    let password = password.to_owned();
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let mut actual = [0; 64];
        let params = Params::new(14, 16, 1, 64).map_err(|_| CheckError::Unavailable)?;
        let normalized: String = password.nfkc().collect();
        scrypt(normalized.as_bytes(), salt.as_bytes(), &params, &mut actual)
            .map_err(|_| CheckError::Unavailable)?;
        Ok(actual)
    })
    .await
    .map_err(|_| CheckError::Unavailable)?
}

pub(super) async fn verify_password(password: &str, hash: &str) -> Result<bool, CheckError> {
    // Even an unknown or social-only user pays the same KDF cost.
    let parsed = parse(hash);
    let (salt, expected) = parsed.unwrap_or(("00000000000000000000000000000000", [0; 64]));
    let actual = derive(password, salt.to_owned()).await?;
    Ok(bool::from(actual.ct_eq(&expected)) && parsed.is_some())
}

// Keep existing credentials usable during rollback.
pub(super) async fn hash_password(password: &str) -> Result<String, CheckError> {
    let mut salt = [0; 16];
    OsRng.fill_bytes(&mut salt);
    let salt = hex::encode(salt);
    let key = derive(password, salt.clone()).await?;
    Ok(format!("{salt}:{}", hex::encode(key)))
}

fn parse(hash: &str) -> Option<(&str, [u8; 64])> {
    let (salt, key) = hash.split_once(':')?;
    if salt.len() != 32
        || key.len() != 128
        || !salt
            .bytes()
            .chain(key.bytes())
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return None;
    }
    let mut expected = [0; 64];
    hex::decode_to_slice(key, &mut expected).ok()?;
    Some((salt, expected))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_or_unrecognized_formats_are_never_credentials() {
        let salt = "a".repeat(32);
        let key = "b".repeat(128);
        assert!(parse(&format!("{salt}:{key}")).is_some());
        for malformed in [
            "",
            ":",
            "argon2",
            &format!("{salt}:{key}:extra"),
            &format!("{salt}:0"),
            &format!(":{key}"),
            &format!("{salt}:{}", "x".repeat(128)),
        ] {
            assert!(parse(malformed).is_none());
        }
    }
}
