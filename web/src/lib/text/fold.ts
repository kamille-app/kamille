// Letters with no decomposition into a base letter and an accent.
const LETTERS: Record<string, string> = {
  ß: "ss",
  ø: "o",
  æ: "ae",
  œ: "oe",
  ł: "l",
  đ: "d",
  ð: "d",
  þ: "th",
  ı: "i",
};

/**
 * Text folded for matching: case and accents ignored, so "beyonce" finds
 * "Beyoncé", "SIGUR" finds "Sigur Rós" and "mo" finds "MØ". Spaces are
 * collapsed.
 */
export function foldText(value: string): string {
  return value
    .normalize("NFKD")
    .replace(/\p{M}+/gu, "")
    .toLowerCase()
    .replace(/[ßøæœłđðþı]/g, (letter) => LETTERS[letter])
    .replace(/\s+/g, " ")
    .trim();
}

/** The words of a query, folded. Empty when the query has none. */
export function foldedWords(query: string): string[] {
  const folded = foldText(query);
  return folded ? folded.split(" ") : [];
}

/** Whether every word appears somewhere in the folded haystack. */
export function matchesWords(haystack: string, words: readonly string[]) {
  return words.length > 0 && words.every((word) => haystack.includes(word));
}
