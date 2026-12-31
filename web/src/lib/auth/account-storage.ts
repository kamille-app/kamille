import { OUTBOX_PREFIX } from "@/lib/outbox/outbox";

/**
 * What the app keeps in this browser about an account, beside its queries. A
 * trailing part of the key can name the account or the workout. Choices about
 * how the app looks here (theme, folded sections, the install card) say
 * nothing about anyone and stay.
 */
const ACCOUNT_KEYS = [
  OUTBOX_PREFIX,
  "kamille.live-workout.",
  "kamille.fitness-rest-seconds",
  "kamille.fitness-units",
  "kamille:music-playlists-scroll",
];

type Unsent = { userId: string | null };

/** Null when the server has it already, or when nothing can read it. */
function unsent(raw: string | null): Unsent | null {
  try {
    const { dirty, pending, userId } = JSON.parse(raw ?? "") as Record<
      string,
      unknown
    >;
    return dirty === true || pending === true
      ? { userId: typeof userId === "string" ? userId : null }
      : null;
  } catch {
    return null;
  }
}

/** Returns how many saves were still waiting in the outbox. */
function forget(keep: (copy: Unsent) => boolean): number {
  let waiting = 0;
  for (const open of [() => localStorage, () => sessionStorage]) {
    try {
      const storage = open();
      for (const key of Object.keys(storage)) {
        if (!ACCOUNT_KEYS.some((start) => key.startsWith(start))) {
          continue;
        }
        const copy = unsent(storage.getItem(key));
        if (!(copy && keep(copy))) {
          storage.removeItem(key);
          waiting += key.startsWith(OUTBOX_PREFIX) ? 1 : 0;
        }
      }
    } catch {
      // Blocked storage has nothing to forget.
    }
  }
  return waiting;
}

/**
 * Nobody is signed in here any more. Sets that were never sent are nowhere
 * else, so they wait for the person who made them to sign in again. What waits
 * in the outbox goes too: the number of those is returned, to be told.
 */
export function forgetSignedOutStorage(): number {
  return forget(() => true);
}

/**
 * The account is gone, and so is what it had not sent. Only what is known to
 * be someone else's unsent work stays.
 */
export function forgetDeletedStorage(userId: string | undefined): void {
  forget((copy) => copy.userId !== null && copy.userId !== userId);
}
