import type { UseQueryResult } from "@tanstack/react-query";
import { ChevronRight, Target } from "lucide-react";
import { useState } from "react";
import {
  PROGRESS_ROW,
  PROGRESS_ROW_BUTTON,
} from "@/components/dashboard/progress-row";
import { LoadFailure } from "@/components/LoadFailure";
import {
  amountText,
  GOAL_NAMES,
  unitText,
  weeksText,
} from "@/components/goals/goal-text";
import { Skeleton } from "@/components/ui/skeleton";
import { useOnDemand } from "@/hooks/use-on-demand";
import { onDemand } from "@/lib/on-demand";
import { cn } from "@/lib/utils";
import {
  GOAL_KEYS,
  type GoalKey,
  type GoalView,
  type WeeklyGoals,
} from "@/lib/weekly-goals/weeks";

export const goalsSheet = onDemand(() =>
  import("./WeeklyGoalsSheet").then((file) => file.WeeklyGoalsSheet)
);

/** As high as the goals are, so they take their place without a jump. */
const GOALS_HEIGHT = "min-h-23 @4xl:min-h-60";

/**
 * This week's food, workouts and tasks against the numbers someone chose, and
 * how many weeks in a row they were reached. Opens the last 12 weeks.
 */
export function WeeklyGoalsBar({
  goals,
}: {
  goals: UseQueryResult<WeeklyGoals>;
}) {
  const { data, isError, isFetching, refetch } = goals;
  const [open, setOpen] = useState(false);
  const WeeklyGoalsSheet = useOnDemand(goalsSheet, open, setOpen);
  if (!data) {
    return isError && !isFetching ? (
      <LoadFailure
        className="px-4 py-2.5 @4xl:grow-[2] @4xl:content-center"
        onRetry={refetch}
      >
        Couldn't load this week's goals.
      </LoadFailure>
    ) : (
      <div className={cn(PROGRESS_ROW, GOALS_HEIGHT, "@4xl:grow-[2]")}>
        <Skeleton className="h-4 w-40" />
      </div>
    );
  }
  const shown = GOAL_KEYS.filter((key) => data.goals[key].on);
  return (
    <>
      <button
        aria-haspopup="dialog"
        className={cn(
          PROGRESS_ROW,
          PROGRESS_ROW_BUTTON,
          "grid-cols-[1fr_auto] @4xl:grow-[2] @4xl:grid-rows-[auto_1fr]",
          shown.length > 0 && GOALS_HEIGHT
        )}
        data-testid="weekly-goals"
        onClick={() => setOpen(true)}
        onFocus={goalsSheet.early}
        onPointerEnter={goalsSheet.early}
        type="button"
      >
        <span className="flex items-center gap-x-2 gap-y-1 whitespace-nowrap font-medium text-sm @4xl:flex-wrap">
          <Target aria-hidden="true" className="size-5 shrink-0 text-primary" />
          This week's goals
          {data.paused.thisWeek ? (
            <span className="rounded-md bg-muted px-1.5 py-0.5 font-normal text-xs">
              Paused
            </span>
          ) : null}
        </span>
        <span className="order-1 col-span-2 flex min-w-0 flex-col gap-1 @4xl:self-stretch">
          <Goals data={data} shown={shown} />
        </span>
        <ChevronRight
          aria-hidden="true"
          className="size-4 text-muted-foreground"
        />
      </button>
      {WeeklyGoalsSheet ? (
        <WeeklyGoalsSheet data={data} onOpenChange={setOpen} open={open} />
      ) : null}
    </>
  );
}

function Goals({ data, shown }: { data: WeeklyGoals; shown: GoalKey[] }) {
  if (shown.length === 0) {
    return (
      <span className="text-muted-foreground text-sm @4xl:my-auto">
        No goals are on.
      </span>
    );
  }
  const isNew = GOAL_KEYS.every((key) =>
    data.goals[key].weeks.every((week) => !week.count)
  );
  return (
    <>
      <span className="grid gap-x-3 gap-y-2 @[16rem]:auto-cols-[minmax(min-content,1fr)] @[16rem]:grid-flow-col @4xl:grow @4xl:auto-cols-auto @4xl:grid-flow-row @4xl:content-evenly @4xl:gap-y-3.5">
        {shown.map((key) => (
          <GoalLine goal={data.goals[key]} key={key} name={key} />
        ))}
      </span>
      {isNew ? (
        <span className="text-muted-foreground text-xs">
          Log food or a workout and the day counts here.
        </span>
      ) : null}
    </>
  );
}

/**
 * The weeks are under the progress. While the goals are side by side, "days"
 * and "in a row" are only read out.
 */
function GoalLine({ name, goal }: { name: GoalKey; goal: GoalView }) {
  const share = goal.target ? Math.min((goal.count ?? 0) / goal.target, 1) : 0;
  const unit = unitText(name, goal.target);
  return (
    <span
      className="grid content-start gap-y-1 @4xl:gap-y-1.5"
      data-testid={`goal-${name}`}
    >
      <span className="flex items-baseline justify-between gap-1 whitespace-nowrap text-xs @4xl:text-sm">
        {GOAL_NAMES[name]}{" "}
        <span className="metric font-semibold">
          {amountText(goal)}
          {unit ? <span className="@max-4xl:sr-only"> {unit}</span> : null}
        </span>
      </span>
      <span
        aria-hidden="true"
        className="block h-1.5 overflow-hidden rounded-full bg-foreground/10"
      >
        <span
          className="block h-full rounded-full bg-primary"
          style={{ width: `${share * 100}%` }}
        />
      </span>
      {goal.streak > 0 ? (
        <span className="metric whitespace-nowrap text-muted-foreground text-xs">
          {weeksText(goal.streak)}
          <span className="@max-4xl:sr-only"> in a row</span>
        </span>
      ) : null}
    </span>
  );
}
