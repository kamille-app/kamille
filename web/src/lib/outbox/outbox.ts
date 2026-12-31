/**
 * Saves that could not be sent, kept in this browser until they are. Only
 * requests that carry a key of their own belong here: sending one twice must
 * add nothing twice, because a lost answer looks like a request that never
 * arrived.
 *
 * Every save is its own storage entry. Two windows can add and remove at the
 * same time without writing over each other's list.
 */

/** Listed in `account-storage.ts`, which clears it when nobody is signed in. */
export const OUTBOX_PREFIX = "kamille.outbox.";

/** More than this is no short loss of connection. */
export const OUTBOX_LIMIT = 50;

/** After this long the person decides, as the day may have been filled in. */
export const OUTBOX_MAX_AGE_MS = 7 * 24 * 60 * 60_000;

/** How long a request may take before it counts as lost. */
export const OUTBOX_TIMEOUT_MS = 15_000;

/**
 * A save this new that is not waiting belongs to the window it was tapped in,
 * which is about to send it and has a form open for the answer.
 */
const FRESH_MS = OUTBOX_TIMEOUT_MS + 5_000;

/** Between tries while a window is open and the browser is online. */
const RETRY_MS = [5_000, 15_000, 60_000, 5 * 60_000] as const;

/** A save the server fails on this often would hold up the others for good. */
const MAX_SERVER_ERRORS = 5;

export type OutboxKind = "water" | "food" | "task";

export type NewOutboxItem = {
  kind: OutboxKind;
  url: string;
  /** Sent as it is, with the times and the day of the tap. */
  body: Record<string, unknown>;
  /** What the person sees: "Oats", "250 ml of water". */
  title: string;
  /** Beside it: "8 AM", "Inbox". */
  note?: string;
  /** The day it was logged on, for a page that shows one day. */
  day?: string;
};

export type OutboxItem = NewOutboxItem & {
  id: string;
  userId: string;
  /** Place in the queue. Counts up, so a changed clock moves nothing. */
  order: number;
  addedAt: number;
  /** Not on its way at this moment: shown as waiting. */
  waiting: boolean;
  /** A request went out and no answer came back: it may have arrived. */
  maybeSent: boolean;
  serverErrors: number;
  /** Why it is not sent any more until the person says so. */
  refused?: string;
  /** The person asked to send it, whatever its age. */
  confirmed?: boolean;
};

export type SendResult =
  | { kind: "sent"; data: unknown }
  /** No answer. It may have arrived all the same. */
  | { kind: "lost" }
  /** The server is busy or failed, and may take it later. */
  | { kind: "later"; failed: boolean; afterMs?: number }
  | { kind: "signed-out" }
  | { kind: "refused"; message: string };

export type Submitted<T> =
  { state: "sent"; data: T } | { state: "waiting"; item: OutboxItem };

type Store = Pick<Storage, "getItem" | "setItem" | "removeItem" | "key"> & {
  readonly length: number;
};

type Options = {
  storage: () => Store;
  send: (item: OutboxItem) => Promise<SendResult>;
  online: () => boolean;
  now: () => number;
  /** Lets one window send at a time. */
  exclusive: (work: () => Promise<void>) => Promise<void>;
};

/** Who is signed in now, asked of the server. Undefined without an answer. */
type CheckAccount = () => Promise<string | null | undefined>;

export type OutboxEvents = {
  onSending?: (item: OutboxItem, sending: boolean) => void;
  /** Sent after waiting. A save sent at once answers its caller instead. */
  onSent?: (item: OutboxItem) => void;
  onRefused?: (item: OutboxItem) => void;
};

type Waiter = {
  resolve: (result: Submitted<unknown>) => void;
  reject: (error: Error) => void;
};

