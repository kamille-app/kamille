import {
  queryOptions,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { toast } from "sonner";
import { readBrowserTimeZone } from "@/lib/training-week/assemble";
import type { WeeklyGoalsChange } from "@/lib/weekly-goals/settings";
import type { WeeklyGoals } from "@/lib/weekly-goals/weeks";

async function goalsFetch(
  timeZone: string,
  change?: WeeklyGoalsChange
): Promise<WeeklyGoals> {
  const response = await fetch(
    `/api/weekly-goals?${new URLSearchParams({ timeZone })}`,
    change && {
      method: "PATCH",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(change),
    }
  );
  if (!response.ok) {
    const answer = (await response.json().catch(() => null)) as {
      error?: string;
    } | null;
    throw new Error(answer?.error ?? "Couldn't load your weekly goals");
  }
  return (await response.json()) as WeeklyGoals;
}

const goalsQuery = (timeZone: string) =>
  queryOptions({
    queryKey: ["weekly-goals", timeZone],
    queryFn: () => goalsFetch(timeZone),
    // Older weeks arrive from Todoist once, soon after the first look.
    refetchInterval: (query) =>
      query.state.data?.goals.tasks.filling ? 3000 : false,
  });

export const useWeeklyGoals = () => useQuery(goalsQuery(readBrowserTimeZone()));

/** What was changed, until the answer brings the weeks and streaks. */
export function withChange(
  data: WeeklyGoals,
  change: WeeklyGoalsChange
): WeeklyGoals {
  if ("week" in change) {
    const which = change.week === data.week ? "thisWeek" : "lastWeek";
    return { ...data, paused: { ...data.paused, [which]: change.paused } };
  }
  const goal = {
    ...data.goals[change.goal],
    ...("on" in change
      ? { on: change.on }
      : { on: true, target: change.target }),
  };
  return { ...data, goals: { ...data.goals, [change.goal]: goal } };
}

export function useChangeWeeklyGoals() {
  const queryClient = useQueryClient();
  const timeZone = readBrowserTimeZone();
  const { queryKey } = goalsQuery(timeZone);
  return useMutation({
    mutationFn: (change: WeeklyGoalsChange) => goalsFetch(timeZone, change),
    onMutate: async (change) => {
      // An answer from before the change would undo it on the page.
      await queryClient.cancelQueries({ queryKey });
      queryClient.setQueryData(
        queryKey,
        (data) => data && withChange(data, change)
      );
    },
    onSuccess: (data) => queryClient.setQueryData(queryKey, data),
    onError: (error) => {
      toast.error(error.message);
      void queryClient.invalidateQueries({ queryKey });
    },
  });
}
