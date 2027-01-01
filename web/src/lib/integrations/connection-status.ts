import { format, isSameDay } from "date-fns";

// Only providers with an adapter and a working connect route.
export const CONNECTABLE_SERVICE_SLUGS = [
  "hevy",
  "strava",
  "whoop",
  "spotify",
  "todoist",
  "hardcover",
  "github",
  "google-calendar",
] as const;

export type ConnectionStatus =
  | "connected"
  | "rate_limited"
  | "sync_failed"
  | "needs_reconnect"
  | "not_connected"
  | "unavailable"
  | "unknown";

export type AccountSync = {
  lastStatus: string | null;
  lastError: string | null;
  /** A part that failed, and when it is tried again. */
  waiting?: { what: string; at: string } | null;
};

export type StatusAccount = {
  providerSlug?: string;
  status: string;
  lastError: string | null;
  sync?: AccountSync | null;
  /** When a sync that Strava's limit stopped goes on. */
  syncContinuesAt?: string | null;
  /** Older data is still arriving, over several syncs. */
  syncIsCatchingUp?: boolean;
};

const STATUS_LABEL: Record<ConnectionStatus, string> = {
  connected: "Connected",
  rate_limited: "Rate limited",
  sync_failed: "Sync failed",
  needs_reconnect: "Needs reconnecting",
  not_connected: "Not connected",
  unavailable: "Not available yet",
  unknown: "Status unavailable",
};

export function isConnectableService(slug: string): boolean {
  return (CONNECTABLE_SERVICE_SLUGS as readonly string[]).includes(slug);
}

export function serviceKindLabel(authType: string): "Sync" | "API key" {
  return authType === "api_key" ? "API key" : "Sync";
}

/**
 * A service is rate-limited when the last sync was stopped by its own
 * 429, not by Kamille's one-minute cooldown.
 *
 * Sync errors come from the accounts API. A manual sync requested too
 * soon returns a cooldown response without changing that account's status.
 */
export function isProviderRateLimited(
  sync: AccountSync | null | undefined
): boolean {
  // GitHub records its pause as its own status and keeps syncing after it.
  if (sync?.lastStatus === "rate_limited") {
    return true;
  }
  return (
    sync?.lastStatus === "error" &&
    typeof sync.lastError === "string" &&
    (/HTTP 429\b/.test(sync.lastError) ||
      sync.lastError.includes("asked Kamille to slow down"))
  );
}

function hasText(value: string | null | undefined): boolean {
  return typeof value === "string" && value.trim().length > 0;
}

export function serviceConnectionStatus(
  slug: string,
  account: StatusAccount | undefined,
  accountsLoaded: boolean,
  available = true
): ConnectionStatus {
  if (!available || !isConnectableService(slug)) {
    return "unavailable";
  }
  if (!accountsLoaded) {
    return "unknown";
  }
  if (
    !account ||
    (account.status !== "connected" && account.status !== "error")
  ) {
    return "not_connected";
  }
  if (account.status === "error") {
    return "needs_reconnect";
  }
  if (
    (slug === "strava" ||
      slug === "spotify" ||
      slug === "github" ||
      slug === "google-calendar") &&
    isProviderRateLimited(account.sync)
  ) {
    return "rate_limited";
  }
  // Hevy and Strava record a failed sync on the sync row. Whoop leaves
  // that row alone and writes integration_accounts.last_error instead,
  // keeping status "connected" unless the failure was auth.
  if (account.sync?.lastStatus === "error" || hasText(account.lastError)) {
    return "sync_failed";
  }
  return "connected";
}

export function statusLabel(status: ConnectionStatus): string {
  return STATUS_LABEL[status];
}

export function statusDot(
  status: ConnectionStatus
): "green" | "amber" | "red" | null {
  switch (status) {
    case "connected":
      return "green";
    case "rate_limited":
      return "amber";
    case "sync_failed":
    case "needs_reconnect":
      return "red";
    default:
      return null;
  }
}

export function isLinkedStatus(status: ConnectionStatus): boolean {
  return (
    status === "connected" ||
    status === "rate_limited" ||
    status === "sync_failed" ||
    status === "needs_reconnect"
  );
}

/** Strava rows a disconnect erases. Null while the count is loading. */
export type StravaStoredCounts = {
  activities: number;
  deleted: number;
  photos: number;
};

function plural(count: number, one: string, many: string): string {
  return `${count.toLocaleString("en-US")} ${count === 1 ? one : many}`;
}

