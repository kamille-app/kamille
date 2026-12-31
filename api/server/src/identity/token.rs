use axum::http::{
    HeaderMap,
    header::{AUTHORIZATION, COOKIE},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use hmac::{Hmac, Mac};
use percent_encoding::percent_decode_str;
use sha2::Sha256;

#[derive(Clone, Copy)]
pub enum CookieName {
    Secure,
    LocalHttp,
}

pub(super) struct Verifier {
    mac: Hmac<Sha256>,
    pub(super) cookie: &'static str,
}

impl Verifier {
    pub(super) fn new(secret: &[u8], name: CookieName) -> Result<Self, &'static str> {
        if secret.len() < 32 {
            return Err("auth signing secret must contain at least 32 bytes");
        }
        Ok(Self {
            mac: Hmac::new_from_slice(secret).map_err(|_| "invalid signing secret")?,
            cookie: match name {
                CookieName::Secure => "__Secure-better-auth.session_token",
                CookieName::LocalHttp => "better-auth.session_token",
            },
        })
    }

    pub(super) fn sign(&self, token: &str) -> String {
        let mut mac = self.mac.clone();
        mac.update(token.as_bytes());
        format!("{token}.{}", STANDARD.encode(mac.finalize().into_bytes()))
    }

    pub(super) fn web(&self, headers: &HeaderMap) -> Option<String> {
        // Match Better Call's first-cookie rule across split HTTP/2 fields.
        // Never fall through to another identity after an invalid first value.
        for field in headers.get_all(COOKIE) {
            for pair in field.to_str().ok()?.split(';') {
                let Some((key, raw)) = pair.split_once('=') else {
                    continue;
                };
                if key.trim() == self.cookie {
                    let raw = raw.trim();
                    let value = raw
                        .strip_prefix('"')
                        .and_then(|s| s.strip_suffix('"'))
                        .unwrap_or(raw);
                    return self.verified_digest(value, false);
                }
            }
        }
        None
    }

    pub(super) fn app(&self, headers: &HeaderMap) -> Option<String> {
        let mut fields = headers.get_all(AUTHORIZATION).iter();
        let (scheme, raw) = fields.next()?.to_str().ok()?.trim().split_once(' ')?;
        if fields.next().is_some() || !scheme.eq_ignore_ascii_case("Bearer") {
            return None;
        }
        self.verified_digest(raw.trim_start_matches(' '), true)
    }

    fn verified_digest(&self, raw: &str, app: bool) -> Option<String> {
        if raw.len() > 4096 {
            return None;
        }
        // Better Call uses encodeURIComponent. '+' in standard Base64 is literal.
        let decoded = percent_decode_str(raw).decode_utf8().ok()?;
        let (token, signature) = decoded.rsplit_once('.')?;
        if token.is_empty() || token.starts_with("app_") != app || signature.len() != 44 {
            return None;
        }
        let mut mac = self.mac.clone();
        mac.update(token.as_bytes());
        mac.verify_slice(&STANDARD.decode(signature).ok()?).ok()?;
        Some(token.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Synthetic vectors from better-call's serializeSignedCookie, including a
    // literal '+' when the browser value is decoded.
    const KEY: &[u8] = b"test-session-signing-key-12345678";
    const WEB: &str = "sessionA.qu722pJe8vPRCnB1TxJrzMmsF5TsrD1difu%2B9a5QNd8%3D";
    const APP: &str = "app_sessionB.x1yEF9j9Nhs0WMeLZ5tav9y2YieODtHYSHN8O2KuvxI%3D";
    const NAME: &str = "__Secure-better-auth.session_token";

    #[test]
    fn secure_name_and_first_cookie_win() {
        let verify = Verifier::new(KEY, CookieName::Secure).unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(
            COOKIE,
            format!("better-auth.session_token={WEB}").parse().unwrap(),
        );
        assert!(verify.web(&headers).is_none());
        headers.append(
            COOKIE,
            format!("other=1; {NAME}=\"{WEB}\"; {NAME}=broken")
                .parse()
                .unwrap(),
        );
        assert!(verify.web(&headers) == Some("sessionA".to_owned()));
        headers.insert(
            COOKIE,
            format!("{NAME}=broken; {NAME}={WEB}").parse().unwrap(),
        );
        assert!(verify.web(&headers).is_none());
        headers.insert(COOKIE, format!("{NAME}={APP}").parse().unwrap());
        assert!(verify.web(&headers).is_none());
    }

    #[test]
    fn app_accepts_encoded_and_decoded_tokens_but_never_ambiguous_headers() {
        let verify = Verifier::new(KEY, CookieName::Secure).unwrap();
        let mut headers = HeaderMap::new();
        for raw in [APP.to_owned(), APP.replace("%3D", "=")] {
            headers.insert(AUTHORIZATION, format!("bEArEr  {raw}").parse().unwrap());
            assert!(verify.app(&headers) == Some("app_sessionB".to_owned()));
            assert!(verify.web(&headers).is_none());
        }
        headers.append(AUTHORIZATION, format!("Bearer {APP}").parse().unwrap());
        assert!(verify.app(&headers).is_none());
        headers.insert(AUTHORIZATION, format!("Bearer {WEB}").parse().unwrap());
        assert!(verify.app(&headers).is_none());
    }

    #[test]
    fn bad_signatures_never_reach_the_database() {
        assert!(Verifier::new(b"", CookieName::Secure).is_err());
        let verify = Verifier::new(KEY, CookieName::Secure).unwrap();
        for value in [
            "sessionA",
            "",
            "sessionA.%FF",
            &WEB.replace("sessionA", "sessionB"),
            &WEB.replace("qu72", "Qu72"),
            &WEB.replace("%2B", "%252B"),
        ] {
            assert!(verify.verified_digest(value, false).is_none());
        }
        let other = Verifier::new(&[42; 32], CookieName::Secure).unwrap();
        assert!(other.verified_digest(WEB, false).is_none());
    }
}
