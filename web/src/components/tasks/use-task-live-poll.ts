import { type QueryClient, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { taskKeys } from "@/components/tasks/api";
import {
  onTaskLiveHoldRelease,
  taskLiveHold,
} from "@/components/tasks/live-sync";

/** Visible-tab poll interval. */
export const TASK_LIVE_POLL_MS = 1_000;

/** After a failed poll: 2s, then 5s, then 30s until a success. */
export const TASK_LIVE_BACKOFF_MS = [2_000, 5_000, 30_000] as const;

export const TASK_CHANGES_URL = "/api/tasks/changes";

type PollOutcome = "ok" | "retry" | "stop";

async function readRevision(): Promise<
  { outcome: "ok"; revision: number } | { outcome: "retry" | "stop" }
> {
  try {
    const response = await fetch(TASK_CHANGES_URL, {
      cache: "no-store",
      credentials: "same-origin",
    });
    if (response.status === 401) {
      return { outcome: "stop" };
    }
    if (!response.ok) {
      return { outcome: "retry" };
    }
    const body = (await response.json()) as { revision?: unknown };
    if (typeof body.revision !== "number" || !Number.isFinite(body.revision)) {
      return { outcome: "retry" };
    }
    return { outcome: "ok", revision: body.revision };
  } catch {
    return { outcome: "retry" };
  }
}

async function refetchLiveTaskQueries(queryClient: QueryClient): Promise<void> {
  await queryClient.invalidateQueries({ queryKey: taskKeys.all });
  const openComments = queryClient
    .getQueryCache()
    .findAll({ queryKey: ["task-comments"], type: "active" });
  await Promise.all(
    openComments.map((query) =>
      queryClient.invalidateQueries({ queryKey: query.queryKey })
    )
  );
}

/**
 * Polls `/api/tasks/changes` once a second while the Tasks page is visible.
 * A moved counter refetches `["tasks"]` and the open task's comments once.
 */
export function useTaskLivePoll(): void {
  const queryClient = useQueryClient();

  useEffect(() => {
    let stopped = false;
    let timer = 0;
    let failures = 0;
    let seen: number | null = null;
    let pending = false;
    let inFlight = false;

    const clearTimer = () => {
      window.clearTimeout(timer);
      timer = 0;
    };

    const schedule = (delay: number) => {
      clearTimer();
      if (stopped || document.visibilityState !== "visible") {
        return;
      }
      timer = window.setTimeout(() => {
        void tick();
      }, delay);
    };

    const applyPending = () => {
      if (!pending || taskLiveHold() || stopped) {
        return;
      }
      pending = false;
      void refetchLiveTaskQueries(queryClient);
    };

    const tick = async () => {
      if (stopped || inFlight || document.visibilityState !== "visible") {
        return;
      }
      inFlight = true;
      let outcome: PollOutcome = "retry";
      try {
        const result = await readRevision();
        outcome = result.outcome;
        if (result.outcome === "stop") {
          stopped = true;
          return;
        }
        if (result.outcome === "ok") {
          failures = 0;
          if (seen === null) {
            seen = result.revision;
          } else if (result.revision !== seen) {
            seen = result.revision;
            if (taskLiveHold()) {
              pending = true;
            } else {
              pending = false;
              await refetchLiveTaskQueries(queryClient);
            }
          } else {
            applyPending();
          }
        } else {
          failures += 1;
        }
      } finally {
        inFlight = false;
        if (!stopped && document.visibilityState === "visible") {
          const delay =
            outcome === "ok"
              ? TASK_LIVE_POLL_MS
              : (TASK_LIVE_BACKOFF_MS[
                  Math.min(failures, TASK_LIVE_BACKOFF_MS.length) - 1
                ] ?? TASK_LIVE_BACKOFF_MS[2]);
          schedule(delay);
        }
      }
    };

    const onVisible = () => {
      if (document.visibilityState === "visible") {
        void tick();
      } else {
        clearTimer();
      }
    };

    const stopHold = onTaskLiveHoldRelease(() => {
      applyPending();
    });

    document.addEventListener("visibilitychange", onVisible);
    if (document.visibilityState === "visible") {
      void tick();
    }

    return () => {
      stopped = true;
      clearTimer();
      stopHold();
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, [queryClient]);
}
