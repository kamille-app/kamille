import { format } from "date-fns";
import { formatInTimeZone } from "date-fns-tz";

const CALENDAR_DAY = /^(\d{4})-(\d{2})-(\d{2})/;
/** About 27 years of weeks. Longer ranges keep the most recent buckets. */
const MAX_BUCKETS = 1400;

type CalendarDay = {
  year: number;
  month: number;
  day: number;
};

export type BucketGranularity = "day" | "week" | "month";

export type WeeklyWorkoutPoint = {
  ts: string;
  workouts: number;
};

/**
 * Insert a point for every day, week, or month in the range. Postgres buckets
 * start on the local day, Monday, or the first of the month.
 */
export function fillSeriesBuckets<T extends { ts: string }>(
  points: readonly T[],
  range: { from: Date; to: Date },
  timeZone: string,
  granularity: BucketGranularity,
  emptyPoint: (ts: string) => T,
  options?: { startAtFirstPoint?: boolean }
): T[] {
  const keys = bucketKeys(
    range,
    timeZone,
    granularity,
    options?.startAtFirstPoint ? earliestBucketKey(points, granularity) : null
  );
  const byKey = new Map<string, T>();
  for (const point of points) {
    const key = bucketKeyForTimestamp(point.ts, granularity);
    if (!key || byKey.has(key)) {
      continue;
    }
    byKey.set(key, { ...point, ts: `${key} 00:00:00` });
  }

  return keys.map((key) => {
    const ts = `${key} 00:00:00`;
    return byKey.get(key) ?? emptyPoint(ts);
  });
}

/**
 * Postgres DATE_TRUNC('week') starts on Monday. Sum workout counts onto those
 * weeks and insert a zero for every week the selected range covers.
 */
export function fillWeeklyWorkouts(
  points: ReadonlyArray<{ ts: string; workouts: number | string }>,
  range: { from: Date; to: Date },
  timeZone: string,
  options?: { startAtFirstPoint?: boolean }
): WeeklyWorkoutPoint[] {
  const counts = new Map<string, number>();
  for (const point of points) {
    const key = bucketKeyForTimestamp(point.ts, "week");
    if (!key) {
      continue;
    }
    counts.set(key, (counts.get(key) ?? 0) + asCount(point.workouts));
  }

  return fillSeriesBuckets(
    [...counts.entries()].map(([key, workouts]) => ({
      ts: `${key} 00:00:00`,
      workouts,
    })),
    range,
    timeZone,
    "week",
    (ts) => ({ ts, workouts: 0 }),
    options
  );
}

/** Axis label for a Monday bucket, such as Sep 14–20 or Sep 28–Oct 4. */
export function formatWeekRange(weekStart: string, withYear = false): string {
  const start = localDate(weekStart);
  if (!start) {
    return weekStart;
  }
  const end = new Date(start);
  end.setDate(end.getDate() + 6);
  const startLabel = format(start, "MMM d");
  const endLabel = format(
    end,
    start.getMonth() === end.getMonth() ? "d" : "MMM d"
  );
  const label = `${startLabel}–${endLabel}`;
  return withYear ? `${label}, ${start.getFullYear()}` : label;
}

function asCount(value: number | string): number {
  const count = Number(value);
  return Number.isFinite(count) ? count : 0;
}

function calendarDay(value: string): CalendarDay | null {
  const match = CALENDAR_DAY.exec(value);
  if (!match) {
    return null;
  }
  return {
    year: Number(match[1]),
    month: Number(match[2]),
    day: Number(match[3]),
  };
}

function calendarDayInZone(date: Date, timeZone: string): CalendarDay | null {
  try {
    return calendarDay(formatInTimeZone(date, timeZone, "yyyy-MM-dd"));
  } catch {
    return calendarDay(formatInTimeZone(date, "UTC", "yyyy-MM-dd"));
  }
}

