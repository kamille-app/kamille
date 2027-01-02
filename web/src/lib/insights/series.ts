/**
 * Days, weeks and months of the Insights page. All dates are the person's own
 * calendar days, written YYYY-MM-DD, so they compare as text.
 */
import { MEASURES, type MeasureKey } from "@/lib/insights/measures";
import {
  addCalendarDays,
  mondayOnOrBefore,
} from "@/lib/training-week/assemble";

export type InsightsData = {
  /** Still going on, so no number on the page counts it. */
  today: string;
  /** The first day with anything recorded. */
  firstDay: string;
  /** One value a day. A measure without a key is not tracked. */
  values: Partial<Record<MeasureKey, Readonly<Record<string, number>>>>;
  /** Books by the day they were finished. */
  books: ReadonlyArray<{ day: string; title: string }>;
  /** Songs played a day. Spotify plays are only kept for a while. */
  songs?: { keptFrom: string; days: Readonly<Record<string, number>> };
};

/** The last finished day. */
export function lastDay(data: InsightsData): string {
  return addCalendarDays(data.today, -1);
}

export function trackedMeasures(data: InsightsData): MeasureKey[] {
  return (Object.keys(MEASURES) as MeasureKey[]).filter(
    (key) => Object.keys(data.values[key] ?? {}).length > 0
  );
}

/** Every day from `from` to `to`, both included. */
export function daysBetween(from: string, to: string): string[] {
  const days: string[] = [];
  for (let day = from; day <= to; day = addCalendarDays(day, 1)) {
    days.push(day);
  }
  return days;
}

/** Null when unknown. A day without a workout is 0, one without a weigh-in is not. */
export function valueOn(
  data: InsightsData,
  key: MeasureKey,
  day: string
): number | null {
  if (day < data.firstDay || day > lastDay(data)) {
    return null;
  }
  const value = data.values[key]?.[day];
  if (value !== undefined) {
    return value;
  }
  return MEASURES[key].kind === "total" ? 0 : null;
}

export const RANGES = ["30d", "12w", "6m"] as const;
export type InsightsRange = (typeof RANGES)[number];

export type Bucket = { start: string; end: string };

/** A week's average needs this many days, or the line has a gap there. */
const DAYS_FOR_A_WEEK = 3;

/**
 * The steps of the time axis: 30 days, or whole weeks. The current week is
 * left out until it is over, so a total never seems to drop at the end.
 */
export function bucketsFor(
  data: InsightsData,
  range: InsightsRange | "all"
): Bucket[] {
  const last = lastDay(data);
  if (range === "30d") {
    const from = addCalendarDays(last, -29);
    return daysBetween(from < data.firstDay ? data.firstDay : from, last).map(
      (day) => ({ start: day, end: day })
    );
  }
  const lastMonday = addCalendarDays(
    mondayOnOrBefore(addCalendarDays(last, 1)),
    -7
  );
  const count = range === "12w" ? 12 : range === "6m" ? 26 : 1000;
  const buckets: Bucket[] = [];
  for (let index = 0; index < count; index += 1) {
    const start = addCalendarDays(lastMonday, -7 * index);
    if (start < data.firstDay) {
      break;
    }
    buckets.unshift({ start, end: addCalendarDays(start, 6) });
  }
  return buckets;
}

/** The average or the total of each bucket, or null when too little is known. */
export function bucketValues(
  data: InsightsData,
  key: MeasureKey,
  buckets: readonly Bucket[]
): Array<number | null> {
  return buckets.map(({ start, end }) => {
    const days = daysBetween(start, end);
    const known = days.flatMap((day) => valueOn(data, key, day) ?? []);
    const needed = Math.min(DAYS_FOR_A_WEEK, days.length);
    if (known.length < needed) {
      // One weigh-in is enough for the week: weight hardly moves within it.
      return key === "weight" && known.length > 0 ? mean(known) : null;
    }
    const sum = known.reduce((total, value) => total + value, 0);
    return MEASURES[key].kind === "total" ? sum : sum / known.length;
  });
}

export function mean(values: readonly number[]): number {
  return values.reduce((sum, value) => sum + value, 0) / values.length;
}

export type PairedDay = { day: string; a: number; b: number };

/** Days when both are known. With `lag` 1, `b` is from the day after `a`. */
export function pairedDays(
  data: InsightsData,
  a: MeasureKey,
  b: MeasureKey,
  range: InsightsRange,
  lag: 0 | 1
): PairedDay[] {
  const buckets = bucketsFor(data, range);
  const from = buckets[0]?.start;
  const to = buckets.at(-1)?.end;
  if (!from || !to) {
    return [];
  }
  return daysBetween(from, to).flatMap((day) => {
    const first = valueOn(data, a, day);
    const second = valueOn(data, b, lag ? addCalendarDays(day, 1) : day);
    return first === null || second === null
      ? []
      : [{ day, a: first, b: second }];
  });
}
