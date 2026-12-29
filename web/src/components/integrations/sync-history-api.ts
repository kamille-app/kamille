import type { QueryClient } from "@tanstack/react-query";

/** One run as `GET /api/integrations/sync-history` returns it. */
export type SyncHistoryRun = {
  id: string;
  provider: string;
  providerName: string;
  startedAt: string;
  finishedAt: string | null;
  status: "running" | "done" | "failed";
  changes: string | null;
  problems: string | null;
  error: string | null;
};

export type SyncHistoryService = { slug: string; name: string };

export type SyncHistoryPage = {
  runs: SyncHistoryRun[];
  nextCursor: string | null;
  services?: SyncHistoryService[];
};

export type SyncHistoryFilter = {
  /** A provider slug, or null for every service. */
  provider: string | null;
  /** Include runs that changed nothing. */
  all: boolean;
  /** Only the run with this id, however many came after it. */
  runId?: string;
};

/** How often the history reloads while a run on it is still running. */
export const SYNC_HISTORY_POLL_MS = 2_000;
/** And for one that has been running for a minute: it can take many. */
export const SYNC_HISTORY_SLOW_POLL_MS = 5_000;

export function syncPollMs(runningForMs: number): number {
  return runningForMs < 60_000
    ? SYNC_HISTORY_POLL_MS
    : SYNC_HISTORY_SLOW_POLL_MS;
}

export const syncHistoryKeys = {
  all: ["integrations", "sync-history"] as const,
  list: (filter: SyncHistoryFilter) =>
    [...syncHistoryKeys.all, filter.provider ?? "all", filter.all] as const,
};

export async function fetchSyncHistory(
  filter: SyncHistoryFilter,
  cursor: string | null,
  signal?: AbortSignal
): Promise<SyncHistoryPage> {
  const params = new URLSearchParams();
  if (filter.provider) {
    params.set("provider", filter.provider);
  }
  if (filter.all) {
    params.set("all", "1");
  }
  if (filter.runId) {
    params.set("run", filter.runId);
  }
  if (cursor) {
    params.set("cursor", cursor);
  }
  const query = params.toString();
  const response = await fetch(
    `/api/integrations/sync-history${query ? `?${query}` : ""}`,
    { signal }
  );
  if (!response.ok) {
    throw new Error("Couldn't load sync history");
  }
  return response.json();
}

/** Reloads the history, every filter included. */
export function refreshSyncHistory(queryClient: QueryClient): Promise<void> {
  return queryClient.invalidateQueries({ queryKey: syncHistoryKeys.all });
}

/** How long after a manual sync starts its run is looked for. */
export const SYNC_START_REFRESH_MS = 800;

/**
 * A manual sync just started. Its run shows as Running once the server has
 * opened it, and the history then polls until it finishes.
 */
export function refreshSyncHistorySoon(
  queryClient: QueryClient,
  delayMs = SYNC_START_REFRESH_MS
): void {
  window.setTimeout(() => {
    void refreshSyncHistory(queryClient);
  }, delayMs);
}
