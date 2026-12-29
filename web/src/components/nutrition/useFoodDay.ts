import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import {
  nutritionFetch,
  type DayResponse,
  type MacroTotals,
  type ProfileResponse,
  type WeekResponse,
} from "@/components/nutrition/types";
import { mondayOnOrBefore } from "@/lib/training-week/assemble";

export function useNutritionProfile() {
  return useQuery({
    queryKey: ["nutrition-profile"],
    queryFn: () => nutritionFetch<ProfileResponse>("/api/nutrition/profile"),
    // Each Health tab asks for it. Changing the plan or a weight in this tab
    // refreshes it; a profile that isn't set up yet is always asked for.
    staleTime: (query) => (query.state.data?.profile ? 60_000 : 0),
  });
}

export function useNutritionDay(date: string, enabled: boolean) {
  return useQuery({
    queryKey: ["nutrition-day", date],
    queryFn: () =>
      nutritionFetch<DayResponse>(`/api/nutrition/day?date=${date}`),
    enabled,
    // A food just logged gets its picture within a minute or so.
    refetchInterval: (query) =>
      Object.values(query.state.data?.foodPictures ?? {}).some(
        (food) => food.looking || food.saving
      )
        ? 20_000
        : false,
  });
}

/**
 * The week around `date`, for the week strip, and the targets that day had.
 * `day` is the open day once loaded: whatever changed its food already
 * refreshed it, so its ring follows it.
 */
export function useNutritionWeek(
  date: string,
  day: DayResponse | undefined,
  enabled: boolean
) {
  const queryClient = useQueryClient();
  const start = mondayOnOrBefore(date);
  const week = useQuery({
    queryKey: ["nutrition-week", start],
    queryFn: () =>
      nutritionFetch<WeekResponse>(`/api/nutrition/week?start=${start}`),
    enabled,
  });
  const eaten = day?.date === date ? day.totals.caloriesKcal : undefined;
  useEffect(() => {
    if (eaten === undefined) {
      return;
    }
    queryClient.setQueryData<WeekResponse>(["nutrition-week", start], (old) =>
      old?.days.some(
        (item) => item.date === date && item.caloriesKcal !== eaten
      )
        ? {
            ...old,
            days: old.days.map((item) =>
              item.date === date ? { ...item, caloriesKcal: eaten } : item
            ),
          }
        : // Nothing to change, and undefined leaves the query as it is.
          undefined
    );
  }, [queryClient, start, date, eaten, week.dataUpdatedAt]);
  const own = week.data?.days.find((item) => item.date === date);
  const targets: MacroTotals | null | undefined = own
    ? own.targets
    : week.isPending
      ? undefined
      : (day?.program?.targets ?? null);
  return { days: week.data?.days ?? [], targets };
}
