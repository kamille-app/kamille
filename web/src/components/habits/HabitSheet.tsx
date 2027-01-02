/** One habit: how it goes, the last twelve weeks, and its rule. */
import {
  AmountStepper,
  SidePanel,
  Stepper,
  WeekdayPicker,
} from "@/components/habits/HabitForm";
import type { HabitTake } from "@/components/habits/habits-fixture";
import { SOURCES } from "@/components/habits/sources";
import type { HabitsState } from "@/components/habits/use-habits";
import { shortDay } from "@/components/streak/streak-text";
import { Button } from "@/components/ui/button";
import { SheetDescription, SheetTitle } from "@/components/ui/sheet";
import {
  countText,
  daysInARow,
  doneInWeek,
  type Habit,
  type HabitData,
  habitDay,
  longestInARow,
  nameAmount,
  perWeekText,
  weekdaysText,
  weekOf,
  weeksInARow,
} from "@/lib/habits/habits";
import {
  addCalendarDays,
  mondayOnOrBefore,
} from "@/lib/training-week/assemble";
import { cn } from "@/lib/utils";

const WEEKS = 12;

export function HabitSheet({
  habit,
  take,
  state,
  onClose,
}: {
  /** Undefined while it is closed. */
  habit: Habit | undefined;
  take: HabitTake;
  state: HabitsState;
  onClose: () => void;
}) {
  return (
    <SidePanel onOpenChange={(open) => !open && onClose()} open={!!habit}>
      {habit ? (
        <Details habit={habit} onClose={onClose} state={state} take={take} />
      ) : null}
    </SidePanel>
  );
}

function Details({
  habit,
  take,
  state: { data, change, remove },
  onClose,
}: {
  habit: Habit;
  take: HabitTake;
  state: HabitsState;
  onClose: () => void;
}) {
  const source = SOURCES[habit.source];
  const range = source.amount;
  const unit = habit.weekdays.length === 7 ? "day" : "time";
  const facts =
    take === "a"
      ? [
          ["In a row", countText(daysInARow(habit, data), unit)],
          ["Longest", countText(longestInARow(habit, data), unit)],
        ]
      : [
          [
            "This week",
            `${doneInWeek(habit, data.today, data)} of ${habit.perWeek}`,
          ],
          ["In a row", countText(weeksInARow(habit, data), "week")],
        ];
  const amount = habit.amount ?? range?.start ?? 0;
  const setAmount = (next: number) =>
    change(habit.id, {
      amount: next,
      name: source.name(nameAmount(habit.source, next)),
    });
  return (
    <>
      <div className="pr-8">
        <SheetTitle className="font-bold text-2xl tracking-tight">
          {habit.name}
        </SheetTitle>
        <SheetDescription>
          {take === "a"
            ? weekdaysText(habit.weekdays)
            : `${source.from}, ${perWeekText(habit.perWeek).toLowerCase()}`}
        </SheetDescription>
      </div>
      <dl className="grid grid-cols-2 gap-3">
        {facts.map(([label, value]) => (
          <div className="rounded-2xl bg-foreground/5 px-4 py-3" key={label}>
            <dt className="text-muted-foreground text-xs">{label}</dt>
            <dd className="metric font-semibold text-lg">{value}</dd>
          </div>
        ))}
      </dl>
      <TwelveWeeks data={data} habit={habit} />
      <section
        aria-label="Rule"
        className="grid gap-4 border-border border-t pt-5"
      >
        {take === "a" ? (
          <WeekdayPicker
            onChange={(weekdays) => change(habit.id, { weekdays })}
            value={habit.weekdays}
          />
        ) : (
          <>
            {range ? (
              <AmountStepper
                amount={amount}
                onChange={setAmount}
                range={range}
                source={habit.source}
              />
            ) : null}
            <Stepper
              label="How often"
              onLess={
                habit.perWeek > 1
                  ? () => change(habit.id, { perWeek: habit.perWeek - 1 })
                  : undefined
              }
              onMore={
                habit.perWeek < 7
                  ? () => change(habit.id, { perWeek: habit.perWeek + 1 })
                  : undefined
              }
            >
              {perWeekText(habit.perWeek)}
            </Stepper>
          </>
        )}
      </section>
      <div className="flex items-center justify-between gap-3 border-border border-t pt-4">
        <p className="text-muted-foreground text-sm">
          Only you can see your habits.
        </p>
        <Button
          onClick={() => {
            onClose();
            remove(habit.id);
          }}
          size="sm"
          type="button"
          variant="outline"
        >
          Archive
        </Button>
      </div>
    </>
  );
}

/** A column for each week, Monday at the top. */
function TwelveWeeks({ habit, data }: { habit: Habit; data: HabitData }) {
  const now = mondayOnOrBefore(data.today);
  const weeks = Array.from({ length: WEEKS }, (_, index) =>
    weekOf(addCalendarDays(now, -7 * (WEEKS - 1 - index)))
  );
  const days = weeks.flat().map((day) => habitDay(habit, day, data));
  const done = days.filter(({ state }) => state === "done").length;
  return (
    <section aria-label="Last 12 weeks" className="grid gap-2">
      <div className="flex items-baseline justify-between gap-3 text-sm">
        <h3 className="font-medium">Last 12 weeks</h3>
        <span className="metric text-muted-foreground">
          {countText(done, "day")}
        </span>
      </div>
      <div
        aria-label={`${countText(done, "day")} done in the last 12 weeks`}
        className="grid grid-flow-col grid-rows-7 gap-1"
        role="img"
      >
        {days.map(({ day, state }) => (
          <span
            className={cn(
              "h-4 rounded-[4px]",
              state === "done" && "bg-primary",
              state === "missed" && "bg-foreground/10",
              state === "off" && "bg-foreground/[0.04]",
              state === "open" &&
                "border border-primary border-dashed bg-transparent",
              state === "ahead" && "bg-transparent"
            )}
            data-state={state}
            key={day}
          />
        ))}
      </div>
      <div
        aria-hidden="true"
        className="flex justify-between text-muted-foreground text-xs"
      >
        <span>{shortDay(weeks[0]![0]!)}</span>
        <span>This week</span>
      </div>
    </section>
  );
}
