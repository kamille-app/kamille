//! Searching songs as people type them: without accents, case or order of words.
use kamille_shared::json::rows;
use serde_json::Value;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

pub(crate) fn fold(input: &str) -> String {
    static MARK: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"\p{M}+").unwrap());
    let normalized = input.nfkd().collect::<String>();
    let mut result = String::new();
    for ch in MARK.replace_all(&normalized, "").to_lowercase().chars() {
        match ch {
            'ß' => result.push_str("ss"),
            'ø' => result.push('o'),
            'æ' => result.push_str("ae"),
            'œ' => result.push_str("oe"),
            'ł' => result.push('l'),
            'đ' | 'ð' => result.push('d'),
            'þ' => result.push_str("th"),
            'ı' => result.push('i'),
            _ => result.push(ch),
        }
    }
    result
}
pub(crate) fn words(input: &str) -> Vec<String> {
    let raw = input.chars().filter(|c| *c != '\0').collect::<String>();
    let cut: Vec<_> = raw.encode_utf16().take(200).collect();
    fold(&String::from_utf16_lossy(&cut))
        .split(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}
pub(crate) fn matches(view: &Value, words: &[String]) -> bool {
    let mut text = vec![view["name"].as_str().unwrap_or_default()];
    text.extend(
        rows(&view["artists"])
            .iter()
            .filter_map(|a| a["name"].as_str()),
    );
    text.extend([
        view["album"]["name"].as_str().unwrap_or_default(),
        view["show"].as_str().unwrap_or_default(),
    ]);
    let text = fold(&text.join(" \u{1} "));
    words.iter().all(|w| text.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn search_words_can_match_different_fields() {
        let track = json!({"name":"Beyoncé","artists":[{"name":"MØ"}],"album":{"name":"Straße"}});
        assert!(matches(&track, &words("Beyo\0nce  MO strasse")));
        assert!(!matches(&track, &words("beyonce missing")));
        assert_eq!(
            words(&format!("{}a", "🎵".repeat(100)))[0].chars().count(),
            100
        );
    }
}
