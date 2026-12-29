import {
  QueryClient,
  QueryClientProvider,
  useQuery,
} from "@tanstack/react-query";
import { act, cleanup, render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { taskKeys } from "./api";
import {
  beginTaskWrite,
  endTaskWrite,
  resetTaskLiveSyncForTests,
  setTaskDragging,
} from "./live-sync";
import {
  TASK_CHANGES_URL,
  TASK_LIVE_BACKOFF_MS,
  TASK_LIVE_POLL_MS,
  useTaskLivePoll,
} from "./use-task-live-poll";

function json(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function Probe() {
  useTaskLivePoll();
  useQuery({
    queryKey: taskKeys.projects,
    queryFn: async () => {
      taskFetches += 1;
      return [];
    },
  });
  useQuery({
    queryKey: ["task-comments", "open"],
    queryFn: async () => {
      commentFetches += 1;
      return { todoist: "ready", comments: [], notice: null };
    },
  });
  return null;
}

let revision = 0;
let pollStatus = 200;
let polls = 0;
let taskFetches = 0;
let commentFetches = 0;

beforeEach(() => {
  revision = 0;
  pollStatus = 200;
  polls = 0;
  taskFetches = 0;
  commentFetches = 0;
  resetTaskLiveSyncForTests();
  vi.useFakeTimers();
  Object.defineProperty(document, "visibilityState", {
    configurable: true,
    get: () => "visible",
  });
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url === TASK_CHANGES_URL) {
        polls += 1;
        if (pollStatus === 401) {
          return json({ error: "Unauthorized" }, 401);
        }
        if (pollStatus !== 200) {
          return json({ error: "nope" }, pollStatus);
        }
        return json({ revision });
      }
      if (url.startsWith("/api/tasks?") || url.startsWith("/api/tasks/")) {
        taskFetches += 1;
        return json({ tasks: [] });
      }
      if (url.includes("/comments")) {
        commentFetches += 1;
        return json({ todoist: "ready", comments: [], notice: null });
      }
      return json({ error: "unexpected" }, 500);
    })
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.useRealTimers();
  resetTaskLiveSyncForTests();
});

async function mount() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <Probe />
    </QueryClientProvider>
  );
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
  taskFetches = 0;
  commentFetches = 0;
  return client;
}

describe("useTaskLivePoll", () => {
  it("refetches once when the counter moves", async () => {
    await mount();
    expect(polls).toBe(1);
    expect(taskFetches).toBe(0);

    revision = 1;
    await act(async () => {
      await vi.advanceTimersByTimeAsync(TASK_LIVE_POLL_MS);
    });
    expect(polls).toBe(2);
    expect(taskFetches).toBeGreaterThan(0);
    expect(commentFetches).toBeGreaterThan(0);
    const afterChange = taskFetches;

    await act(async () => {
      await vi.advanceTimersByTimeAsync(TASK_LIVE_POLL_MS);
    });
    expect(taskFetches).toBe(afterChange);
  });

  it("does not poll while the tab is hidden and polls at once on return", async () => {
    await mount();
    expect(polls).toBe(1);

    Object.defineProperty(document, "visibilityState", {
      configurable: true,
      get: () => "hidden",
    });
    document.dispatchEvent(new Event("visibilitychange"));
    await act(async () => {
      await vi.advanceTimersByTimeAsync(TASK_LIVE_POLL_MS * 3);
    });
    expect(polls).toBe(1);

    Object.defineProperty(document, "visibilityState", {
      configurable: true,
      get: () => "visible",
    });
    document.dispatchEvent(new Event("visibilitychange"));
    await act(async () => {
      await Promise.resolve();
    });
    expect(polls).toBe(2);
  });

  it("backs off after errors and returns to one second after a success", async () => {
    pollStatus = 503;
    await mount();
    expect(polls).toBe(1);

    await act(async () => {
      await vi.advanceTimersByTimeAsync(TASK_LIVE_BACKOFF_MS[0] - 1);
    });
    expect(polls).toBe(1);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1);
    });
    expect(polls).toBe(2);

    await act(async () => {
      await vi.advanceTimersByTimeAsync(TASK_LIVE_BACKOFF_MS[1]);
    });
    expect(polls).toBe(3);

    pollStatus = 200;
    await act(async () => {
      await vi.advanceTimersByTimeAsync(TASK_LIVE_BACKOFF_MS[2]);
    });
    expect(polls).toBe(4);

    await act(async () => {
      await vi.advanceTimersByTimeAsync(TASK_LIVE_POLL_MS);
    });
    expect(polls).toBe(5);
  });

  it("stops after 401", async () => {
    pollStatus = 401;
    await mount();
    expect(polls).toBe(1);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(60_000);
    });
    expect(polls).toBe(1);
  });

  it("does not refetch during an in-flight write, then refetches once after", async () => {
    await mount();
    beginTaskWrite();
    revision = 4;
    await act(async () => {
      await vi.advanceTimersByTimeAsync(TASK_LIVE_POLL_MS);
    });
    expect(taskFetches).toBe(0);

    await act(async () => {
      endTaskWrite();
      await Promise.resolve();
    });
    expect(taskFetches).toBeGreaterThan(0);
    const after = taskFetches;
    await act(async () => {
      await vi.advanceTimersByTimeAsync(TASK_LIVE_POLL_MS);
    });
    expect(taskFetches).toBe(after);
  });

  it("does not refetch during a drag", async () => {
    await mount();
    setTaskDragging(true);
    revision = 2;
    await act(async () => {
      await vi.advanceTimersByTimeAsync(TASK_LIVE_POLL_MS);
    });
    expect(taskFetches).toBe(0);
    await act(async () => {
      setTaskDragging(false);
      await Promise.resolve();
    });
    expect(taskFetches).toBeGreaterThan(0);
  });

  it("refetches once after a hold, then once more for a later change", async () => {
    await mount();
    beginTaskWrite();
    revision = 1;
    await act(async () => {
      await vi.advanceTimersByTimeAsync(TASK_LIVE_POLL_MS);
    });
    expect(taskFetches).toBe(0);

    await act(async () => {
      endTaskWrite();
      await Promise.resolve();
    });
    expect(taskFetches).toBeGreaterThan(0);
    const afterHold = taskFetches;

    revision = 2;
    await act(async () => {
      await vi.advanceTimersByTimeAsync(TASK_LIVE_POLL_MS);
    });
    expect(taskFetches).toBeGreaterThan(afterHold);
    const afterChange = taskFetches;

    await act(async () => {
      await vi.advanceTimersByTimeAsync(TASK_LIVE_POLL_MS);
    });
    expect(taskFetches).toBe(afterChange);
  });
});
