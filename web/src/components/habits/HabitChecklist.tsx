/** Take A of habits: today's checklist, with the week beside each habit. */
import { Plus } from "lucide-react";
import { useState } from "react";
import { WeekSwitcher } from "@/components/dashboard/WeekSwitcher";
import { DayTick, tickLabel } from "@/components/habits/HabitMark";
import { HabitSheet } from "@/components/habits/HabitSheet";
import { NewHabitSheet } from "@/components/habits/NewHabitSheet";
import type { HabitsState } from "@/components/habits/use-habits";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import { weekday } from "@/components/streak/streak-text";
import { Button } from "@/components/ui/button";
import {
  countText,
  daysInARow,
  type Habit,
  type HabitData,
  habitDay,
  todayCount,
  weekdaysText,
  weekOf,
} from "@/lib/habits/habits";
import {
  addCalendarDays,
  mondayOnOrBefore,
} from "@/lib/training-week/assemble";
import { cn } from "@/lib/utils";

const ROW =
  "grid grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-x-3 gap-y-3 px-4 md:grid-cols-[auto_minmax(0,1fr)_19rem_6.5rem] md:gap-x-5 md:px-5";
const WEEK =
  "grid grid-cols-7 place-items-center max-md:col-span-3 max-md:col-start-1";

function leftText(left: number, all: number): string {
  if (all === 0) {
    return "Nothing planned today";
  }
  return left === 0 ? "All done today" : `${left} left today`;
}

export function HabitChecklist({ state }: { state: HabitsState }) {
  const { habits, data } = state;
  const [week, setWeek] = useState(() => mondayOnOrBefore(data.today));
  const [opened, setOpened] = useState<string>();
  const [adding, setAdding] = useState(false);
  const days = weekOf(week);
  const { due, done } = todayCount(habits, data);
  const others = habits.filter((habit) => !due.includes(habit));
  const open = habits.find((habit) => habit.id === opened);
  const rows = (list: readonly Habit[]) =>
    list.map((habit) => (
      <ChecklistRow
        data={data}
        days={days}
        habit={habit}
        key={habit.id}
        onOpen={() => setOpened(habit.id)}
        onToggle={(day) => state.toggle(habit.id, day)}
      />
    ));
  return (
    <div className="flex min-w-0 flex-col gap-6">
      <DocumentTitle parts={["Habits"]} />
      <PageHeader
        actions={
          <Button onClick={() => setAdding(true)} type="button">
            <Plus />
            New habit
          </Button>
        }
        actionsOnTitleRow
        subtitle="Small things to do on most days"
        title="Habits"
      />
      <section
        aria-label="Today and this week"
        className="surface-content min-w-0 overflow-hidden rounded-[1.25rem]"
      >
        <div className={cn(ROW, "border-border border-b py-2.5")}>
          <p
            aria-live="polite"
            className="col-span-2 font-medium text-sm md:whitespace-nowrap"
          >
            {leftText(due.length - done, due.length)}
          </p>
          <div className="flex justify-end md:col-span-2 md:justify-start">
            <WeekSwitcher
              canGoNext={week < mondayOnOrBefore(data.today)}
              className="-mr-2 md:mr-0 md:-ml-2"
              isCurrentWeek={week === mondayOnOrBefore(data.today)}
              onNext={() => setWeek(addCalendarDays(week, 7))}
              onPrevious={() => setWeek(addCalendarDays(week, -7))}
              onThisWeek={() => setWeek(mondayOnOrBefore(data.today))}
            />
          </div>
          <div
            aria-hidden="true"
            className={cn(WEEK, "text-muted-foreground text-xs max-md:hidden")}
            style={{ gridColumn: 3 }}
          >
            {days.map((day) => (
              <span
                className={cn(
                  "flex flex-col items-center leading-4",
                  day === data.today && "font-semibold text-foreground"
                )}
                key={day}
              >
                {weekday(day)}
                <span className="metric">{Number(day.slice(8))}</span>
              </span>
            ))}
          </div>
        </div>
        <ul className="divide-y divide-border">{rows(due)}</ul>
        {others.length > 0 ? (
          <>
            <h2 className="border-border border-y bg-foreground/[0.03] px-4 py-2 font-medium text-muted-foreground text-sm md:px-5">
              Not today
            </h2>
            <ul className="divide-y divide-border">{rows(others)}</ul>
          </>
        ) : null}
      </section>
      <HabitSheet
        habit={open}
        onClose={() => setOpened(undefined)}
        state={state}
        take="a"
      />
      <NewHabitSheet
        onAdd={state.add}
        onOpenChange={setAdding}
        open={adding}
        take="a"
      />
    </div>
  );
}

function ChecklistRow({
  habit,
  data,
  days,
  onOpen,
  onToggle,
}: {
  habit: Habit;
  data: HabitData;
  days: readonly string[];
  onOpen: () => void;
  onToggle: (day: string) => void;
}) {
  const today = habitDay(habit, data.today, data);
  const row = daysInARow(habit, data);
  const planned = today.state !== "off";
  return (
    <li className={cn(ROW, "py-3.5")} data-testid={`habit-${habit.id}`}>
      {planned ? (
        <DayTick
          className="size-7"
          label={`${habit.name}, today`}
          onToggle={() => onToggle(data.today)}
          shown={today}
        />
      ) : (
        <span aria-hidden="true" className="size-7" />
      )}
      <button
        aria-haspopup="dialog"
        className="min-w-0 rounded-lg text-left outline-none focus-visible:ring-2 focus-visible:ring-ring"
        onClick={onOpen}
        type="button"
      >
        <span
          className={cn(
            "block truncate font-medium",
            today.state === "done" && "text-muted-foreground"
          )}
        >
          {habit.name}
        </span>
        <span className="block truncate text-muted-foreground text-sm">
          {weekdaysText(habit.weekdays)}
        </span>
      </button>
      <span className="order-2 text-right text-sm md:order-4">
        <span className="metric block font-semibold">
          {countText(row, habit.weekdays.length === 7 ? "day" : "time")}
        </span>
        <span className="block text-muted-foreground text-xs">in a row</span>
      </span>
      <div className={cn(WEEK, "order-3")} role="group">
        {days.map((day) => {
          const shown = habitDay(habit, day, data);
          return (
            <span
              className="flex flex-col items-center gap-1 text-[11px] text-muted-foreground"
              key={day}
            >
              <span
                aria-hidden="true"
                className={cn(
                  "leading-none md:hidden",
                  day === data.today && "font-semibold text-foreground"
                )}
              >
                {weekday(day)[0]}
              </span>
              <DayTick
                className="size-6"
                label={tickLabel(habit.name, day)}
                onToggle={() => onToggle(day)}
                shown={shown}
              />
            </span>
          );
        })}
      </div>
    </li>
  );
}
