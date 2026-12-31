import { Link } from "@tanstack/react-router";
import { CalendarDays, ChevronLeft, ChevronRight, Lock } from "lucide-react";
import { TodayWeather } from "@/components/dashboard/TodayRow";
import { PastDatePicker } from "@/components/date-time/PastDatePicker";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import type { WeekDay } from "@/components/nutrition/types";
import { WeekStrip } from "@/components/nutrition/WeekStrip";
import { Button } from "@/components/ui/button";
import { addCalendarDays, isCalendarDate } from "@/lib/nutrition/calendar";
import type { DistanceUnit } from "@/lib/fitness/distance";
import type { TemperatureUnit } from "@/lib/weather/units";
import { DaySummary } from "./DaySummary";
import { DayTimeline } from "./DayTimeline";
import { type DayRecord, dayIsEmpty, dayStory } from "./day-record";

export type DayTake = "a" | "b";

/** "Tuesday, May 12", with the year when it isn't this one. */
export function dayHeading(date: string, today: string): string {
  return new Date(`${date}T00:00:00Z`).toLocaleDateString("en-US", {
    weekday: "long",
    month: "long",
    day: "numeric",
    year: date.slice(0, 4) === today.slice(0, 4) ? undefined : "numeric",
    timeZone: "UTC",
  });
}

function subtitle(day: DayRecord, isToday: boolean, unit: DistanceUnit) {
  if (dayIsEmpty(day)) {
    return isToday ? "Nothing here yet today" : "Nothing recorded";
  }
  return (
    dayStory(day, unit) ??
    (isToday ? "What you recorded so far" : "What you recorded this day")
  );
}

/**
 * Everything one person recorded on one date. It only shows, except for the
 * two ways to add something to an empty day. The owner is the only reader.
 */
export function DayPage({
  take,
  day,
  week,
  today,
  now,
  onDateChange,
  distanceUnit = "km",
  temperatureUnit = "c",
}: {
  take: DayTake;
  day: DayRecord;
  /** The week's calories, for the rings of the week strip. */
  week: WeekDay[];
  today: string;
  /** HH:MM, for the line that ends today's timeline. */
  now: string;
  onDateChange: (date: string) => void;
  distanceUnit?: DistanceUnit;
  temperatureUnit?: TemperatureUnit;
}) {
  const isToday = day.date === today;
  const heading = dayHeading(day.date, today);
  const goTo = (date: string) => onDateChange(date > today ? today : date);
  return (
    <div className="flex min-w-0 flex-1 flex-col gap-6">
      <DocumentTitle parts={[heading]} />
      <PageHeader
        subtitle={subtitle(day, isToday, distanceUnit)}
        title={heading}
      />
      <div className="flex flex-wrap items-center gap-x-4 gap-y-3">
        <DayArrows date={day.date} onDateChange={goTo} today={today} />
        <WeekStrip
          className="w-full max-sm:order-first sm:w-88"
          date={day.date}
          days={week}
          lastDate={today}
          onDateChange={goTo}
          today={today}
        />
        <div className="ml-auto">
          <TodayWeather day={day.weather ?? undefined} unit={temperatureUnit} />
        </div>
      </div>
      {dayIsEmpty(day) ? (
        <EmptyDay date={day.date} isToday={isToday} />
      ) : take === "a" ? (
        <DayTimeline
          day={day}
          distanceUnit={distanceUnit}
          now={isToday ? now : undefined}
        />
      ) : (
        <DaySummary day={day} distanceUnit={distanceUnit} />
      )}
      <p className="flex items-center gap-2 text-muted-foreground text-xs">
        <Lock aria-hidden="true" className="size-3.5" />
        Only you can see this page.
      </p>
    </div>
  );
}

/** Previous and next day, a calendar for a day further back, and today. */
function DayArrows({
  date,
  today,
  onDateChange,
}: {
  date: string;
  today: string;
  onDateChange: (date: string) => void;
}) {
  return (
    <div
      aria-label="Choose day"
      className="flex items-center gap-1 max-sm:-ml-2"
      role="group"
    >
      <Button
        aria-label="Previous day"
        onClick={() => onDateChange(addCalendarDays(date, -1))}
        size="icon-sm"
        type="button"
        variant="ghost"
      >
        <ChevronLeft />
      </Button>
      <Button
        aria-label="Next day"
        disabled={date >= today}
        onClick={() => onDateChange(addCalendarDays(date, 1))}
        size="icon-sm"
        type="button"
        variant="ghost"
      >
        <ChevronRight />
      </Button>
      <PastDatePicker
        onChange={(next) => {
          if (next && isCalendarDate(next)) onDateChange(next);
        }}
        title="Pick a date"
        today={today}
        trigger={
          <Button
            aria-label="Pick a date"
            size="icon-sm"
            type="button"
            variant="ghost"
          >
            <CalendarDays />
          </Button>
        }
        value={date}
      />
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

function EmptyDay({ date, isToday }: { date: string; isToday: boolean }) {
  return (
    <div className="surface-content flex flex-col items-start gap-4 rounded-[1.25rem] px-5 py-6">
      <p className="max-w-prose text-muted-foreground text-sm">
        {isToday
          ? "Food, workouts, recovery and tasks show up as the day goes on."
          : "You can still add what you remember."}
      </p>
      <div className="flex flex-wrap gap-2">
        <Button asChild size="sm">
          <Link
            search={{ tab: "food", date, add: true }}
            to="/dashboard/health"
          >
            Add food
          </Link>
        </Button>
        <Button asChild size="sm" variant="outline">
          <Link to="/dashboard/fitness/log">Log workout</Link>
        </Button>
      </div>
    </div>
  );
}
