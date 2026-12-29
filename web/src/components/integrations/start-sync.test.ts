import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { startSync, SyncError } from "./start-sync";

const RUN = "11111111-1111-4111-8111-111111111111";
const HISTORY = "/api/integrations/sync-history";

let answer: () => Response;
let history: Array<(url: string) => Response>;
const fetchMock = vi.fn(async (url: string, _init?: RequestInit) => {
  if (url === "/api/integrations/hevy/sync") {
    return answer();
  }
  if (new URL(url, "http://localhost").pathname === HISTORY) {
    return (history.length > 1 ? history.shift()! : history[0]!)(url);
  }
  throw new Error(`Unexpected fetch ${url}`);
});

const page =
  (...runs: object[]) =>
  () =>
    Response.json({ runs, nextCursor: null });
const run = (status: string, rest: object = {}) => ({
  id: RUN,
  status,
  changes: null,
  problems: null,
  error: null,
  ...rest,
});
const reads = () =>
  fetchMock.mock.calls.filter(([url]) => url.startsWith(HISTORY)).length;

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal("fetch", fetchMock);
  fetchMock.mockClear();
  answer = () => Response.json({ runId: RUN }, { status: 202 });
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

async function settled<T>(work: Promise<T>) {
  const result = work.then(
    (value) => ({ value }),
    (error: unknown) => ({ error })
  );
  await vi.runAllTimersAsync();
  return result;
}

describe("startSync", () => {
  it("reads nothing more after a quick sync", async () => {
    answer = () => Response.json({ inserted: 3, updated: 1, skipped: 9 });
    expect(await settled(startSync("hevy"))).toEqual({
      value: { finished: true, description: "3 new, 1 updated, 9 skipped" },
    });
    expect(fetchMock).toHaveBeenCalledOnce();
  });

  it("follows a long sync until it is done", async () => {
    history = [
      page(run("running")),
      () => new Response("", { status: 502 }),
      page(
        { ...run("running"), id: "22222222-2222-4222-8222-222222222222" },
        run("done", { changes: "2 workouts added", problems: "1 failed" })
      ),
    ];
    expect(await settled(startSync("hevy"))).toEqual({
      value: { finished: true, description: "2 workouts added. 1 failed" },
    });
    expect(reads()).toBe(3);
  });

  it("reads less often after a minute, and not in a hidden tab", async () => {
    history = [page(run("running"))];
    const sync = startSync("hevy");
    await vi.advanceTimersByTimeAsync(60_000);
    expect(reads()).toBe(30);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(reads()).toBe(42);
    const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(true);
    history = [page(run("done"))];
    await vi.advanceTimersByTimeAsync(10 * 60_000);
    expect(reads()).toBe(42);
    hidden.mockRestore();
    await vi.advanceTimersByTimeAsync(5_000);
    expect(reads()).toBe(43);
    expect(await sync).toEqual({
      finished: true,
      description: "No changes",
    });
  });

  it("fails with the reason in the history", async () => {
    history = [page(run("failed", { error: "Hevy didn't respond." }))];
    expect(await settled(startSync("hevy"))).toEqual({
      error: new SyncError("Hevy didn't respond."),
    });
  });

  it("finds its run after many later ones, back in the tab", async () => {
    // GitHub's import: each run starts the next one.
    const later = Array.from({ length: 12 }, (_, index) => ({
      ...run("done"),
      id: `22222222-2222-4222-8222-${String(index).padStart(12, "0")}`,
    }));
    const all = [...later, run("done", { changes: "40 commits added" })];
    history = [
      (url) => {
        const wanted = new URL(url, "http://localhost").searchParams.get("run");
        return page(
          ...(wanted ? all.filter(({ id }) => id === wanted) : all.slice(0, 10))
        )();
      },
    ];
    expect(await settled(startSync("hevy"))).toEqual({
      value: { finished: true, description: "40 commits added" },
    });
  });

  it("doesn't call a sync failed because its run is gone", async () => {
    // Disconnecting a service takes its history away.
    history = [page()];
    expect(await settled(startSync("hevy"))).toEqual({
      value: {
        finished: false,
        description: "Kamille can't tell how it ended.",
      },
    });
    expect(reads()).toBe(1);
  });

  it("doesn't call a sync failed because its state can't be read", async () => {
    history = [() => new Response("", { status: 502 })];
    expect(await settled(startSync("hevy"))).toEqual({
      value: {
        finished: false,
        description: "It continues in the background.",
      },
    });
    expect(reads()).toBe(5);
  });

  it("says why a sync can't start", async () => {
    answer = () =>
      Response.json({ error: "Synced moments ago." }, { status: 429 });
    expect(await settled(startSync("hevy"))).toEqual({
      error: new SyncError("Synced moments ago."),
    });
  });
});
