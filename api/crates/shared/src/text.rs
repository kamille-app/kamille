//! Text and numbers read the way JavaScript clients write them.
use regex::Regex;
use sha2::{Digest, Sha256};
use std::sync::LazyLock;

// ECMAScript trim includes the BOM and excludes NEXT LINE.
pub fn js_trim(value: &str) -> &str {
    value.trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}')
}

// Bun calls Number(raw) first. Whitespace alone is zero, and unsigned
// hexadecimal, octal and binary literals are numbers too.
pub fn query_number(raw: &str) -> f64 {
    let value = raw.trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}');
    if value.is_empty() {
        return 0.0;
    }
    let radix = match value.as_bytes() {
        [b'0', b'x' | b'X', ..] => 16,
        [b'0', b'o' | b'O', ..] => 8,
        [b'0', b'b' | b'B', ..] => 2,
        _ => return value.parse().unwrap_or(f64::NAN),
    };
    if value.len() == 2 {
        return f64::NAN;
    }
    value[2..].chars().fold(0.0, |number, digit| {
        number * f64::from(radix) + digit.to_digit(radix).map_or(f64::NAN, f64::from)
    })
}

pub fn picture_id(url: &str) -> String {
    static IMAGE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"/t/p/[A-Za-z0-9_]+/([^/?]+)$").unwrap());
    static FILE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"/api/files/([0-9a-f-]{36})/view").unwrap());
    if let Some(found) = IMAGE.captures(url).or_else(|| FILE.captures(url)) {
        return found[1].to_owned();
    }
    format!("{:x}", Sha256::digest(url.as_bytes()))[..32].to_owned()
}
