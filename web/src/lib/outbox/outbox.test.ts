import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { forgetSignedOutStorage } from "@/lib/auth/account-storage";
import {
  createOutbox,
  type NewOutboxItem,
  OUTBOX_LIMIT,
  OUTBOX_MAX_AGE_MS,
  OUTBOX_PREFIX,
  type OutboxItem,
  type SendResult,
  sendOutboxItem,
} from "./outbox";

const save = (title: string): NewOutboxItem => ({
  kind: "task",
  url: "/api/tasks",
  body: { content: title, clientRequestId: `key-${title}` },
  title,
});

const SENT: SendResult = { kind: "sent", data: { ok: true } };
let online: boolean;
let now: number;
let lock: Promise<unknown>;
let sent: string[];
let answer: (item: OutboxItem) => SendResult | Promise<SendResult>;

/** One browser window: its own outbox on the shared storage. */
function openWindow(
  user = "sam",
  asked: () => string | undefined = () => user
) {
  const box = createOutbox({
    storage: () => localStorage,
    send: async (item) => {
      sent.push(item.title);
      return answer(item);
    },
    online: () => online,
    now: () => now,
    exclusive: (work) => {
      const run = lock.then(work);
      lock = run.catch(() => undefined);
      return run;
    },
  });
  const check = vi.fn(async () => asked());
  const onSent = vi.fn();
  const onRefused = vi.fn();
  const close = box.open(user, check, { onSent, onRefused });
  return { ...box, check, onSent, onRefused, close };
}

const titles = (items: readonly OutboxItem[]) =>
  items.map(({ title }) => title);
const stored = () =>
  Object.keys(localStorage).filter((key) => key.startsWith(OUTBOX_PREFIX));

