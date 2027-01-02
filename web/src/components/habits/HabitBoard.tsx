/**
 * Take B of habits: the week as a table. What Kamille recorded fills in by
 * itself and shows its number; the rest is ticked in the same table.
 */
import { Check, Plus } from "lucide-react";
import { useState } from "react";
import { WeekSwitcher } from "@/components/dashboard/WeekSwitcher";
import {
  DayDot,
  dayWords,
  DayTick,
  tickLabel,
} from "@/components/habits/HabitMark";
import { HabitSheet } from "@/components/habits/HabitSheet";
import { NewHabitSheet } from "@/components/habits/NewHabitSheet";
import { SOURCES } from "@/components/habits/sources";
import type { HabitsState } from "@/components/habits/use-habits";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import { weekday } from "@/components/streak/streak-text";
import { Button } from "@/components/ui/button";
import {
  amountText,
  countText,
  doneInWeek,
  type Habit,
  type HabitData,
  type HabitDay,
  habitDay,
  perWeekText,
  weekOf,
  weeksInARow,
} from "@/lib/habits/habits";
import {
  addCalendarDays,
  mondayOnOrBefore,
} from "@/lib/training-week/assemble";
import { cn } from "@/lib/utils";

const COLUMNS =
  "lg:grid lg:grid-cols-[minmax(11.5rem,1fr)_repeat(7,minmax(0,1fr))_8.25rem] lg:items-stretch";

export function HabitBoard({ state }: { state: HabitsState }) {
  const { habits, data } = state;
  const now = mondayOnOrBefore(data.today);
  const [week, setWeek] = useState(now);
  const [opened, setOpened] = useState<string>();
  const [adding, setAdding] = useState(false);
  const days = weekOf(week);
  const groups = [
    {
      title: "Ticked by you",
      habits: habits.filter(({ source }) => source === "hand"),
    },
    {
      title: "Ticked for you",
      habits: habits.filter(({ source }) => source !== "hand"),
    },
  ].filter((group) => group.habits.length > 0);
  return (
    <div className="flex min-w-0 flex-col gap-6">
      <DocumentTitle parts={["Habits"]} />
      <PageHeader
        subtitle="What you log ticks itself, the rest is yours to tick"
        title="Habits"
      />
      <section
        aria-label="Habits of the week"
        className="surface-content min-w-0 overflow-hidden rounded-[1.25rem]"
      >
        <div
          className={cn(
            COLUMNS,
            "border-border border-b max-lg:flex max-lg:items-center max-lg:justify-between"
          )}
        >
          <div className="px-2 py-2 lg:self-center">
            <WeekSwitcher
              canGoNext={week < now}
              isCurrentWeek={week === now}
              onNext={() => setWeek(addCalendarDays(week, 7))}
              onPrevious={() => setWeek(addCalendarDays(week, -7))}
              onThisWeek={() => setWeek(now)}
            />
          </div>
          {days.map((day) => (
            <p
              className={cn(
                "hidden flex-col items-center justify-center text-muted-foreground text-xs lg:flex",
                day === data.today &&
                  "bg-primary/10 font-semibold text-foreground"
              )}
              key={day}
            >
              {weekday(day)}
              <span className="metric">{Number(day.slice(8))}</span>
            </p>
          ))}
          <div className="flex items-center px-4 lg:justify-end">
            <Button onClick={() => setAdding(true)} size="sm" type="button">
              <Plus />
              New habit
            </Button>
          </div>
        </div>
        {groups.map((group) => (
          <section aria-label={group.title} key={group.title}>
            <div className={COLUMNS}>
              <h2 className="px-4 pt-4 pb-1 font-medium text-muted-foreground text-sm">
                {group.title}
              </h2>
              {days.map((day) => (
                <span
                  aria-hidden="true"
                  className={cn(
                    "max-lg:hidden",
                    day === data.today && "bg-primary/10"
                  )}
                  key={day}
                />
              ))}
            </div>
            <ul>
              {group.habits.map((habit) => (
                <BoardRow
                  data={data}
                  days={days}
                  habit={habit}
                  key={habit.id}
                  onOpen={() => setOpened(habit.id)}
                  onToggle={(day) => state.toggle(habit.id, day)}
                />
              ))}
            </ul>
          </section>
        ))}
      </section>
      <HabitSheet
        habit={habits.find((habit) => habit.id === opened)}
        onClose={() => setOpened(undefined)}
        state={state}
        take="b"
      />
      <NewHabitSheet
        onAdd={state.add}
        onOpenChange={setAdding}
        open={adding}
        take="b"
      />
    </div>
  );
}

