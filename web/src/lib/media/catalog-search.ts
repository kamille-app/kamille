/** Only the website offers the choice to widen a local search. */
export type CatalogResults<T> = {
  results: T[];
  source: "local" | "provider" | "fallback";
};

export function normalizeSearchQuery(query: string): string {
  return query.normalize("NFKC").toLowerCase().replace(/\s+/g, " ").trim();
}

/** Avoid a full scan when there is no selective substring to index. */
export function shortTitlePrefix(query: string): string | null {
  const value = normalizeSearchQuery(query);
  if (!value || /[\p{L}\p{N}]{4}/u.test(value)) return null;
  return `${value.replace(/[\\%_]/g, "\\$&")}%`;
}

/** Same-name remakes or multiple aliases of a single title do not establish
 * coverage. Only count distinct suggestions for a useful title prefix. */
export function hasLocalMatch<T>(
  query: string,
  rows: readonly T[],
  names: (row: T) => (string | null)[]
): boolean {
  const needle = normalizeSearchQuery(query);
  if (needle.length < 3) return false;
  const suggestions = new Set<string>();
  for (const row of rows) {
    const match = names(row)
      .map((name) => normalizeSearchQuery(name ?? ""))
      .find((name) => name.startsWith(needle));
    if (match) suggestions.add(match);
    if (suggestions.size >= 3) return true;
  }
  return false;
}
