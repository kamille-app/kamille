import type { AreaPoint } from "@/lib/analytics/areas";
import {
  bucketKeyForTimestamp,
  fillSeriesBuckets,
  type BucketGranularity,
} from "@/lib/analytics/week-series";

/** One calendar day of an area, in the viewer's zone. */
export type DailyRow = {
  day: string;
  values: Record<string, number | null | undefined>;
};

/**
 * How a daily value rolls up into a day, week, or month.
 * - `sum`: added up, zero when nothing was logged.
 * - `average`: mean of the days that have a value, null when none do.
 */
export type Rollup = "sum" | "average";

/**
 * Roll daily rows up into day, week, or month buckets and insert every bucket
 * in the range, so a quiet week shows as zero (sums) or a gap (averages).
 */
export function bucketDailyRows(
  rows: readonly DailyRow[],
  metrics: Record<string, Rollup>,
  options: {
    from: Date;
    to: Date;
    timeZone: string;
    granularity: BucketGranularity;
    startAtFirstPoint?: boolean;
  }
): AreaPoint[] {
  const keys = Object.keys(metrics);
  const buckets = new Map<
    string,
    Record<string, { total: number; count: number }>
  >();

  for (const row of rows) {
    const key = bucketKeyForTimestamp(row.day, options.granularity);
    if (!key) {
      continue;
    }
    let bucket = buckets.get(key);
    if (!bucket) {
      bucket = Object.fromEntries(
        keys.map((metric) => [metric, { total: 0, count: 0 }])
      );
      buckets.set(key, bucket);
    }
    for (const metric of keys) {
      const value = row.values[metric];
      if (value == null || !Number.isFinite(value)) {
        continue;
      }
      bucket[metric].total += value;
      bucket[metric].count += 1;
    }
  }

  const emptyPoint = (ts: string): AreaPoint => ({
    ts,
    values: Object.fromEntries(
      keys.map((metric) => [metric, metrics[metric] === "sum" ? 0 : null])
    ),
  });

  const points: AreaPoint[] = [...buckets.entries()]
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([key, bucket]) => {
      const values: AreaPoint["values"] = {};
      for (const metric of keys) {
        const { total, count } = bucket[metric];
        values[metric] =
          metrics[metric] === "sum"
            ? round(total)
            : count > 0
              ? round(total / count)
              : null;
      }
      return { ts: `${key} 00:00:00`, values };
    });

  return fillSeriesBuckets(
    points,
    { from: options.from, to: options.to },
    options.timeZone,
    options.granularity,
    emptyPoint,
    options.startAtFirstPoint ? { startAtFirstPoint: true } : undefined
  );
}

/** Mean of the values that are present, or null. */
export function averageOf(
  values: ReadonlyArray<number | null | undefined>
): number | null {
  let total = 0;
  let count = 0;
  for (const value of values) {
    if (value == null || !Number.isFinite(value)) {
      continue;
    }
    total += value;
    count += 1;
  }
  return count > 0 ? round(total / count) : null;
}

/** Whole days from `fromDay` to `toDay`, both counted. */
export function daysInclusive(fromDay: string, toDay: string): number {
  const start = Date.parse(`${fromDay}T00:00:00Z`);
  const end = Date.parse(`${toDay}T00:00:00Z`);
  if (!(Number.isFinite(start) && Number.isFinite(end)) || end < start) {
    return 0;
  }
  return Math.round((end - start) / 86_400_000) + 1;
}

function round(value: number): number {
  return Math.round(value * 100) / 100;
}
