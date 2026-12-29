import { ChevronLeft, ChevronRight } from "lucide-react";
import { PastDatePicker } from "@/components/date-time/PastDatePicker";
import { Button } from "@/components/ui/button";
import { addCalendarDays, isCalendarDate } from "@/lib/nutrition/calendar";

const WEEKDAY_DAY = new Intl.DateTimeFormat("en-US", {
  weekday: "short",
  month: "short",
  day: "numeric",
  timeZone: "UTC",
});
const WITH_YEAR = new Intl.DateTimeFormat("en-US", {
  weekday: "short",
  month: "short",
  day: "numeric",
  year: "numeric",
  timeZone: "UTC",
});
const MONTH_DAY = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  timeZone: "UTC",
});

function toUtcDate(day: string): Date {
  const [year, month, date] = day.split("-").map(Number);
  return new Date(Date.UTC(year, month - 1, date));
}

/** "Today, Dec 12", "Yesterday, Dec 11", "Wed, Dec 9" or "Wed, Dec 9, 2025". */
export function dayLabel(day: string, today: string): string {
  if (!isCalendarDate(day)) {
    return day;
  }
  const date = toUtcDate(day);
  if (day === today) {
    return `Today, ${MONTH_DAY.format(date)}`;
  }
  if (day === addCalendarDays(today, -1)) {
    return `Yesterday, ${MONTH_DAY.format(date)}`;
  }
  if (day.slice(0, 4) !== today.slice(0, 4)) {
    return WITH_YEAR.format(date);
  }
  return WEEKDAY_DAY.format(date);
}

/** "Today", "Yesterday", "Tomorrow", "Dec 9" or "Dec 9, 2025", as a title. */
export function dayTitle(day: string, today: string): string {
  if (!isCalendarDate(day)) {
    return day;
  }
  if (day === today) {
    return "Today";
  }
  if (day === addCalendarDays(today, -1)) {
    return "Yesterday";
  }
  if (day === addCalendarDays(today, 1)) {
    return "Tomorrow";
  }
  const monthDay = MONTH_DAY.format(toUtcDate(day));
  return day.slice(0, 4) === today.slice(0, 4)
    ? monthDay
    : `${monthDay}, ${day.slice(0, 4)}`;
}

/** ‹ Sat, Dec 12 › on one line. The label opens the date picker. */
export function DateStepper({
  date,
  today,
  onDateChange,
}: {
  date: string;
  today: string;
  onDateChange: (date: string) => void;
}) {
  return (
    <div className="flex items-center gap-1">
      <Button
        aria-label="Previous day"
        onClick={() => onDateChange(addCalendarDays(date, -1))}
        size="icon-sm"
        type="button"
        variant="ghost"
      >
        <ChevronLeft />
      </Button>
      <PastDatePicker
        align="center"
        onChange={(next) => {
          if (next && isCalendarDate(next)) {
            onDateChange(next);
          }
        }}
        title="Pick a date"
        today={today}
        trigger={
          <Button
            aria-label={`${dayLabel(date, today)}. Pick a date`}
            className="min-w-32 font-medium"
            data-day={date}
            size="sm"
            type="button"
            variant="ghost"
          >
            {dayLabel(date, today)}
          </Button>
        }
        value={isCalendarDate(date) ? date : null}
      />
      <Button
        aria-label="Next day"
        onClick={() => onDateChange(addCalendarDays(date, 1))}
        size="icon-sm"
        type="button"
        variant="ghost"
      >
        <ChevronRight />
      </Button>
      {date === today ? null : (
        <Button
          className="ml-1 h-7 rounded-full px-3 text-xs"
          onClick={() => onDateChange(today)}
          size="sm"
          type="button"
          variant="outline"
        >
          Today
        </Button>
      )}
    </div>
  );
}
