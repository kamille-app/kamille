/** The marketing page keeps this exact tab title. */
export const LANDING_TITLE = "Kamille — Life, in context.";

const BRAND = "Kamille";
const SEPARATOR = " · ";
/**
 * Leave room for the brand suffix in a tab. Count grapheme clusters so a
 * cut never lands in the middle of an emoji.
 */
const MAX_PART_GRAPHEMES = 60;

/** Trim, collapse whitespace, and shorten a free-text name. Blank becomes null. */
export function documentItemName(
  value: string | null | undefined
): string | null {
  return cleanPart(value);
}

/** `<what you are looking at> · Kamille`, dropping empty parts. */
export function formatDocumentTitle(
  parts: ReadonlyArray<string | null | undefined>
): string {
  const cleaned = parts
    .map((part) => cleanPart(part))
    .filter((part): part is string => part != null);
  if (cleaned.length === 0) {
    return BRAND;
  }
  return `${cleaned.join(SEPARATOR)}${SEPARATOR}${BRAND}`;
}

function cleanPart(value: string | null | undefined): string | null {
  if (value == null) {
    return null;
  }
  const collapsed = value.replace(/\s+/g, " ").trim();
  if (collapsed.length === 0) {
    return null;
  }
  return truncateGraphemes(collapsed, MAX_PART_GRAPHEMES);
}

function truncateGraphemes(value: string, max: number): string {
  const segmenter = new Intl.Segmenter(undefined, { granularity: "grapheme" });
  let count = 0;
  let end = 0;
  for (const { segment, index } of segmenter.segment(value)) {
    if (count >= max) {
      break;
    }
    count += 1;
    end = index + segment.length;
  }
  return value.slice(0, end);
}
