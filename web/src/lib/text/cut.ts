/** Enough for a family, a flag or a letter with accents. */
const LONGEST_CHARACTER = 64;

/**
 * The start of `value`, at most `max` UTF-16 units long and never ending in
 * half a character. `slice` can leave half an emoji (a lone surrogate): a
 * `jsonb` column refuses the whole statement for one, a `text` column stores
 * `�` instead, and `encodeURIComponent` throws.
 *
 * Joined emoji, flags, skin tones and accents are kept whole too, or left
 * out. Only the text next to the cut is looked at for that, not all of it.
 */
export function cutText(value: string, max: number): string {
  if (value.length <= max) {
    return value;
  }
  const character = new Intl.Segmenter(undefined, { granularity: "grapheme" })
    .segment(value.slice(0, max + LONGEST_CHARACTER))
    .containing(max);
  if (character && max - character.index <= LONGEST_CHARACTER) {
    return value.slice(0, character.index);
  }
  // Endless accents or joined emoji count as one character. Dropping all of
  // it could leave nothing, so only a surrogate pair is kept whole here.
  const pair = (value.codePointAt(max - 1) ?? 0) > 0xff_ff;
  return value.slice(0, pair ? max - 1 : max);
}