function bucketKeys(
  range: { from: Date; to: Date },
  timeZone: string,
  granularity: BucketGranularity,
  notBefore: string | null = null
): string[] {
  let first = alignKey(calendarDayInZone(range.from, timeZone), granularity);
  const last = alignKey(calendarDayInZone(range.to, timeZone), granularity);
  if (!(first && last) || first > last) {
    return [];
  }
  if (notBefore && notBefore > first && notBefore <= last) {
    first = notBefore;
  }

  const span = bucketSpan(first, last, granularity);
  const start =
    span > MAX_BUCKETS
      ? shiftKey(first, granularity, span - MAX_BUCKETS)
      : first;
  const keys: string[] = [];
  let cursor = start;
  while (cursor <= last && keys.length < MAX_BUCKETS) {
    keys.push(cursor);
    const next = shiftKey(cursor, granularity, 1);
    if (next <= cursor) {
      break;
    }
    cursor = next;
  }
  return keys;
}

function earliestBucketKey(
  points: readonly { ts: string }[],
  granularity: BucketGranularity
): string | null {
  let earliest: string | null = null;
  for (const point of points) {
    const key = bucketKeyForTimestamp(point.ts, granularity);
    if (key && (earliest === null || key < earliest)) {
      earliest = key;
    }
  }
  return earliest;
}

function bucketSpan(
  first: string,
  last: string,
  granularity: BucketGranularity
): number {
  if (granularity === "month") {
    const [firstYear, firstMonth] = first.split("-").map(Number);
    const [lastYear, lastMonth] = last.split("-").map(Number);
    return (lastYear - firstYear) * 12 + (lastMonth - firstMonth) + 1;
  }
  return Math.floor(daysBetween(first, last) / step(granularity)) + 1;
}

function shiftKey(
  dayKey: string,
  granularity: BucketGranularity,
  steps: number
): string {
  if (granularity === "month") {
    return addMonths(dayKey, steps);
  }
  return addDays(dayKey, steps * step(granularity));
}

function daysBetween(start: string, end: string): number {
  const [startYear, startMonth, startDay] = start.split("-").map(Number);
  const [endYear, endMonth, endDay] = end.split("-").map(Number);
  const milliseconds =
    Date.UTC(endYear, endMonth - 1, endDay) -
    Date.UTC(startYear, startMonth - 1, startDay);
  return Math.round(milliseconds / 86_400_000);
}

function step(granularity: BucketGranularity): number {
  return granularity === "week" ? 7 : 1;
}

function alignKey(
  day: CalendarDay | null,
  granularity: BucketGranularity
): string | null {
  if (!day) {
    return null;
  }
  if (granularity === "week") {
    return mondayKey(day);
  }
  if (granularity === "month") {
    return isoDay(new Date(Date.UTC(day.year, day.month - 1, 1)));
  }
  return isoDay(new Date(Date.UTC(day.year, day.month - 1, day.day)));
}

/** The day, Monday, or first of the month that a timestamp or day falls in. */
export function bucketKeyForTimestamp(
  value: string,
  granularity: BucketGranularity
): string | null {
  return alignKey(calendarDay(value), granularity);
}

function mondayKey(day: CalendarDay): string | null {
  const date = new Date(Date.UTC(day.year, day.month - 1, day.day));
  const daysFromMonday = (date.getUTCDay() + 6) % 7;
  date.setUTCDate(date.getUTCDate() - daysFromMonday);
  return isoDay(date);
}

function addMonths(dayKey: string, months: number): string {
  const [year, month, day] = dayKey.split("-").map(Number);
  const date = new Date(Date.UTC(year, (month ?? 1) - 1 + months, day ?? 1));
  return isoDay(date);
}

function addDays(dayKey: string, days: number): string {
  const [year, month, day] = dayKey.split("-").map(Number);
  const date = new Date(Date.UTC(year, (month ?? 1) - 1, (day ?? 1) + days));
  return isoDay(date);
}

function isoDay(date: Date): string {
  const month = String(date.getUTCMonth() + 1).padStart(2, "0");
  const day = String(date.getUTCDate()).padStart(2, "0");
  return `${date.getUTCFullYear()}-${month}-${day}`;
}

function localDate(value: string): Date | null {
  const day = calendarDay(value);
  if (!day) {
    return null;
  }
  return new Date(day.year, day.month - 1, day.day);
}