function parse(raw: string | null): OutboxItem | null {
  try {
    const item = JSON.parse(raw ?? "") as OutboxItem;
    return typeof item.id === "string" &&
      typeof item.userId === "string" &&
      typeof item.url === "string" &&
      typeof item.order === "number"
      ? item
      : null;
  } catch {
    return null;
  }
}

const NOTHING: readonly OutboxItem[] = [];

export function createOutbox(options: Options) {
  let account: { id: string; check: CheckAccount } | null = null;
  let events: OutboxEvents = {};
  let running: Promise<void> | null = null;
  let again = false;
  let failures = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let shown: readonly OutboxItem[] = NOTHING;
  const waiters = new Map<string, Waiter>();
  const listeners = new Set<() => void>();

  const keyOf = (item: Pick<OutboxItem, "id" | "userId">) =>
    `${OUTBOX_PREFIX}${item.userId}.${item.id}`;

  /** Everything this account has here, first tapped first. */
  function read(): OutboxItem[] {
    if (!account) {
      return [];
    }
    const items: OutboxItem[] = [];
    try {
      const storage = options.storage();
      for (let index = 0; index < storage.length; index++) {
        const key = storage.key(index);
        if (key?.startsWith(`${OUTBOX_PREFIX}${account.id}.`)) {
          const item = parse(storage.getItem(key));
          // The name of the entry is not trusted to say whose it is.
          if (item?.userId === account.id) {
            items.push(item);
          }
        }
      }
    } catch {
      // Blocked storage holds nothing.
    }
    return items.sort((a, b) => a.order - b.order || (a.id < b.id ? -1 : 1));
  }

  /** Looks at the storage again, and tells the pages. */
  function refresh() {
    const next = read();
    if (JSON.stringify(next) !== JSON.stringify(shown)) {
      shown = next.length > 0 ? next : NOTHING;
      for (const listener of listeners) {
        listener();
      }
    }
  }

  function write(item: OutboxItem): boolean {
    try {
      options.storage().setItem(keyOf(item), JSON.stringify(item));
      return true;
    } catch {
      return false;
    }
  }

  const current = (item: OutboxItem): OutboxItem | null => {
    try {
      return parse(options.storage().getItem(keyOf(item)));
    } catch {
      return null;
    }
  };

  /** Never brings back a save that was removed or cleared meanwhile. */
  function change(item: OutboxItem, patch: Partial<OutboxItem>) {
    const now = current(item);
    if (now) {
      write({ ...now, ...patch });
    }
  }

  function drop(item: OutboxItem) {
    try {
      options.storage().removeItem(keyOf(item));
    } catch {
      // Blocked storage holds nothing.
    }
  }

  /** Whoever tapped is told that it waits. The rest is shown as waiting. */
  function wait() {
    for (const item of read()) {
      if (!(item.waiting || item.refused)) {
        change(item, { waiting: true });
      }
    }
    refresh();
    for (const [id, waiter] of waiters) {
      const item = shown.find((candidate) => candidate.id === id);
      if (item) {
        waiters.delete(id);
        waiter.resolve({ state: "waiting", item });
      }
    }
  }

  function retryLater(afterMs?: number) {
    clearTimeout(timer);
    // Asking again while this ran is no reason to try again at once.
    again = false;
    if (!options.online()) {
      // The browser says when it is back.
      return;
    }
    const pause = RETRY_MS[Math.min(failures, RETRY_MS.length - 1)];
    failures += 1;
    timer = setTimeout(() => void flush(), Math.max(pause ?? 0, afterMs ?? 0));
  }

  function refuse(item: OutboxItem, message: string) {
    const waiter = waiters.get(item.id);
    if (waiter) {
      // The form is still open and says it, with what was typed still there.
      waiters.delete(item.id);
      drop(item);
      waiter.reject(new Error(message));
      return;
    }
    change(item, { refused: message, waiting: false });
    const refused = current(item);
    if (refused) {
      events.onRefused?.(refused);
    }
  }

  const tappedElsewhere = (item: OutboxItem) =>
    !(item.waiting || waiters.has(item.id)) &&
    options.now() - item.addedAt < FRESH_MS;

  /** A save that was cleared before its turn gets no answer any more. */
  function giveUpOnCleared() {
    const kept = new Set(read().map(({ id }) => id));
    for (const [id, waiter] of waiters) {
      if (!kept.has(id)) {
        waiters.delete(id);
        waiter.reject(new TypeError("Failed to fetch"));
      }
    }
  }

  async function sendAll() {
    const tried = new Set<string>();
    let checked = false;
    for (;;) {
      const sender = account;
      const left = read().filter(
        ({ id, refused }) => !(refused || tried.has(id))
      );
      const item = left.find((candidate) => !tappedElsewhere(candidate));
      if (!(sender && item)) {
        if (left.length > 0) {
          retryLater(FRESH_MS);
        }
        return;
      }
      if (!options.online()) {
        wait();
        return;
      }
      if (!item.confirmed && options.now() - item.addedAt > OUTBOX_MAX_AGE_MS) {
        refuse(item, "This has waited for more than a week.");
        continue;
      }
      // The cookie may belong to someone else by now. A save that was tapped
      // a moment ago goes at once, like any other request of the page.
      if (!(checked || waiters.has(item.id))) {
        const signedIn = await sender.check().catch(() => undefined);
        if (signedIn !== sender.id) {
          wait();
          if (signedIn === undefined) {
            retryLater();
          }
          return;
        }
        checked = true;
        continue;
      }
      if (account !== sender) {
        return;
      }
      tried.add(item.id);
      events.onSending?.(item, true);
      let result: SendResult;
      try {
        result = await options.send(item);
      } finally {
        events.onSending?.(item, false);
      }
      switch (result.kind) {
        case "sent": {
          failures = 0;
          drop(item);
          const waiter = waiters.get(item.id);
          waiters.delete(item.id);
          if (waiter) {
            waiter.resolve({ state: "sent", data: result.data });
          } else {
            events.onSent?.(item);
          }
          break;
        }
        case "refused":
          refuse(item, result.message);
          break;
        case "later": {
          const serverErrors = item.serverErrors + (result.failed ? 1 : 0);
          if (serverErrors >= MAX_SERVER_ERRORS) {
            refuse(item, "Kamille could not save this.");
            break;
          }
          change(item, { serverErrors });
          wait();
          retryLater(result.afterMs);
          return;
        }
        case "signed-out":
          wait();
          // Asking makes the app notice, and leave for the sign-in page.
          void sender.check().catch(() => undefined);
          return;
        case "lost":
          change(item, { maybeSent: true });
          wait();
          retryLater();
          return;
      }
      refresh();
    }
  }

  /** Sends what waits, in order. One call at a time, in one window. */
  function flush(): Promise<void> {
    if (running) {
      again = true;
      return running;
    }
    clearTimeout(timer);
    running = (async () => {
      try {
        do {
          again = false;
          await options.exclusive(sendAll);
        } while (again);
      } finally {
        running = null;
        refresh();
        giveUpOnCleared();
      }
    })();
    return running;
  }

  return {
    /** Whose saves these are. Without an account nothing is read or sent. */
    open(id: string, check: CheckAccount, listen: OutboxEvents = {}) {
      const mine = { id, check };
      account = mine;
      events = listen;
      failures = 0;
      refresh();
      void flush();
      return () => {
        if (account === mine) {
          clearTimeout(timer);
          account = null;
          events = {};
          refresh();
        }
      };
    },

    /**
     * Keeps the save, then sends it. Rejects when the server refuses it, or
     * when it can't be kept here and can't be sent either.
     */
    async submit<T>(item: NewOutboxItem): Promise<Submitted<T>> {
      const items = read();
      const made: OutboxItem = {
        ...item,
        id: crypto.randomUUID(),
        userId: account?.id ?? "",
        order: (items.at(-1)?.order ?? 0) + 1,
        addedAt: options.now(),
        waiting: false,
        maybeSent: false,
        serverErrors: 0,
      };
      if (!account || items.length >= OUTBOX_LIMIT || !write(made)) {
        return sendWithoutKeeping<T>(made);
      }
      const result = new Promise<Submitted<unknown>>((resolve, reject) => {
        waiters.set(made.id, { resolve, reject });
      });
      if (!options.online() || failures > 0) {
        // The last try got nowhere, so nobody waits for this one at a form.
        wait();
      }
      void flush();
      return result as Promise<Submitted<T>>;
    },

    /** Forgets one save. It may still have arrived when `maybeSent` is set. */
    remove(item: OutboxItem) {
      drop(item);
      refresh();
    },

    /** Sends a refused save again. */
    retry(item: OutboxItem) {
      change(item, {
        refused: undefined,
        confirmed: true,
        waiting: true,
        serverErrors: 0,
      });
      refresh();
      return flush();
    },

    /** Tries what waits, for at most this long. */
    async settle(ms: number) {
      if (read().some(({ refused }) => !refused) && options.online()) {
        let timeout: ReturnType<typeof setTimeout> | undefined;
        await Promise.race([
          flush(),
          new Promise((resolve) => {
            timeout = setTimeout(resolve, ms);
          }),
        ]);
        clearTimeout(timeout);
      }
    },

    flush,
    refresh,
    items: () => shown,
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
  };

  async function sendWithoutKeeping<T>(
    item: OutboxItem
  ): Promise<Submitted<T>> {
    const result = await options.send(item);
    switch (result.kind) {
      case "sent":
        return { state: "sent", data: result.data as T };
      case "refused":
        throw new Error(result.message);
      case "lost":
        // `saveFailure` tells the person to look before trying again.
        throw new TypeError("Failed to fetch");
      default:
        throw new Error("Request failed");
    }
  }
}

