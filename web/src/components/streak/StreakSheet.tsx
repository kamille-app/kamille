import { ChevronLeft, ChevronRight } from "lucide-react";
import { useState } from "react";
import { usePhoneWidth } from "@/hooks/use-phone-width";
import { StreakFlame } from "@/components/streak/StreakFlame";
import {
  daysText,
  monthName,
  shortDay,
  streakLine,
  weekday,
} from "@/components/streak/streak-text";
import { Button } from "@/components/ui/button";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetTitle,
} from "@/components/ui/sheet";
import type { Streak } from "@/lib/streak/days";
import {
  addCalendarDays,
  mondayOnOrBefore,
} from "@/lib/training-week/assemble";
import { cn } from "@/lib/utils";

/** The streak, the longest one, a calendar of the days, and what counts. */
export function StreakSheet({
  data,
  open,
  onOpenChange,
}: {
  data: Streak;
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const phone = usePhoneWidth();
  return (
    <Sheet onOpenChange={onOpenChange} open={open}>
      <SheetContent
        className={cn(
          "gap-0 overflow-y-auto",
          phone
            ? "max-h-[calc(100dvh-1rem)] pb-[env(safe-area-inset-bottom)]"
            : "sm:max-w-md"
        )}
        onOpenAutoFocus={(event) => {
          // To the top of the sheet, not to the calendar's first arrow.
          event.preventDefault();
          (event.currentTarget as HTMLElement).focus();
        }}
        side={phone ? "bottom" : "right"}
        tabIndex={-1}
      >
        <div className="flex flex-col items-center gap-2 px-6 pt-8 pb-5 text-center">
          <StreakFlame
            alive={data.current > 0}
            className="size-16"
            lit={data.done}
          />
          <SheetTitle className="flex flex-col items-center gap-1">
            <span className="metric font-bold text-5xl leading-none">
              {data.current.toLocaleString("en-US")}
            </span>{" "}
            <span className="font-medium text-base">day streak</span>
          </SheetTitle>
          <SheetDescription>{streakLine(data)}</SheetDescription>
        </div>
        <dl className="mx-4 grid grid-cols-2 gap-3">
          <Fact label="Longest streak" value={daysText(data.longest)} />
          <Fact label="All days" value={daysText(data.total)} />
        </dl>
        <Month data={data} />
        <div className="mx-4 mt-1 mb-4 flex flex-col gap-1 border-border border-t pt-4 text-muted-foreground text-sm">
          <p>
            Any one thing you do in Kamille counts: logging food, ticking a
            task, a workout, a book or film or a comment. It counts from an AI
            app too.
          </p>
          <p>
            Opening pages, changing settings, and what syncs in from other apps
            don't count. Only you can see your streak.
          </p>
        </div>
      </SheetContent>
    </Sheet>
  );
}

function Fact({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex flex-col gap-0.5 rounded-2xl bg-foreground/5 px-4 py-3">
      <dt className="text-muted-foreground text-xs">{label}</dt>
      <dd className="metric font-semibold text-lg">{value}</dd>
    </div>
  );
}

const firstOfMonth = (day: string) => `${day.slice(0, 7)}-01`;

/** A month, Monday to Sunday, with the days in a row joined up. */
function Month({ data }: { data: Streak }) {
  const [shown, setShown] = useState(() => firstOfMonth(data.today));
  const counted = new Set(data.days);
  if (data.done) {
    counted.add(data.today);
  }
  const previous = firstOfMonth(addCalendarDays(shown, -1));
  const next = firstOfMonth(addCalendarDays(shown, 31));
  const blanks = weekdayIndex(shown);
  const days = Array.from({ length: 31 }, (_, index) =>
    addCalendarDays(shown, index)
  ).filter((day) => day < next);
  return (
    <section aria-label="Calendar" className="flex flex-col gap-2 p-4">
      <div className="flex items-center justify-between">
        <h3 aria-live="polite" className="font-medium text-sm">
          {monthName(shown)}
        </h3>
        <div className="flex gap-1">
          <Button
            aria-label="Month before"
            disabled={!data.days[0] || shown <= data.days[0]}
            onClick={() => setShown(previous)}
            size="icon"
            variant="ghost"
          >
            <ChevronLeft />
          </Button>
          <Button
            aria-label="Month after"
            disabled={next > data.today}
            onClick={() => setShown(next)}
            size="icon"
            variant="ghost"
          >
            <ChevronRight />
          </Button>
        </div>
      </div>
      <div
        aria-hidden="true"
        className="grid grid-cols-7 text-center text-muted-foreground text-xs"
      >
        {Array.from({ length: 7 }, (_, index) => {
          const day = addCalendarDays(mondayOnOrBefore(shown), index);
          return <span key={day}>{weekday(day)}</span>;
        })}
      </div>
      <ol className="grid grid-cols-7 gap-y-1">
        {days.map((day, index) => (
          <Day
            counted={counted}
            day={day}
            first={index === 0 ? blanks + 1 : undefined}
            key={day}
            today={data.today}
          />
        ))}
      </ol>
    </section>
  );
}

/** 0 for a Monday. */
function weekdayIndex(day: string): number {
  const monday = mondayOnOrBefore(day);
  return [0, 1, 2, 3, 4, 5, 6].findIndex(
    (offset) => addCalendarDays(monday, offset) === day
  );
}

function Day({
  day,
  today,
  counted,
  first,
}: {
  day: string;
  today: string;
  counted: ReadonlySet<string>;
  /** The column of the month's first day. */
  first?: number;
}) {
  const done = counted.has(day);
  const isToday = day === today;
  const column = weekdayIndex(day);
  const state = done
    ? "done"
    : isToday
      ? "open"
      : day > today
        ? "ahead"
        : "missed";
  return (
    <li
      className="relative flex h-9 items-center justify-center"
      style={first ? { gridColumnStart: first } : undefined}
    >
      {done ? (
        <span
          aria-hidden="true"
          className={cn(
            "absolute inset-y-0 bg-streak/20",
            column > 0 && counted.has(addCalendarDays(day, -1))
              ? "left-0"
              : "left-1/2",
            column < 6 && counted.has(addCalendarDays(day, 1))
              ? "right-0"
              : "right-1/2"
          )}
        />
      ) : null}
      <span
        className={cn(
          "metric relative grid size-9 place-items-center rounded-full text-sm",
          state === "done" && "bg-streak font-semibold text-streak-foreground",
          state === "open" &&
            "border-2 border-streak border-dashed font-semibold",
          state === "ahead" && "text-muted-foreground/70",
          state === "missed" && "text-muted-foreground"
        )}
        data-state={state}
      >
        <span aria-hidden="true">{Number(day.slice(8))}</span>
        <span className="sr-only">
          {isToday ? "Today" : shortDay(day)}
          {
            { done: ", done", open: ", still to do", missed: "", ahead: "" }[
              state
            ]
          }
        </span>
      </span>
    </li>
  );
}