/** Under the name: how today is going, then where it comes from. */
export function todayLine(habit: Habit, data: HabitData): string {
  const { state, value } = habitDay(habit, data.today, data);
  if (habit.source === "hand") {
    return perWeekText(habit.perWeek);
  }
  if (value === null) {
    return "Nothing yet today";
  }
  return state === "open" && habit.amount
    ? `${value} of ${amountText(habit.source, habit.amount)} today`
    : `${value} today`;
}

function BoardRow({
  habit,
  days,
  data,
  onOpen,
  onToggle,
}: {
  habit: Habit;
  days: readonly string[];
  data: HabitData;
  onOpen: () => void;
  onToggle: (day: string) => void;
}) {
  const { icon: Icon } = SOURCES[habit.source];
  const done = doneInWeek(habit, days[0]!, data);
  const weeks = weeksInARow(habit, data);
  const byHand = habit.source === "hand";
  return (
    <li
      className={cn(
        COLUMNS,
        "border-border border-b last:border-b-0 max-lg:grid max-lg:grid-cols-[minmax(0,1fr)_auto] max-lg:gap-x-3 max-lg:gap-y-3 max-lg:px-4 max-lg:py-3.5"
      )}
      data-testid={`habit-${habit.id}`}
    >
      <button
        aria-haspopup="dialog"
        className="flex min-w-0 items-center gap-3 rounded-lg text-left outline-none hover:bg-accent/40 focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset lg:rounded-none lg:px-4 lg:py-3"
        onClick={onOpen}
        type="button"
      >
        <Icon
          aria-hidden="true"
          className="size-5 shrink-0 text-muted-foreground"
        />
        <span className="min-w-0">
          <span className="block font-medium text-sm leading-5 max-lg:text-base">
            {habit.name}
          </span>
          <span className="metric block text-muted-foreground text-xs">
            {todayLine(habit, data)}
          </span>
        </span>
      </button>
      <div className="max-lg:order-2 max-lg:col-span-2 max-lg:grid max-lg:grid-cols-7 lg:contents">
        {days.map((day) => {
          const shown = habitDay(habit, day, data);
          return (
            <div
              className={cn(
                "flex flex-col items-center justify-center gap-1 lg:px-0.5",
                day === data.today && "lg:bg-primary/10"
              )}
              key={day}
            >
              <span
                aria-hidden="true"
                className={cn(
                  "text-[11px] text-muted-foreground leading-none lg:hidden",
                  day === data.today && "font-semibold text-foreground"
                )}
              >
                {weekday(day)[0]}
              </span>
              {byHand ? (
                <DayTick
                  className="size-7"
                  label={tickLabel(habit.name, day)}
                  onToggle={() => onToggle(day)}
                  shown={shown}
                />
              ) : (
                <>
                  <DayDot className="size-7 lg:hidden" shown={shown} />
                  <DayValue shown={shown} />
                </>
              )}
            </div>
          );
        })}
      </div>
      <div className="flex flex-col justify-center gap-1 max-lg:items-end lg:px-4">
        <span className="metric text-sm">
          <strong className="font-semibold">{done}</strong> of {habit.perWeek}
        </span>
        <span
          aria-hidden="true"
          className="block h-1.5 w-full overflow-hidden rounded-full bg-foreground/10 max-lg:hidden"
        >
          <span
            className="block h-full rounded-full bg-primary"
            style={{ width: `${Math.min(done / habit.perWeek, 1) * 100}%` }}
          />
        </span>
        <span className="metric whitespace-nowrap text-muted-foreground text-xs">
          {weeks > 0 ? `${countText(weeks, "week")} in a row` : null}
        </span>
      </div>
    </li>
  );
}

/** What was recorded that day. Enough of it is a filled cell with a tick. */
function DayValue({ shown }: { shown: HabitDay }) {
  const { state, value, share } = shown;
  if (state === "ahead" || state === "off") {
    return null;
  }
  return (
    <span
      className={cn(
        "metric relative flex h-10 w-full items-center justify-center gap-0.5 overflow-hidden rounded-lg text-xs max-lg:hidden",
        state === "done" && "bg-primary/18 font-medium text-foreground",
        state === "missed" && "text-muted-foreground",
        state === "open" && "border border-primary border-dashed"
      )}
      data-state={state}
      title={dayWords(shown)}
    >
      {state === "open" && share > 0 ? (
        <span
          aria-hidden="true"
          className="absolute inset-y-0 left-0 bg-primary/18"
          style={{ width: `${share * 100}%` }}
        />
      ) : null}
      {state === "done" ? (
        <Check
          aria-hidden="true"
          className="size-3 shrink-0 text-primary"
          strokeWidth={3}
        />
      ) : null}
      <span aria-hidden="true" className="relative truncate">
        {value ?? (state === "open" ? "" : "–")}
      </span>
      <span className="sr-only">{dayWords(shown)}</span>
    </span>
  );
}
