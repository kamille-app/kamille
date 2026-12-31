//! Identifiers and idempotency keys as clients send them.
use uuid::Uuid;

pub fn parse_uuid(value: &str) -> Option<uuid::Uuid> {
    use uuid::{Uuid, Variant};
    if value.len() == 36
        && let Ok(id) = Uuid::parse_str(value)
        && (id.is_nil()
            || id.is_max()
            || (id.get_variant() == Variant::RFC4122 && (1..=8).contains(&id.get_version_num())))
    {
        return Some(id);
    }
    None
}

pub fn mobile_key(key: &str, hash: &str) -> Option<Uuid> {
    if hash.len() != 64 || !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    parse_uuid(key)
}
