//! Byte format used by the integration worker: base64 AES-256-GCM
//! ciphertext with appended tag, and a separate base64 96-bit nonce.
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    rand::{SecureRandom, SystemRandom},
};

pub struct Key(LessSafeKey);

impl Key {
    pub fn load() -> Option<Self> {
        Self::parse(&std::env::var("INTEGRATIONS_KMS_KEY").ok()?)
    }
    pub(crate) fn parse(value: &str) -> Option<Self> {
        let raw = STANDARD.decode(value).ok()?;
        Some(Self(LessSafeKey::new(
            UnboundKey::new(&AES_256_GCM, &raw).ok()?,
        )))
    }
    pub fn open(&self, cipher: &str, iv: &str) -> Option<String> {
        let nonce = Nonce::try_assume_unique_for_key(&STANDARD.decode(iv).ok()?).ok()?;
        let mut bytes = STANDARD.decode(cipher).ok()?;
        let text = self.0.open_in_place(nonce, Aad::empty(), &mut bytes).ok()?;
        Some(std::str::from_utf8(text).ok()?.to_owned())
    }
    pub fn seal(&self, plain: &str) -> Option<(String, String)> {
        let mut iv = [0u8; 12];
        SystemRandom::new().fill(&mut iv).ok()?;
        let mut bytes = plain.as_bytes().to_vec();
        self.0
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(iv), Aad::empty(), &mut bytes)
            .ok()?;
        Some((STANDARD.encode(bytes), STANDARD.encode(iv)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn worker_format_and_roundtrip() {
        let key = Key::parse(&STANDARD.encode([0; 32])).unwrap();
        // A synthetic token encrypted by WebCrypto with the same format.
        assert_eq!(
            key.open(
                "vEwOaMN0Yssxzxs1VyZT0zmJYm8QZ8KTM5vIjl1L",
                "Pd7i4iMz4P+4kM+L"
            )
            .as_deref(),
            Some("synthetic-only")
        );
        let (c, n) = key.seal("other").unwrap();
        assert_eq!(key.open(&c, &n).as_deref(), Some("other"));
        assert!(key.open(&c, "AA==").is_none());
        assert!(key.open(&STANDARD.encode([0; 32]), &n).is_none());
        assert!(Key::parse("bad key").is_none());
    }
}
