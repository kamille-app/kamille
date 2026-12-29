/**
 * Reads the numbers people type, one way on every page: "1.5" and "1,5" are
 * both one and a half. "1,500" could be 1500 or 1.5, so it is no number here.
 * Fields must not fall back to 0, or leave the value out, for text that is
 * none: whoever typed it would believe it was saved.
 */
const PLAIN_NUMBER = /^(?:\d+(?:[.,]\d*)?|[.,]\d+)$/;
const MAYBE_THOUSANDS = /^[1-9]\d{0,2},\d{3}$/;
const MAYBE_DOTTED_THOUSANDS = /^[1-9]\d{0,2}\.\d{3}$/;

/**
 * "amount" is for calories, millilitres and grams. They often pass a thousand,
 * so "1.500" is unclear as well. Elsewhere it is one and a half: a weight
 * converted to pounds can show three decimals.
 */
export type TypedNumberKind = "number" | "amount";

/** Null for an empty field, undefined for text that is not a number. */
export function readTypedNumber(
  text: string,
  kind: TypedNumberKind = "number"
): number | null | undefined {
  const typed = text.trim();
  if (typed === "") {
    return null;
  }
  const unclear =
    MAYBE_THOUSANDS.test(typed) ||
    (kind === "amount" && MAYBE_DOTTED_THOUSANDS.test(typed));
  return PLAIN_NUMBER.test(typed) && !unclear
    ? Number(typed.replace(",", "."))
    : undefined;
}

/** What to say when a number cannot be read. `what` is "calories" or so. */
export function plainNumberMessage(what: string, example = "1500 or 12.5") {
  return `Enter ${what} as a plain number, like ${example}`;
}

/** `what` ends "Enter …", such as "calories". Throws what to tell the person. */
export function optionalTypedNumber(
  text: string,
  what: string,
  kind?: TypedNumberKind
): number | null {
  const value = readTypedNumber(text, kind);
  if (value === undefined) {
    throw new Error(plainNumberMessage(what));
  }
  return value;
}

export function requiredTypedNumber(
  text: string,
  what: string,
  kind?: TypedNumberKind
): number {
  const value = optionalTypedNumber(text, what, kind);
  if (value === null) {
    throw new Error(`Enter ${what}`);
  }
  return value;
}
