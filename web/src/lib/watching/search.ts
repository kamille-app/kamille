import type { ScreenKind } from "@/lib/watching/constants";

export type SearchKey = {
  kind: ScreenKind;
  tmdbId: number;
};

export function searchKey(kind: ScreenKind, tmdbId: number): string {
  return `${kind}:${tmdbId}`;
}

/**
 * TMDB's order comes first. A title already in the catalog is returned once,
 * as the stored row, even when TMDB also returned it.
 */
export function mergeSearchHits<T extends SearchKey>(
  remoteOrder: readonly SearchKey[],
  storedByKey: ReadonlyMap<string, T>,
  localMatches: readonly T[]
): T[] {
  const seen = new Set<string>();
  const merged: T[] = [];
  const push = (row: T | undefined) => {
    if (!row) {
      return;
    }
    const key = searchKey(row.kind, row.tmdbId);
    if (seen.has(key)) {
      return;
    }
    seen.add(key);
    merged.push(row);
  };
  for (const hit of remoteOrder) {
    push(storedByKey.get(searchKey(hit.kind, hit.tmdbId)));
  }
  for (const row of localMatches) {
    push(row);
  }
  return merged;
}
