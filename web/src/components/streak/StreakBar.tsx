import { Check, ChevronRight } from "lucide-react";
import { useState } from "react";
import {
  PROGRESS_ROW,
  PROGRESS_ROW_BUTTON,
} from "@/components/dashboard/progress-row";
import { LoadFailure } from "@/components/LoadFailure";
import { useStreak } from "@/components/streak/api";
import { StreakFlame } from "@/components/streak/StreakFlame";
import { streakSheet } from "@/components/streak/streak-sheet";
import { shortDay, streakLine, weekday } from "@/components/streak/streak-text";
import { Skeleton } from "@/components/ui/skeleton";
import type { Streak } from "@/lib/streak/days";
import { addCalendarDays } from "@/lib/training-week/assemble";
import { useOnDemand } from "@/hooks/use-on-demand";
import { cn } from "@/lib/utils";

const ROW = cn(
  PROGRESS_ROW,
  "min-h-16 @max-xs:min-h-22 @4xl:min-h-33 @4xl:grow"
);

/** The daily streak on the Dashboard, with the last seven days. */
export function StreakBar() {
  const { data, isError, isFetching, refetch } = useStreak();
  const [open, setOpen] = useState(false);
  const StreakSheet = useOnDemand(streakSheet, open, setOpen);
  if (!data) {
    return isError && !isFetching ? (
      <LoadFailure
        className="px-4 py-2.5 @4xl:grow @4xl:content-center"
        onRetry={refetch}
      >
        Couldn't load your streak.
      </LoadFailure>
    ) : (
      <div className={ROW}>
        <Skeleton className="h-4 w-40" />
      </div>
    );
  }
  return (
    <>
      <button
        aria-haspopup="dialog"
        className={cn(ROW, PROGRESS_ROW_BUTTON, "grid-cols-[auto_1fr_auto]")}
        data-testid="streak-bar"
        onClick={() => setOpen(true)}
        onFocus={streakSheet.early}
        onPointerEnter={streakSheet.early}
        type="button"
      >
        <span className="flex items-center gap-2 whitespace-nowrap @4xl:col-span-2">
          <StreakFlame
            alive={data.current > 0}
            className="size-5 @4xl:size-6"
            lit={data.done}
          />
          <span className="flex items-baseline gap-1.5">
            <span className="metric font-bold text-xl leading-5 @4xl:text-2xl @4xl:leading-8">
              {data.current.toLocaleString("en-US")}
            </span>{" "}
            <span className="font-medium text-sm leading-5">day streak</span>
          </span>
        </span>
        <span className="order-1 col-span-2 min-w-0 text-muted-foreground text-xs @4xl:order-2 @4xl:col-span-3">
          {streakLine(data)}
        </span>
        <LastSevenDays data={data} />
        <ChevronRight
          aria-hidden="true"
          className="order-1 size-4 text-muted-foreground"
        />
      </button>
      {StreakSheet ? (
        <StreakSheet data={data} onOpenChange={setOpen} open={open} />
      ) : null}
    </>
  );
}

/** Past days by their first letter. Today is empty until it is ticked. */
function LastSevenDays({ data }: { data: Streak }) {
  const counted = new Set(data.days);
  const days = Array.from({ length: 7 }, (_, index) =>
    addCalendarDays(data.today, index - 6)
  );
  return (
    <span className="col-span-2 grid grid-cols-7 gap-0.5 justify-self-end @max-xs:col-span-3 @max-xs:justify-self-start @4xl:order-3 @4xl:col-span-3 @4xl:flex @4xl:max-w-72 @4xl:justify-between @4xl:justify-self-stretch">
      {days.map((day) => {
        const today = day === data.today;
        const done = today ? data.done : counted.has(day);
        const state = done ? "done" : today ? "open" : "missed";
        return (
          <span
            className={cn(
              "grid size-5 place-items-center rounded-full font-semibold text-[10px] leading-none @4xl:size-6 @4xl:text-[11px]",
              state === "done" && "bg-streak text-streak-foreground",
              state === "open" && "border-2 border-streak border-dashed",
              state === "missed" && "bg-foreground/10 text-muted-foreground"
            )}
            data-state={state}
            key={day}
          >
            {today ? (
              done && (
                <Check
                  aria-hidden="true"
                  className="size-3.5"
                  strokeWidth={3}
                />
              )
            ) : (
              <span aria-hidden="true">{weekday(day)[0]}</span>
            )}
            <span className="sr-only">
              {today ? "Today" : shortDay(day)}
              {
                { done: ", done", open: ", still to do", missed: ", nothing" }[
                  state
                ]
              }
            </span>
          </span>
        );
      })}
    </span>
  );
}
