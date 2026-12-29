/**
 * Postgres cannot keep a zero character in `text` or `jsonb`, nor half of an
 * emoji (a lone surrogate) in `jsonb`: it refuses the whole statement. JSON
 * can carry both, only as an escape, and nobody types either.
 *
 * So the connector, the website's routes that take a person's text
 * (`bad-request-body.db.test.ts` lists those that take none) and the answers
 * of connected services are read with this: a zero character is left out, and
 * half of an emoji becomes `\ufffd`, as it would in a `text` column. Two names
 * in one object that are then the same keep the last value, as a name that is
 * sent twice does. `/api/v1` answers 422 instead (`api-v1/write.ts`), since the
 * app can correct what it sends.
 */
export function parseStorableJson(text: string): unknown {
  // First as it is, so that what is not JSON is still refused.
  const value: unknown = JSON.parse(text);
  if (!/\\u(?:0000|[dD][89a-fA-F])/.test(text)) {
    return value;
  }
  const storable = text.replace(ESCAPE, (escape, low?: string) => {
    if (escape === "\\u0000") {
      return "";
    }
    return low || !SURROGATE.test(escape) ? escape : "\\ufffd";
  });
  return storable === text ? value : JSON.parse(storable);
}

/**
 * Each escape in turn, so that the `\\` of an escaped backslash is not taken
 * for the start of the next one. The group is set for a whole pair.
 */
const ESCAPE =
  /\\(?:u[dD][89abAB][0-9a-fA-F]{2}(\\u[dD][c-fC-F][0-9a-fA-F]{2})|u[0-9a-fA-F]{4}|[^u])/g;
const SURROGATE = /^\\u[dD][89a-fA-F]/;
