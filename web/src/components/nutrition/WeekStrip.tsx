import { type TouchEvent, useRef } from "react";
import type { WeekDay } from "@/components/nutrition/types";
import { addCalendarDays } from "@/lib/nutrition/calendar";
import { mondayOnOrBefore } from "@/lib/training-week/assemble";
import { cn } from "@/lib/utils";

const utc = (day: string) => new Date(`${day}T00:00:00Z`);
const LONG_DAY = new Intl.DateTimeFormat("en-US", {
  weekday: "long",
  month: "long",
  day: "numeric",
  timeZone: "UTC",
});
const SHORT_WEEKDAY = new Intl.DateTimeFormat("en-US", {
  weekday: "short",
  timeZone: "UTC",
});

/** The rounded outline of a day, drawn clockwise from its top middle. */
const OUTLINE =
  "M21.5 1.5H23.5A18 18 0 0 1 41.5 19.5V37.5A18 18 0 0 1 23.5 55.5H19.5A18 18 0 0 1 1.5 37.5V19.5A18 18 0 0 1 19.5 1.5Z";

/** A swipe has to go this far sideways, in px, and mostly sideways. */
const SWIPE_PX = 40;

const kcal = (value: number) => Math.round(value).toLocaleString("en-US");

function eatenText(day: WeekDay | undefined): string {
  if (!day) {
    return "";
  }
  const target = day.targets?.caloriesKcal;
  return target
    ? `, ${kcal(day.caloriesKcal)} of ${kcal(target)} kcal`
    : `, ${kcal(day.caloriesKcal)} kcal`;
}

/**
 * A week from `date`, the same weekday. Going forward stops at today, so one
 * swipe from last week lands on today and not on an empty day after it.
 */
export function weekStep(date: string, today: string, step: 1 | -1): string {
  const next = addCalendarDays(date, step * 7);
  return date < today && next > today ? today : next;
}

/**
 * Monday to Sunday around the open day. Each day's ring fills toward the
 * calorie target that day had. Tap a day to open it; swipe to change weeks.
 */
export function WeekStrip({
  date,
  today,
  days,
  lastDate,
  onDateChange,
  className,
}: {
  date: string;
  today: string;
  /** Days after this one can't be opened. Without it, all of them can. */
  lastDate?: string;
  /** Empty until loaded: the days show without rings. */
  days: WeekDay[];
  onDateChange: (date: string) => void;
  className?: string;
}) {
  const touchStart = useRef<{ x: number; y: number } | null>(null);
  const monday = mondayOnOrBefore(date);
  const dates = Array.from({ length: 7 }, (_, index) =>
    addCalendarDays(monday, index)
  );
  const onTouchEnd = (event: TouchEvent) => {
    const start = touchStart.current;
    const end = event.changedTouches[0];
    touchStart.current = null;
    if (!start || !end) {
      return;
    }
    const x = end.clientX - start.x;
    if (
      Math.abs(x) >= SWIPE_PX &&
      Math.abs(x) > Math.abs(end.clientY - start.y)
    ) {
      const next = weekStep(date, today, x < 0 ? 1 : -1);
      if (lastDate === undefined || next <= lastDate) {
        onDateChange(next);
      }
    }
  };
  return (
    <ul
      aria-label="Week"
      className={cn("flex touch-pan-y justify-between gap-1", className)}
      onTouchEnd={onTouchEnd}
      onTouchStart={(event) => {
        const touch = event.touches[0];
        touchStart.current =
          touch && event.touches.length === 1
            ? { x: touch.clientX, y: touch.clientY }
            : null;
      }}
    >
      {dates.map((day) => {
        const eaten = days.find((item) => item.date === day);
        const selected = day === date;
        return (
          <li className="min-w-0 max-w-[43px] flex-1" key={day}>
            <button
              aria-current={selected ? "date" : undefined}
              aria-label={`${LONG_DAY.format(utc(day))}${day === today ? ", today" : ""}${eatenText(eaten)}`}
              className={cn(
                "relative flex aspect-[43/57] w-full flex-col items-center justify-center rounded-[18px] outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring",
                selected ? "bg-primary/12" : "hover:bg-foreground/5",
                day > today && !selected && "text-muted-foreground",
                "disabled:pointer-events-none disabled:opacity-65"
              )}
              disabled={lastDate !== undefined && day > lastDate}
              onClick={() => onDateChange(day)}
              type="button"
            >
              <DayRing day={eaten} />
              <span
                className={cn(
                  "font-semibold text-[15px] leading-5",
                  day === today && "text-primary"
                )}
              >
                {Number(day.slice(8))}
              </span>
              <span className="text-[11px] text-muted-foreground leading-3.5">
                {SHORT_WEEKDAY.format(utc(day)).slice(0, 2)}
              </span>
            </button>
          </li>
        );
      })}
    </ul>
  );
}

/** Full at the target and past it. Without a target there is nothing to fill. */
function DayRing({ day }: { day: WeekDay | undefined }) {
  const target = day?.targets?.caloriesKcal ?? 0;
  const ratio = day && target > 0 ? Math.min(day.caloriesKcal / target, 1) : 0;
  return (
    <svg
      aria-hidden="true"
      className="absolute inset-0 size-full"
      fill="none"
      strokeLinecap="round"
      strokeWidth={3}
      viewBox="0 0 43 57"
    >
      <path className="stroke-foreground/10" d={OUTLINE} />
      {ratio > 0 ? (
        <path
          d={OUTLINE}
          data-testid="day-ring"
          pathLength={100}
          stroke="var(--macro-calories)"
          strokeDasharray={`${ratio * 100} 100`}
        />
      ) : null}
    </svg>
  );
}
