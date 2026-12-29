import { useQuery } from "@tanstack/react-query";
import { useMemo } from "react";
import { copyRequest } from "@/components/nutrition/CopyMeal";
import { countFoods, useLogBatch } from "@/components/nutrition/log-batch";
import { nutritionFetch, type LogEntry } from "@/components/nutrition/types";
import { shortDay, shortHour } from "@/components/nutrition/WhenPicker";
import { Button } from "@/components/ui/button";
import { addCalendarDays } from "@/lib/nutrition/calendar";

export function useDayEntries(date: string) {
  return useQuery({
    queryKey: ["nutrition-entries", date],
    queryFn: () =>
      nutritionFetch<{ entries: LogEntry[] }>(
        `/api/nutrition/entries?date=${date}`
      ),
    // Add food waits for it to show its lists, and does without on a failure.
    retry: false,
  });
}

const sameFood = (a: LogEntry, b: LogEntry) =>
  a.foodName === b.foodName && a.entryKind === b.entryKind;

/**
 * The meal at this hour on the day before the one that is logged to, to add
 * again in one tap. Nothing once all of it is in this hour's log.
 */
export function YesterdayCard({
  date,
  hour,
  today,
  onLogged,
}: {
  date: string;
  hour: number;
  today: string;
  onLogged?: () => void;
}) {
  const before = addCalendarDays(date, -1);
  const earlier = useDayEntries(before).data?.entries;
  const already = useDayEntries(date).data?.entries;
  const meal = useMemo(
    () => (earlier ?? []).filter((entry) => entry.loggedHour === hour),
    [earlier, hour]
  );
  // The same ids for a second try after the connection dropped.
  const request = useMemo(
    () => copyRequest(meal, { date, hour }),
    [meal, date, hour]
  );
  const batch = useLogBatch(onLogged);
  const inHour = (already ?? []).filter((entry) => entry.loggedHour === hour);
  if (
    meal.length === 0 ||
    !already ||
    meal.every((entry) => inHour.some((other) => sameFood(entry, other)))
  ) {
    return null;
  }
  const kcal = meal.reduce((sum, entry) => sum + entry.caloriesKcal, 0);
  const names = meal.map(({ foodName }) => foodName.split(",")[0]).join(", ");
  const title = `${shortDay(before, today)} at ${shortHour(hour)}`;
  return (
    <section
      aria-label={title}
      className="mx-2 mt-1 mb-2 flex items-center gap-3 rounded-2xl border border-primary/40 bg-primary/8 py-2.5 pr-2.5 pl-3.5"
    >
      <div className="min-w-0 flex-1">
        <h3 className="font-medium text-sm">{title}</h3>
        <p className="line-clamp-2 text-muted-foreground text-xs">
          {names} · {Math.round(kcal)}&nbsp;kcal
        </p>
      </div>
      <Button
        disabled={batch.pending}
        onClick={() =>
          batch.send({
            ...request,
            done: `Added ${countFoods(meal.length)} to ${shortHour(hour)}`,
          })
        }
        size="sm"
        type="button"
      >
        {meal.length === 1 ? "Add" : `Add all ${meal.length}`}
      </Button>
    </section>
  );
}