/** What disconnecting Strava erases, in plain words, before the click. */
export function stravaErasureText(counts: StravaStoredCounts | null): string {
  const what =
    counts === null
      ? "every activity it copied from Strava"
      : counts.activities === 0
        ? "anything it copied from Strava (there are no Strava activities in Kamille now)"
        : `the ${plural(counts.activities, "activity", "activities")} it copied from Strava`;
  const hidden =
    counts && counts.deleted > 0
      ? ` This includes ${plural(counts.deleted, "activity", "activities")} you already deleted in Kamille.`
      : "";
  return `Kamille will ask Strava to remove its access and permanently delete ${what}, with their routes, photos, comments and kudos.${hidden} They stay on Strava. This cannot be undone. Reconnecting later imports them again.`;
}

export function disconnectCopy(
  subject: {
    type: "service" | "app";
    slug?: string;
    name: string;
  },
  strava: StravaStoredCounts | null = null
): { title: string; body: string } {
  const title = `Disconnect ${subject.name}?`;
  if (subject.type === "app") {
    return {
      title,
      body: "Kamille will revoke this app's access. It loses access at once.",
    };
  }
  if (subject.slug === "strava") {
    return {
      title,
      body: stravaErasureText(strava),
    };
  }
  if (subject.slug === "hevy") {
    return {
      title,
      body: "Kamille will delete the stored API key and stop syncing. Workouts already synced stay on Kamille.",
    };
  }
  if (subject.slug === "spotify") {
    return {
      title,
      body: "Kamille will stop syncing and immediately delete your Spotify credentials, listening history, top tracks, artists, and playlists from Kamille. Nothing changes on Spotify.",
    };
  }
  if (subject.slug === "todoist") {
    return {
      title,
      body: "Kamille will revoke its access at Todoist and stop syncing. Tasks already imported stay on Kamille, and nothing changes in Todoist.",
    };
  }
  if (subject.slug === "hardcover") {
    return {
      title,
      body: "Kamille will revoke its access at Hardcover and stop using that account. Books already saved stay on Kamille, and nothing is removed from Hardcover.",
    };
  }
  if (subject.slug === "github") {
    return {
      title,
      body: "Kamille will revoke its access at GitHub and delete your GitHub activity on Kamille: daily counts, repositories and pull requests. Nothing changes on GitHub. To remove the app from your account or organizations too, uninstall it in GitHub's settings.",
    };
  }
  if (subject.slug === "google-calendar") {
    return {
      title,
      body: "Kamille will stop syncing and immediately delete your calendars, their events and its access to them from Kamille. Nothing changes in Google Calendar. Kamille then asks Google to end its access, which also disconnects any other Kamille account that uses the same Google Account. If Google cannot be asked, your Google Account still lists Kamille until you remove it there.",
    };
  }
  if (subject.slug === "whoop") {
    return {
      title,
      body: "Kamille will revoke access at Whoop and delete the synced Whoop data on Kamille, including recovery, sleep, strain, workouts, and body measurements.",
    };
  }
  return {
    title,
    body: "Kamille will delete the stored access and stop syncing.",
  };
}

/** What still arrives, by service. */
const ARRIVING: Record<string, string> = {
  strava: "Older activities are still arriving.",
  whoop: "Older days are still arriving.",
};

/**
 * That older data is still arriving, and why a sync of this person waits, and
 * until when. The time is left out once it has come: the next sync takes it
 * away or sets another.
 */
export function waitingText(
  account: StatusAccount | undefined,
  now = new Date()
): string | null {
  const at = new Date(account?.syncContinuesAt ?? Number.NaN);
  // Another failure is what the person has to know then.
  const hasFailed =
    account?.status !== "connected" ||
    hasText(account.lastError) ||
    (account.sync?.lastStatus === "error" &&
      !isProviderRateLimited(account.sync));
  if (hasFailed) {
    return null;
  }
  const arriving = account.syncIsCatchingUp
    ? (ARRIVING[account.providerSlug ?? ""] ?? null)
    : null;
  if (!(at > now)) {
    return arriving;
  }
  const time = isSameDay(at, now)
    ? `at ${format(at, "h:mm a")}`
    : `on ${format(at, "MMM d 'at' h:mm a")}`;
  const waits = `Your sync goes on ${time}. Strava limits how much Kamille can read at once.`;
  return arriving ? `${arriving} ${waits}` : waits;
}

export function failureText(account: StatusAccount | undefined): string | null {
  if (
    !account ||
    (isProviderRateLimited(account.sync) && waitingText(account))
  ) {
    return null;
  }
  if (account.sync?.lastStatus === "error" && hasText(account.sync.lastError)) {
    return account.sync.lastError;
  }
  if (hasText(account.lastError)) {
    return account.lastError;
  }
  return null;
}