beforeEach(() => {
  vi.useFakeTimers();
  localStorage.clear();
  online = true;
  now = Date.UTC(2026, 11, 24, 12);
  lock = Promise.resolve();
  sent = [];
  answer = () => SENT;
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

async function addOffline(box: ReturnType<typeof openWindow>, names: string[]) {
  online = false;
  for (const name of names) {
    expect(await box.submit(save(name))).toMatchObject({ state: "waiting" });
  }
  await box.flush();
}

describe("sending", () => {
  it("answers at once with a connection, and keeps nothing", async () => {
    const box = openWindow();
    expect(await box.submit(save("a"))).toEqual({
      state: "sent",
      data: { ok: true },
    });
    expect(stored()).toEqual([]);
    expect(box.onSent).not.toHaveBeenCalled();
  });

  it("keeps saves without one, and sends them in the order of the taps", async () => {
    const box = openWindow();
    await addOffline(box, ["a", "b", "c"]);
    expect(sent).toEqual([]);
    expect(box.items().every(({ waiting }) => waiting)).toBe(true);
    // A clock that was set back does not change the order.
    now -= 60_000;
    await addOffline(box, ["d"]);
    online = true;
    await box.flush();
    expect(sent).toEqual(["a", "b", "c", "d"]);
    expect(stored()).toEqual([]);
    expect(box.onSent).toHaveBeenCalledTimes(4);
  });

  it("keeps them when the page is closed, and sends them when it opens again", async () => {
    const first = openWindow();
    await addOffline(first, ["a"]);
    first.close();
    online = true;
    await openWindow().flush();
    expect(sent).toEqual(["a"]);
  });

  it("sends the same body and key again after a lost answer", async () => {
    const box = openWindow();
    const bodies: unknown[] = [];
    answer = ({ body }) => {
      bodies.push(body);
      return bodies.length === 1 ? { kind: "lost" } : SENT;
    };
    const result = await box.submit(save("a"));
    expect(result).toMatchObject({ state: "waiting" });
    expect(box.items()[0]).toMatchObject({ maybeSent: true, waiting: true });
    await vi.advanceTimersByTimeAsync(5_000);
    expect(bodies).toHaveLength(2);
    expect(bodies[1]).toEqual(bodies[0]);
    expect(stored()).toEqual([]);
  });

  it("stops at a lost connection, so that a later save cannot overtake", async () => {
    const box = openWindow();
    await addOffline(box, ["a", "b"]);
    online = true;
    answer = () => ({ kind: "lost" });
    await box.flush();
    expect(sent).toEqual(["a"]);
    expect(titles(box.items())).toEqual(["a", "b"]);
  });

  it("tries less and less often, and not at all while offline", async () => {
    const box = openWindow();
    answer = () => ({ kind: "lost" });
    await box.submit(save("a"));
    await vi.advanceTimersByTimeAsync(5_000);
    await vi.advanceTimersByTimeAsync(5_000);
    expect(sent).toHaveLength(2);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(sent).toHaveLength(3);
    online = false;
    await vi.advanceTimersByTimeAsync(3_600_000);
    expect(sent).toHaveLength(3);
  });

  it("does not make a second tap wait for a connection that just failed", async () => {
    const box = openWindow();
    answer = () => ({ kind: "lost" });
    await box.submit(save("a"));
    answer = () => new Promise(() => undefined);
    expect(await box.submit(save("b"))).toMatchObject({ state: "waiting" });
  });

  it("sends without keeping when the storage is full or blocked", async () => {
    const box = openWindow();
    const names = Array.from({ length: OUTBOX_LIMIT }, (_, i) => `t${i}`);
    await addOffline(box, names);
    answer = () => ({ kind: "lost" });
    await expect(box.submit(save("over"))).rejects.toThrow(TypeError);
    expect(stored()).toHaveLength(OUTBOX_LIMIT);
  });
});

describe("a refusal", () => {
  const refusal: SendResult = {
    kind: "refused",
    message: "That project was deleted.",
  };

  it("goes back to the form when the person is still there", async () => {
    const box = openWindow();
    answer = () => refusal;
    await expect(box.submit(save("a"))).rejects.toThrow(
      "That project was deleted."
    );
    expect(stored()).toEqual([]);
  });

  it("is kept and told after waiting, and does not hold up the next one", async () => {
    const box = openWindow();
    await addOffline(box, ["a", "b"]);
    online = true;
    answer = ({ title }) => (title === "a" ? refusal : SENT);
    await box.flush();
    expect(sent).toEqual(["a", "b"]);
    expect(box.items()).toMatchObject([
      { title: "a", refused: "That project was deleted.", waiting: false },
    ]);
    expect(box.onRefused).toHaveBeenCalledOnce();
    await box.flush();
    expect(sent).toEqual(["a", "b"]);
    answer = () => SENT;
    await box.retry(box.items()[0]!);
    expect(stored()).toEqual([]);
  });

  it("follows after a server failed on it five times", async () => {
    const box = openWindow();
    await addOffline(box, ["bad", "good"]);
    online = true;
    answer = ({ title }) =>
      title === "bad" ? { kind: "later", failed: true } : SENT;
    for (let i = 0; i < 5; i++) {
      await box.flush();
    }
    expect(sent.at(-1)).toBe("good");
    expect(box.items()).toMatchObject([
      { title: "bad", refused: "Kamille could not save this." },
    ]);
  });

  it("never follows from a busy server, which says when to come back", async () => {
    const box = openWindow();
    answer = () => ({ kind: "later", failed: false, afterMs: 20_000 });
    await box.submit(save("a"));
    await vi.advanceTimersByTimeAsync(19_000);
    expect(sent).toHaveLength(1);
    answer = () => SENT;
    await vi.advanceTimersByTimeAsync(1_000);
    expect(sent).toHaveLength(2);
    expect(stored()).toEqual([]);
  });

  it("asks before it sends what waited for more than a week", async () => {
    const box = openWindow();
    await addOffline(box, ["a"]);
    online = true;
    now += OUTBOX_MAX_AGE_MS + 1;
    await box.flush();
    expect(sent).toEqual([]);
    expect(box.items()[0]?.refused).toMatch(/more than a week/);
    await box.retry(box.items()[0]!);
    expect(sent).toEqual(["a"]);
  });
});

describe("accounts", () => {
  it("keeps the save after a 401, and asks who is signed in", async () => {
    const box = openWindow();
    answer = () => ({ kind: "signed-out" });
    expect(await box.submit(save("a"))).toMatchObject({ state: "waiting" });
    expect(box.check).toHaveBeenCalled();
    expect(stored()).toHaveLength(1);
  });

  it("is cleared with the sign-out, and says how many", async () => {
    const box = openWindow();
    await addOffline(box, ["a", "b"]);
    expect(forgetSignedOutStorage()).toBe(2);
    online = true;
    await box.flush();
    expect(sent).toEqual([]);
    expect(box.items()).toEqual([]);
  });

  it("does not bring back a save that was cleared while it was on its way", async () => {
    const box = openWindow();
    let lose: (result: SendResult) => void = () => undefined;
    answer = () => new Promise((resolve) => (lose = resolve));
    const result = box.submit(save("a"));
    const failed = expect(result).rejects.toThrow(TypeError);
    await vi.advanceTimersByTimeAsync(0);
    forgetSignedOutStorage();
    lose({ kind: "lost" });
    await failed;
    expect(stored()).toEqual([]);
  });

  it("never sends one person's saves for another", async () => {
    const sam = openWindow("sam");
    await addOffline(sam, ["a"]);
    sam.close();
    online = true;
    // Alex opens the app in this browser while Sam's save is still here.
    await openWindow("alex").flush();
    // Sam's window is still open, but the cookie is Alex's by now.
    await openWindow("sam", () => "alex").flush();
    expect(sent).toEqual([]);
    expect(stored()).toHaveLength(1);
  });

  it("waits when nobody can say who is signed in", async () => {
    const box = openWindow("sam", () => undefined);
    await addOffline(box, ["a"]);
    online = true;
    await box.flush();
    expect(sent).toEqual([]);
    expect(box.items()).toHaveLength(1);
  });

  it("gets one more chance before a sign-out, but not for long", async () => {
    const box = openWindow();
    await addOffline(box, ["a"]);
    online = true;
    await box.settle(4000);
    expect(sent).toEqual(["a"]);
    await addOffline(box, ["b"]);
    online = true;
    answer = () => new Promise(() => undefined);
    const done = vi.fn();
    void box.settle(4000).then(done);
    await vi.advanceTimersByTimeAsync(4000);
    expect(done).toHaveBeenCalled();
  });
});

describe("two windows", () => {
  it("send each save once", async () => {
    const one = openWindow();
    const two = openWindow();
    await addOffline(one, ["a"]);
    await addOffline(two, ["b"]);
    online = true;
    await Promise.all([one.flush(), two.flush()]);
    expect(sent).toEqual(["a", "b"]);
    expect(stored()).toEqual([]);
  });

  it("leave a save that was just tapped to its own window", async () => {
    const one = openWindow();
    const two = openWindow();
    await addOffline(one, ["old"]);
    online = true;
    let finish: (result: SendResult) => void = () => undefined;
    answer = () => new Promise((resolve) => (finish = resolve));
    const flushing = one.flush();
    await vi.advanceTimersByTimeAsync(0);
    const tapped = two.submit(save("new"));
    answer = () => SENT;
    finish(SENT);
    await flushing;
    expect(await tapped).toMatchObject({ state: "sent" });
    expect(sent).toEqual(["old", "new"]);
  });
});

describe("answers", () => {
  const item = { url: "/api/tasks", body: {} } as OutboxItem;
  const reply = (body: BodyInit | null, init?: ResponseInit) =>
    vi.stubGlobal("fetch", async () => new Response(body, init));

  it.each([
    [201, '{"task":{}}', "sent"],
    // A sign-in page of a public network.
    [200, "<html>", "lost"],
    [400, '{"error":"No"}', "refused"],
    [404, '{"error":"No"}', "refused"],
    [409, '{"error":"No"}', "refused"],
    [401, "{}", "signed-out"],
    [429, "{}", "later"],
    [500, "", "later"],
    [503, "{}", "later"],
  ])("%i with %s is %s", async (status, body, kind) => {
    reply(body, { status });
    expect(await sendOutboxItem(item)).toMatchObject({ kind });
  });

  it("reads why, and when to come back", async () => {
    reply('{"error":"That project was deleted."}', { status: 400 });
    expect(await sendOutboxItem(item)).toEqual({
      kind: "refused",
      message: "That project was deleted.",
    });
    reply("{}", { status: 503, headers: { "Retry-After": "2" } });
    expect(await sendOutboxItem(item)).toEqual({
      kind: "later",
      failed: false,
      afterMs: 2000,
    });
  });

  it("counts a dropped connection as lost", async () => {
    vi.stubGlobal("fetch", async () => {
      throw new TypeError("Failed to fetch");
    });
    expect(await sendOutboxItem(item)).toEqual({ kind: "lost" });
  });
});
