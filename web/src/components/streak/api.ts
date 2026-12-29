import {
  keepPreviousData,
  type QueryClient,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useEffect } from "react";
import { watchWrites } from "@/components/streak/watch-writes";
import { useLocalToday } from "@/hooks/use-local-today";
import { keepsStreak } from "@/lib/streak/actions";
import type { Streak } from "@/lib/streak/days";

const STREAK = "streak";

async function fetchStreak(): Promise<Streak> {
  const response = await fetch("/api/streak");
  if (!response.ok) {
    throw new Error(`Failed to load the streak (${response.status})`);
  }
  return (await response.json()) as Streak;
}

export function useStreak() {
  // In the key, so that midnight asks again.
  const today = useLocalToday();
  return useQuery({
    queryKey: [STREAK, today],
    queryFn: fetchStreak,
    placeholderData: keepPreviousData,
  });
}

/** Whether today is done as far as the page knows. Then nothing can change. */
const isDone = (queryClient: QueryClient) =>
  queryClient
    .getQueriesData<Streak>({ queryKey: [STREAK], type: "active" })
    .some(([, streak]) => streak?.done);

/** Reads the streak again after the day's first action. */
export function useStreakUpdates() {
  const queryClient = useQueryClient();
  useEffect(
    () =>
      watchWrites((method, pathname) => {
        const moved = pathname === "/api/settings/timezone";
        if (moved || (keepsStreak(method, pathname) && !isDone(queryClient))) {
          void queryClient.invalidateQueries({ queryKey: [STREAK] });
        }
      }),
    [queryClient]
  );
}
