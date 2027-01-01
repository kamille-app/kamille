//! Only revoke pre-existing grants on account deletion. No Apple login,
//! client-secret expiry timer, or provider-specific credentials in the queue.
use super::Identity;
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce, aead::Aead};
use kamille_platform::outside;
use sha2::{Digest, Sha256};
use std::env;

fn stored_token(raw: &str, legacy: &[u8], versions: &str) -> Option<String> {
    let (key, data) = if let Some(envelope) = raw.strip_prefix("$ba$") {
        let (version, data) = envelope.split_once('$')?;
        let version = version.parse::<u32>().ok()?;
        let secret = versions.split(',').find_map(|pair| {
            let (n, key) = pair.trim().split_once(':')?;
            (n.parse::<u32>().ok()? == version && !key.trim().is_empty()).then_some(key.trim())
        })?;
        (secret.as_bytes(), data)
    } else if raw.is_empty() {
        return None;
    } else if !raw.len().is_multiple_of(2) || !raw.bytes().all(|v| v.is_ascii_hexdigit()) {
        return Some(raw.to_owned());
    } else {
        (legacy, raw)
    };
    let bytes = hex::decode(data).ok()?;
    let (nonce, cipher) = bytes.split_at_checked(24)?;
    let cipher = XChaCha20Poly1305::new(&Sha256::digest(key))
        .decrypt(&XNonce::from(<[u8; 24]>::try_from(nonce).ok()?), cipher)
        .ok()?;
    String::from_utf8(cipher).ok().filter(|s| !s.is_empty())
}

async fn revoke(auth: &Identity, provider: &str, raw: &str) -> Option<()> {
    let (id, key) = match provider {
        "apple" => ("APPLE_CLIENT_ID", "APPLE_CLIENT_SECRET"),
        "apple-app" => ("APPLE_APP_BUNDLE_ID", "APPLE_APP_CLIENT_SECRET"),
        _ => return None,
    };
    let id = env::var(id).ok().filter(|v| !v.is_empty())?;
    let key = env::var(key).ok().filter(|v| !v.is_empty())?;
    let token = stored_token(
        raw,
        &auth.secret,
        &env::var("BETTER_AUTH_SECRETS").unwrap_or_default(),
    )?;
    let response = auth
        .client
        .post(outside::service("https://appleid.apple.com/auth/revoke"))
        .form(&[
            ("client_id", id.as_str()),
            ("client_secret", &key),
            ("token", &token),
            ("token_type_hint", "refresh_token"),
        ])
        .send()
        .await
        .ok()?;
    response.status().is_success().then_some(())
}

pub(super) async fn revoke_all(auth: &Identity, uid: &str) -> Option<()> {
    let tokens=sqlx::query_as::<_,(String,String)>("SELECT provider_id, refresh_token FROM public.account WHERE user_id=$1 AND provider_id IN ('apple','apple-app') AND refresh_token IS NOT NULL")
        .bind(uid).fetch_all(&auth.pool).await.ok()?;
    let mut ok = true;
    for (provider, raw) in tokens {
        ok &= revoke(auth, &provider, &raw).await.is_some();
    }
    ok.then_some(())
}

#[test]
fn legacy_refresh_token_formats() {
    // Produced by the installed Better Auth symmetricEncrypt with synthetic input.
    let encrypted = "72ada32954c8a103e69a25f9e9a811c9bac540cc19cdfe28c9a72a53ea8ac84ae532aada0eb15aa5e811df89be0eddf0066f147688a0e16ead";
    let versioned = format!("$ba$2${encrypted}");
    assert_eq!(
        stored_token(encrypted, b"test-only-key", "").as_deref(),
        Some("synthetic-refresh")
    );
    assert_eq!(
        stored_token(&versioned, b"", "1:old, 2:test-only-key").as_deref(),
        Some("synthetic-refresh")
    );
    assert!(stored_token(&versioned, b"test-only-key", "1:old").is_none());
    assert!(stored_token(encrypted, b"other", "").is_none());
    assert!(stored_token("ab", b"other", "").is_none());
    assert_eq!(
        stored_token("legacy-token", b"", "").as_deref(),
        Some("legacy-token")
    );
}
