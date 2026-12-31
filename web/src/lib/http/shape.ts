/**
 * Small checks for answers of our own API, for pages that only need to know
 * whether an answer is what it should be. They say yes or no, not what is
 * wrong. `@/lib/validation` does more and is far larger than such a page, so
 * the browser does not load it. The tests compare the two.
 */
export type Check<T> = (value: unknown) => value is T;
type Checked<C> = C extends Check<infer T> ? T : never;
type Fields = Record<string, Check<unknown>>;
type FieldsOf<S extends Fields> = { [K in keyof S]: Checked<S[K]> };

export const anything: Check<unknown> = (_value): _value is unknown => true;
export const text: Check<string> = (value) => typeof value === "string";
export const flag: Check<boolean> = (value) => typeof value === "boolean";
export const number: Check<number> = (value): value is number =>
  typeof value === "number" && Number.isFinite(value);
/** Also a list, as in `@/lib/validation`. */
export const object: Check<object> = (value) =>
  typeof value === "object" && value !== null;

export const textLike =
  (pattern: RegExp): Check<string> =>
  (value): value is string =>
    text(value) && pattern.test(value);

export const oneOf =
  <const T extends string>(...values: readonly T[]): Check<T> =>
  (value): value is T =>
    values.some((item) => item === value);

export const orNull =
  <T>(check: Check<T>): Check<T | null> =>
  (value): value is T | null =>
    value === null || check(value);

export const listOf =
  <T>(check: Check<T>): Check<T[]> =>
  (value): value is T[] =>
    Array.isArray(value) && value.every(check);

/** An object whose keys can be anything. */
export const mapOf =
  <T>(check: Check<T>): Check<Record<string, T>> =>
  (value): value is Record<string, T> =>
    object(value) && !Array.isArray(value) && Object.values(value).every(check);

/** Every named field. Others may be there too. */
export const fields =
  <S extends Fields>(shape: S): Check<FieldsOf<S>> =>
  (value): value is FieldsOf<S> =>
    object(value) &&
    Object.entries(shape).every(([key, check]) =>
      check((value as Record<string, unknown>)[key])
    );

/** Every named field and nothing else. */
export const onlyFields = <S extends Fields>(shape: S): Check<FieldsOf<S>> => {
  const named = fields(shape);
  return (value): value is FieldsOf<S> =>
    named(value) &&
    Object.keys(value).every((key) => Object.hasOwn(shape, key));
};

/** Versions 1 to 8, and the two with only zeros or only f. */
export const uuid = textLike(
  /^(?:[\da-f]{8}-[\da-f]{4}-[1-8][\da-f]{3}-[89ab][\da-f]{3}-[\da-f]{12}|0{8}-(?:0{4}-){3}0{12}|f{8}-(?:f{4}-){3}f{12})$/i
);

/** A calendar date and time with seconds and a `Z`. */
export const ISO_DATETIME_Z =
  /^(?:(?:\d\d[2468][048]|\d\d[13579][26]|\d\d0[48]|[02468][048]00|[13579][26]00)-02-29|\d{4}-(?:(?:0[13578]|1[02])-(?:0[1-9]|[12]\d|3[01])|(?:0[469]|11)-(?:0[1-9]|[12]\d|30)|02-(?:0[1-9]|1\d|2[0-8])))T(?:[01]\d|2[0-3]):[0-5]\d:[0-5]\d(?:\.\d+)?Z$/;
export const instant = textLike(ISO_DATETIME_Z);

export const USERNAME = /^[a-z0-9_-]{3,30}$/;
