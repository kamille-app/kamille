import {
  fetchSyncHistory,
  syncPollMs,
} from "@/components/integrations/sync-history-api";

/** Why a sync did not start or did not finish, in words for the person. */
export class SyncError extends Error {
  readonly name = "SyncError";
}

export type StartedSync = {
  /** False when it still runs and this page can't tell how it ends. */
  finished: boolean;
  /** What changed, for a toast. */
  description?: string;
  /** Only GitHub: false while older history is still being imported. */
  complete?: boolean;
};

/** Reads of the sync history that may fail before a page stops following. */
const MAX_FAILED_READS = 5;

const ON_ITS_OWN: StartedSync = {
  finished: false,
  description: "It continues in the background.",
};

type Stats = {
  inserted?: number;
  updated?: number;
  skipped?: number;
  removed?: number;
  failedCalendars?: number;
  complete?: boolean;
};

function describeStats(provider: string, stats: Stats): string | undefined {
  if (typeof stats.inserted !== "number") {
    return;
  }
  if (provider !== "google-calendar") {
    return `${stats.inserted} new, ${stats.updated} updated, ${stats.skipped} skipped`;
  }
  const failed = stats.failedCalendars ?? 0;
  const text = `${stats.inserted} new, ${stats.updated} updated, ${stats.removed ?? 0} removed`;
  return failed > 0
    ? `${text}. ${failed} ${failed === 1 ? "calendar" : "calendars"} could not be read.`
    : text;
}

async function followSync(
  provider: string,
  runId: string
): Promise<StartedSync> {
  const since = Date.now();
  for (let failedReads = 0; failedReads < MAX_FAILED_READS;) {
    const wait = syncPollMs(Date.now() - since);
    await new Promise((resolve) => setTimeout(resolve, wait));
    if (document.hidden) {
      continue;
    }
    const page = await fetchSyncHistory(
      { provider, all: true, runId },
      null
    ).catch(() => null);
    if (!page) {
      failedReads += 1;
      continue;
    }
    failedReads = 0;
    const run = page.runs.find(({ id }) => id === runId);
    if (!run) {
      // Disconnecting a service takes its history away.
      return {
        finished: false,
        description: "Kamille can't tell how it ended.",
      };
    }
    if (run.status === "running") {
      continue;
    }
    if (run.status !== "done") {
      throw new SyncError(run.error ?? "The sync was interrupted.");
    }
    const description = [run.changes ?? "No changes", run.problems]
      .filter(Boolean)
      .join(". ");
    return { finished: true, description };
  }
  return ON_ITS_OWN;
}

/**
 * Presses "Sync now" for a service and resolves when the sync is over. The
 * server answers a sync that takes long before it ends; the rest is read from
 * the sync history. Throws a `SyncError` when the sync can't start or fails.
 */
export async function startSync(provider: string): Promise<StartedSync> {
  const response = await fetch(`/api/integrations/${provider}/sync`, {
    method: "POST",
  });
  const body = (await response.json().catch(() => null)) as
    | (Stats & { error?: string; message?: string; runId?: string | null })
    | null;
  if (!response.ok) {
    throw new SyncError(body?.error || body?.message || "Sync failed");
  }
  if (response.status === 202) {
    return body?.runId ? await followSync(provider, body.runId) : ON_ITS_OWN;
  }
  return {
    finished: true,
    description: describeStats(provider, body ?? {}),
    complete: body?.complete,
  };
}
