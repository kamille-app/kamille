//! Searching songs as people type them: without accents, case or order of words.
use super::playlists::Track;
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
pub(crate) fn matches(track: &Track, words: &[String]) -> bool {
    let mut text = vec![track.name.as_deref().unwrap_or_default()];
    text.extend(track.artists.iter().map(|artist| artist.name.as_str()));
    let album = track.album.as_ref().map(|album| album.name.as_str());
    text.extend([
        album.unwrap_or_default(),
        track.show.as_deref().unwrap_or_default(),
    ]);
    let text = fold(&text.join(" \u{1} "));
    words.iter().all(|w| text.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::playlists::Link;
    #[test]
    fn search_words_can_match_different_fields() {
        let track = Track {
            name: Some("Beyoncé".into()),
            artists: vec![Link::named("MØ".into())],
            album: Some(Link::named("Straße".into())),
            ..Default::default()
        };
        assert!(matches(&track, &words("Beyo\0nce  MO strasse")));
        assert!(!matches(&track, &words("beyonce missing")));
        assert_eq!(
            words(&format!("{}a", "🎵".repeat(100)))[0].chars().count(),
            100
        );
    }
}
