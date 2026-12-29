/**
 * Free text from the query string, or "" when it was not sent, for the
 * website's routes. Postgres refuses a zero byte in text, which nobody types,
 * so it is left out as if it had not been sent. `/api/v1` answers 422 to it
 * instead (`searchParam` in `api-v1/query.ts`).
 */
export function textParam(
  source: Request | URL | URLSearchParams,
  name: string
): string {
  const params =
    source instanceof URLSearchParams
      ? source
      : new URL(source instanceof URL ? source : source.url).searchParams;
  return (params.get(name) ?? "").replaceAll("\0", "");
}

/** The text of `?q=`. */
export function searchText(source: Request | URL | URLSearchParams): string {
  return textParam(source, "q");
}
