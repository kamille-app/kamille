/**
 * The account rest length. The workout document keeps the length for this
 * session, including offline. This module remembers it for the next workout
 * and uploads it when the network allows.
 */
import { MAX_REST_SEC, MIN_REST_SEC } from "@/lib/fitness/live-workout";
import type { UnitPreferenceStorage } from "@/lib/fitness/unit-preferences";

/** Where one length was kept for whichever account set it last. */
const OLD_STORAGE_KEY = "kamille.fitness-rest-seconds";

/** Each account's own, so one that waits to be sent outlives the next one's. */
const storageKey = (userId: string) => `${OLD_STORAGE_KEY}:${userId}`;

export type StoredRestPreference = {
  seconds: number;
  pending: boolean;
  userId: string;
};

type FetchLike = (
  input: string,
  init?: { method?: string; headers?: Record<string, string>; body?: string }
) => Promise<{
  ok: boolean;
  json: () => Promise<unknown>;
}>;

export function normalizeRestSeconds(value: unknown): number | null {
  if (typeof value !== "number" || !Number.isInteger(value)) {
    return null;
  }
  if (value < MIN_REST_SEC || value > MAX_REST_SEC) {
    return null;
  }
  return value;
}

function readStoredRestRecord(
  storage: UnitPreferenceStorage,
  key: string
): { seconds: number; pending: boolean; userId: string | null } | null {
  let raw: string | null;
  try {
    raw = storage.getItem(key);
  } catch {
    return null;
  }
  if (!raw) {
    return null;
  }
  try {
    const parsed = JSON.parse(raw) as {
      seconds?: unknown;
      pending?: unknown;
      userId?: unknown;
    };
    const seconds = normalizeRestSeconds(parsed.seconds);
    if (seconds == null) {
      return null;
    }
    return {
      seconds,
      pending: parsed.pending === true,
      userId:
        typeof parsed.userId === "string" && parsed.userId
          ? parsed.userId
          : null,
    };
  } catch {
    return null;
  }
}

/** A stored length with no account, or another account's, is not this person's. */
export function readStoredRestPreference(
  storage: UnitPreferenceStorage | null,
  userId: string | null
): StoredRestPreference | null {
  if (!(storage && userId)) {
    return null;
  }
  const record =
    readStoredRestRecord(storage, storageKey(userId)) ??
    readStoredRestRecord(storage, OLD_STORAGE_KEY);
  if (!record || record.userId !== userId) {
    return null;
  }
  return {
    seconds: record.seconds,
    pending: record.pending,
    userId,
  };
}

export function writeStoredRestPreference(
  storage: UnitPreferenceStorage | null,
  value: StoredRestPreference
): void {
  if (!storage) {
    return;
  }
  try {
    storage.setItem(storageKey(value.userId), JSON.stringify(value));
  } catch {
    // Private mode should not block the workout.
  }
}

function restSecondsFromApi(data: unknown): number | null {
  if (!data || typeof data !== "object") {
    return null;
  }
  return normalizeRestSeconds(
    (data as { fitnessRestSeconds?: unknown }).fitnessRestSeconds
  );
}

/**
 * Save the account rest. Local storage is written first, so a failed request
 * still has the length. `pending` stays true until the server accepts it.
 */
export async function saveRememberedRest(
  seconds: number,
  input: {
    storage: UnitPreferenceStorage | null;
    fetchImpl?: FetchLike;
    userId: string | null;
  }
): Promise<"saved" | "pending"> {
  const normalized = normalizeRestSeconds(seconds);
  if (normalized == null || !input.userId) {
    return "pending";
  }
  writeStoredRestPreference(input.storage, {
    seconds: normalized,
    pending: true,
    userId: input.userId,
  });
  const fetchImpl = input.fetchImpl ?? fetch;
  try {
    const response = await fetchImpl("/api/fitness/preferences", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ fitnessRestSeconds: normalized }),
    });
    if (!response.ok) {
      return "pending";
    }
    writeStoredRestPreference(input.storage, {
      seconds: normalized,
      pending: false,
      userId: input.userId,
    });
    return "saved";
  } catch {
    return "pending";
  }
}

/**
 * Prefer a pending local choice over the server, then the server, then a
 * local copy from an earlier visit. A network failure keeps the local length.
 */
export async function loadRememberedRest(input: {
  storage: UnitPreferenceStorage | null;
  fetchImpl?: FetchLike;
  userId: string | null;
}): Promise<number | null> {
  if (!input.userId) {
    return null;
  }
  const own = readStoredRestPreference(input.storage, input.userId);
  if (own?.pending) {
    await saveRememberedRest(own.seconds, input);
    return own.seconds;
  }
  const fetchImpl = input.fetchImpl ?? fetch;
  try {
    const response = await fetchImpl("/api/fitness/preferences");
    if (!response.ok) {
      return own?.seconds ?? null;
    }
    const server = restSecondsFromApi(await response.json());
    const latest = readStoredRestPreference(input.storage, input.userId);
    if (latest?.pending) {
      return latest.seconds;
    }
    if (server != null) {
      writeStoredRestPreference(input.storage, {
        seconds: server,
        pending: false,
        userId: input.userId,
      });
      return server;
    }
    return latest?.seconds ?? null;
  } catch {
    return own?.seconds ?? null;
  }
}

export function browserRestStorage(): UnitPreferenceStorage | null {
  if (typeof window === "undefined") {
    return null;
  }
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}
