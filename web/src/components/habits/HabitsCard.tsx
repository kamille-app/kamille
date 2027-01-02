/**
 * Habits on the Dashboard, in the card with the streak. Take A adds a part
 * with today's checklist. Take B takes the place of the weekly goals, whose
 * food and workouts are habits there.
 */
import { Check, ChevronRight, CircleCheckBig } from "lucide-react";
import { Link } from "@tanstack/react-router";
import { DayTick, markClass } from "@/components/habits/HabitMark";
import type { HabitTake } from "@/components/habits/habits-fixture";
import type { HabitsState } from "@/components/habits/use-habits";
import type { PreviewTheme } from "@/components/explore/preview-search";
import {
  doneInWeek,
  type Habit,
  type HabitData,
  habitDay,
  todayCount,
} from "@/lib/habits/habits";
import { cn } from "@/lib/utils";

export function HabitsCard({
  state: { habits, data, toggle },
  take,
  theme,
}: {
  state: HabitsState;
  take: HabitTake;
  theme: PreviewTheme;
}) {
  const { due, done } = todayCount(habits, data);
  return (
    <section
      aria-label="Habits"
      className="flex min-w-0 grow-[2] flex-col gap-2 px-4 py-3"
    >
      <Link
        className="flex items-center gap-2 rounded-lg font-medium text-sm outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
        search={{ take, theme }}
        to="/preview/habits"
      >
        <CircleCheckBig
          aria-hidden="true"
          className="size-5 shrink-0 text-primary"
        />
        Habits
        <span className="metric ml-auto font-normal text-muted-foreground text-xs">
          {done} of {due.length} today
        </span>
        <ChevronRight
          aria-hidden="true"
          className="size-4 shrink-0 text-muted-foreground"
        />
      </Link>
      <ul className="grid grow grid-cols-2 content-evenly gap-x-4 gap-y-1 @4xl:grid-cols-1">
        {due.map((habit) => (
          <CardRow
            data={data}
            habit={habit}
            key={habit.id}
            onToggle={() => toggle(habit.id, data.today)}
            take={take}
          />
        ))}
      </ul>
    </section>
  );
}

function CardRow({
  habit,
  data,
  take,
  onToggle,
}: {
  habit: Habit;
  data: HabitData;
  take: HabitTake;
  onToggle: () => void;
}) {
  const shown = habitDay(habit, data.today, data);
  return (
    <li className="flex min-h-9 min-w-0 @4xl:min-h-7 items-center gap-2.5 text-sm">
      {habit.source === "hand" ? (
        <DayTick
          className="size-5"
          label={`${habit.name}, today`}
          onToggle={onToggle}
          shown={shown}
        />
      ) : (
        <SelfTick done={shown.state === "done"} share={shown.share} />
      )}
      <span
        className={cn(
          "min-w-0 grow truncate",
          shown.state === "done" && "text-muted-foreground"
        )}
      >
        {habit.name}
      </span>
      {take === "b" ? (
        <span className="metric shrink-0 text-muted-foreground text-xs max-sm:hidden">
          {doneInWeek(habit, data.today, data)} of {habit.perWeek}
        </span>
      ) : null}
    </li>
  );
}

/** Not a button: a ring that closes as the day goes on, then a plain tick. */
function SelfTick({ done, share }: { done: boolean; share: number }) {
  if (done) {
    return (
      <span
        className={cn(
          markClass("done"),
          "size-5 border-transparent bg-primary/18 text-primary"
        )}
      >
        <Check aria-hidden="true" className="size-3.5" strokeWidth={3} />
        <span className="sr-only">Done:</span>
      </span>
    );
  }
  return (
    <span className="size-5 shrink-0">
      <svg aria-hidden="true" className="-rotate-90" viewBox="0 0 20 20">
        <circle
          className="stroke-foreground/15"
          cx="10"
          cy="10"
          fill="none"
          r="8.5"
          strokeWidth="2.5"
        />
        <circle
          className="stroke-primary"
          cx="10"
          cy="10"
          fill="none"
          pathLength="1"
          r="8.5"
          strokeDasharray={`${share} 1`}
          strokeWidth="2.5"
        />
      </svg>
      <span className="sr-only">Not yet:</span>
    </span>
  );
}