export type Outbox = ReturnType<typeof createOutbox>;

/** Tells the answers of the server apart. */
export async function sendOutboxItem(item: OutboxItem): Promise<SendResult> {
  let response: Response;
  let body: unknown;
  try {
    response = await fetch(item.url, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(item.body),
      signal: AbortSignal.timeout(OUTBOX_TIMEOUT_MS),
    });
    body = await response.json().catch((error: unknown) => {
      // An answer without JSON is an answer. One cut off halfway is not.
      if (error instanceof SyntaxError) {
        return null;
      }
      throw error;
    });
  } catch {
    return { kind: "lost" };
  }
  const { status } = response;
  if (response.ok) {
    // The sign-in page of a public network answers too, but not in JSON.
    return body ? { kind: "sent", data: body } : { kind: "lost" };
  }
  if (status === 401) {
    return { kind: "signed-out" };
  }
  if (status === 408 || status === 425 || status === 429 || status >= 500) {
    const seconds = Number(response.headers.get("Retry-After"));
    return {
      kind: "later",
      failed: status >= 500 && status !== 503,
      ...(seconds > 0 ? { afterMs: seconds * 1000 } : {}),
    };
  }
  const { error } = (body ?? {}) as { error?: unknown };
  return {
    kind: "refused",
    message: typeof error === "string" && error ? error : "Request failed",
  };
}

/**
 * One window sends at a time. A browser without locks sends from each, which
 * the requests' own keys make harmless.
 */
async function oneWindowAtATime(work: () => Promise<void>): Promise<void> {
  if (typeof navigator !== "undefined" && navigator.locks) {
    await navigator.locks.request("kamille.outbox", work);
  } else {
    await work();
  }
}

export const outbox = createOutbox({
  storage: () => localStorage,
  send: sendOutboxItem,
  online: () => navigator.onLine,
  now: () => Date.now(),
  exclusive: oneWindowAtATime,
});
