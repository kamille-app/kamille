//! Verify a gateway assertion against the original request parts and bounded,
//! unmodified body bytes, before deserializing the payload. The gateway signs
//! `path` as pathname + search, `bodySha256` as lowercase hex, and `jti` as
//! a fresh random UUID per operation (preserved on retries).
use axum::http::{Method, header::AUTHORIZATION, request::Parts};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, get_current_timestamp};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use uuid::{Uuid, Variant, Version};

const AUDIENCE: &str = "kamille-api-write";

#[derive(Deserialize)]
struct Claims {
    aud: String,
    iss: String,
    sub: String,
    iat: u64,
    exp: u64,
    jti: Uuid,
    method: String,
    path: String,
    #[serde(rename = "bodySha256")]
    body_sha256: String,
}

/// The gateway authenticates this subject with a signature. Direct requests
/// take it from the verified session and generate the operation ID locally.
/// Claim operation_id under a unique constraint in the same transaction as
/// the mutation and never apply the mutation twice for the same ID.
#[derive(Clone)]
pub struct VerifiedWrite {
    pub user_id: String,
    pub operation_id: Uuid,
}

#[derive(Clone)]
pub struct WriteVerifier {
    key: DecodingKey,
    validation: Validation,
}

impl WriteVerifier {
    pub fn new(secret: &str) -> Result<Self, &'static str> {
        if secret.trim().len() < 32 {
            return Err("Write assertion secret must contain at least 32 bytes");
        }
        let mut validation = Validation::new(Algorithm::HS256);
        validation.set_audience(&[AUDIENCE]);
        validation.set_issuer(&["kamille-web", "kamille-mobile"]);
        validation.set_required_spec_claims(&["aud", "iss", "sub", "exp"]);
        validation.leeway = 0;
        validation.validate_nbf = true;
        Ok(Self {
            key: DecodingKey::from_secret(secret.as_bytes()),
            validation,
        })
    }

    pub fn verify(&self, parts: &Parts, body: &[u8]) -> Option<VerifiedWrite> {
        if !matches!(
            parts.method,
            Method::POST | Method::PUT | Method::PATCH | Method::DELETE
        ) {
            return None;
        }
        let issuer = if parts.uri.path().starts_with("/api/v1/") {
            "kamille-mobile"
        } else {
            "kamille-web"
        };
        self.authenticate(parts, body, &self.validation, AUDIENCE, issuer)
    }

    pub(crate) fn service(&self, parts: &Parts, body: &[u8]) -> bool {
        let mut validation = self.validation.clone();
        validation.set_audience(&["kamille-api-service"]);
        validation.set_issuer(&["kamille-service"]);
        self.authenticate(
            parts,
            body,
            &validation,
            "kamille-api-service",
            "kamille-service",
        )
        .is_some_and(|v| v.user_id == "gateway")
    }

    fn authenticate(
        &self,
        parts: &Parts,
        body: &[u8],
        validation: &Validation,
        audience: &str,
        issuer: &str,
    ) -> Option<VerifiedWrite> {
        let mut headers = parts.headers.get_all(AUTHORIZATION).iter();
        let token = headers.next()?.to_str().ok()?.strip_prefix("Bearer ")?;
        if headers.next().is_some() || token.len() > 4096 {
            return None;
        }
        let claims = decode::<Claims>(token, &self.key, validation).ok()?.claims;
        let now = get_current_timestamp();
        // Require a single write audience, even if a JWT audience array
        // contains both the read and write services.
        if claims.aud != audience
            || claims.iss != issuer
            || claims.sub.trim().is_empty()
            || claims.iat > now + 3
            || claims.exp <= now
            || !(1..=30).contains(&claims.exp.saturating_sub(claims.iat))
            || claims.jti.get_variant() != Variant::RFC4122
            || claims.jti.get_version() != Some(Version::Random)
            || claims.method != parts.method.as_str()
            || claims.path != parts.uri.path_and_query()?.as_str()
            || claims.body_sha256 != format!("{:x}", Sha256::digest(body))
        {
            return None;
        }
        Some(VerifiedWrite {
            user_id: claims.sub,
            operation_id: claims.jti,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::Request;
    use jsonwebtoken::{EncodingKey, Header, encode};
    use serde_json::{Value, json};

    const KEY: &str = "unit-test-only-01234567890123456789";
    const ID: &str = "d4f20b38-a1c8-403f-acf2-71c69afd019e";
    const PATH: &str = "/api/tasks/labels?a=1&a=2&b=x%20y";
    const BODY: &[u8] = r#"{"label":"café"}"#.as_bytes();

    fn claims() -> Value {
        let now = get_current_timestamp();
        json!({
            "aud": "kamille-api-write", "iss": "kamille-web", "sub": "test-user",
            "iat": now, "exp": now + 30, "jti": ID, "method": "POST", "path": PATH,
            "bodySha256": "2d7fba14f0a7cffed454bc268d791c0f32d11f62946998a323087ccf5df29075"
        })
    }

    fn signed(claims: &Value, algorithm: Algorithm) -> String {
        let key = EncodingKey::from_secret(KEY.as_bytes());
        let token = encode(&Header::new(algorithm), claims, &key).unwrap();
        format!("Bearer {token}")
    }

    fn request(claims: &Value) -> Parts {
        Request::builder()
            .method(claims["method"].as_str().unwrap())
            .uri(claims["path"].as_str().unwrap())
            .header(AUTHORIZATION, signed(claims, Algorithm::HS256))
            .body(())
            .unwrap()
            .into_parts()
            .0
    }

    #[test]
    fn service_tokens_are_bound_to_their_audience_subject_method_and_body() {
        let verifier = WriteVerifier::new(KEY).unwrap();
        let mut c = claims();
        assert!(!verifier.service(&request(&c), BODY));
        c["iss"] = json!("kamille-service");
        c["aud"] = json!("kamille-api-service");
        assert!(!verifier.service(&request(&c), BODY));
        c["sub"] = json!("gateway");
        let mut parts = request(&c);
        assert!(verifier.service(&parts, BODY));
        assert!(verifier.verify(&parts, BODY).is_none());
        assert!(!verifier.service(&parts, b"x"));
        parts.method = Method::GET;
        assert!(!verifier.service(&parts, BODY));
        parts.method = Method::POST;
        parts.uri = "/api/account/delete".parse().unwrap();
        assert!(!verifier.service(&parts, BODY));
    }

    #[test]
    fn returns_signed_identity_and_operation_for_each_write_method() {
        let verifier = WriteVerifier::new(KEY).unwrap();
        for method in ["POST", "PUT", "PATCH", "DELETE"] {
            let mut c = claims();
            c["method"] = json!(method);
            let mut parts = request(&c);
            parts.headers.insert("x-user-id", "other".parse().unwrap());
            let verified = verifier.verify(&parts, BODY).unwrap();
            assert_eq!(verified.user_id, "test-user");
            assert_eq!(verified.operation_id.to_string(), ID);
        }
    }

    #[test]
    fn issuer_follows_the_api_and_empty_bodies_are_also_bound() {
        let verifier = WriteVerifier::new(KEY).unwrap();
        let mut c = claims();
        c["path"] = json!("/api/v1/tasks/labels");
        c["bodySha256"] = json!("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert!(verifier.verify(&request(&c), b"").is_none());
        c["iss"] = json!("kamille-mobile");
        let parts = request(&c);
        assert!(verifier.verify(&parts, b"").is_some());
        assert!(verifier.verify(&parts, BODY).is_none());
        c["path"] = json!(PATH);
        assert!(verifier.verify(&request(&c), b"").is_none());
    }

    #[test]
    fn binds_method_path_raw_query_and_exact_body_bytes() {
        let verifier = WriteVerifier::new(KEY).unwrap();
        let mut parts = request(&claims());
        assert!(verifier.verify(&parts, &[BODY, b" "].concat()).is_none());
        parts.method = Method::PATCH;
        assert!(verifier.verify(&parts, BODY).is_none());
        parts.method = Method::POST;
        for path in [
            "/api/tasks/sections?a=1&a=2&b=x%20y",
            "/api/tasks/labels",
            "/api/tasks/labels?a=2&a=1&b=x%20y",
            "/api/tasks/labels?a=1&a=2&b=x+y",
        ] {
            parts.uri = path.parse().unwrap();
            assert!(verifier.verify(&parts, BODY).is_none());
        }
    }

    #[test]
    fn refuses_get_assertions_and_mixed_audiences() {
        let verifier = WriteVerifier::new(KEY).unwrap();
        let now = get_current_timestamp();
        let read = json!({
            "iss":"kamille-web", "aud":"kamille-api", "sub":"test-user",
            "method":"GET", "path":"/api/tasks/labels", "iat":now, "exp":now+30
        });
        let mut parts = request(&read);
        parts.method = Method::POST;
        assert!(verifier.verify(&parts, BODY).is_none());
        let mut c = claims();
        for method in ["GET", "HEAD", "OPTIONS", "TRACE"] {
            c["method"] = json!(method);
            assert!(verifier.verify(&request(&c), BODY).is_none());
        }
        c["method"] = json!("POST");
        for aud in [json!("kamille-api"), json!(["kamille-api", AUDIENCE])] {
            c["aud"] = aud;
            assert!(verifier.verify(&request(&c), BODY).is_none());
        }
    }

    #[test]
    fn rejects_missing_claims_invalid_identity_time_and_operation_id() {
        let verifier = WriteVerifier::new(KEY).unwrap();
        for field in claims().as_object().unwrap().keys() {
            let mut c = claims();
            let mut parts = request(&c);
            c.as_object_mut().unwrap().remove(field);
            parts
                .headers
                .insert(AUTHORIZATION, signed(&c, Algorithm::HS256).parse().unwrap());
            assert!(verifier.verify(&parts, BODY).is_none(), "missing {field}");
        }
        let now = get_current_timestamp();
        for patch in [
            json!({"iss":"other"}),
            json!({"sub":" "}),
            json!({"iat":now-10, "exp":now}),
            json!({"iat":now+10, "exp":now+20}),
            json!({"iat":now, "exp":now+31}),
            json!({"nbf":now+15}),
            json!({"jti":"bad-id"}),
            json!({"jti":"00000000-0000-0000-0000-000000000000"}),
            json!({"jti":"d4f20b38-a1c8-403f-0cf2-71c69afd019e"}),
        ] {
            let mut c = claims();
            c.as_object_mut()
                .unwrap()
                .extend(patch.as_object().unwrap().clone());
            assert!(verifier.verify(&request(&c), BODY).is_none(), "{patch}");
        }
    }

    #[test]
    fn requires_one_bounded_bearer_signed_with_hs256_and_the_right_key() {
        assert!(WriteVerifier::new("short").is_err());
        let verifier = WriteVerifier::new(KEY).unwrap();
        let c = claims();
        let mut parts = request(&c);
        let other = WriteVerifier::new("different-unit-test-key-0123456789").unwrap();
        assert!(other.verify(&parts, BODY).is_none());
        parts
            .headers
            .append(AUTHORIZATION, "Bearer bad".parse().unwrap());
        assert!(verifier.verify(&parts, BODY).is_none());
        parts.headers.clear();
        assert!(verifier.verify(&parts, BODY).is_none());
        for header in [
            signed(&c, Algorithm::HS384),
            "Basic bad".to_string(),
            "Bearer bad".to_string(),
            format!("Bearer {}", "a".repeat(4097)),
        ] {
            parts.headers.insert(AUTHORIZATION, header.parse().unwrap());
            assert!(verifier.verify(&parts, BODY).is_none());
        }
    }
}
