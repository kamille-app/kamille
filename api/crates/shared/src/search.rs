//! How a search in the stored catalogue compares text, for books and for films and shows.
use regex::Regex;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

/// The white space of JavaScript.
pub fn space(c: char) -> bool {
    c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}')
}
pub fn normalize(s: &str) -> String {
    s.nfkc()
        .collect::<String>()
        .to_lowercase()
        .split(space)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
/// The text for a `LIKE` that finds only itself.
pub fn pattern(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}
/// Whether no word is long enough for the index that finds a part of a title.
pub fn short(s: &str) -> bool {
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{N}]{4}").unwrap());
    !WORD.is_match(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalizes_compatibility_characters_and_escapes_patterns() {
        assert_eq!(normalize("  ＡＢＣ\u{feff}  Hill "), "abc hill");
        assert_eq!(pattern(r"100%_\a"), r"100\%\_\\a");
        assert!(short("a bc"));
        assert!(!short("漢字東京"));
    }
}
