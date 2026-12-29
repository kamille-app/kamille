import type { ProgressEntryOrigin } from "@/lib/fitness/measurement-origin";
import { daysBetween } from "@/lib/nutrition/calendar";

/** Time constant for the trend-weight filter. A new weigh-in moves the trend partway, more so after a longer gap. */
export const TREND_TAU_DAYS = 10;

export type WeightSample = {
  date: string;
  weightKg: number;
  /** Whoop's or Hevy's, not logged by the person. */
  fromProvider?: boolean;
  /** Milliseconds, to tell which one of a day is the newest. */
  at?: number;
};

export type TrendPoint = {
  date: string;
  weightKg: number;
  trendKg: number;
};

/** Where a stored weight stands among the others of its day. */
export function weightRank(entry: {
  origin: ProgressEntryOrigin | null;
  providerSlug: string | null;
  recordedAt: Date;
  createdAt: Date;
}): Pick<WeightSample, "fromProvider" | "at"> {
  const fromProvider =
    entry.origin === null
      ? entry.providerSlug !== null
      : entry.origin !== "kamille";
  // The website stores every weight at noon, so of the person's own the one
  // logged last is the correction. A sync stores its weights in any order.
  const newest = fromProvider ? entry.recordedAt : entry.createdAt;
  return { fromProvider, at: newest.getTime() };
}

function replaces(next: WeightSample, current: WeightSample): boolean {
  const provider = next.fromProvider === true;
  return provider === (current.fromProvider === true)
    ? (next.at ?? 0) >= (current.at ?? 0)
    : !provider;
}

/**
 * One weight for each day, oldest first: the last one the person logged for
 * it, else the last one from Whoop or Hevy. Never an average, which would
 * keep half of a mistake that was corrected.
 */
export function dailyWeights(
  samples: readonly WeightSample[]
): Array<Pick<WeightSample, "date" | "weightKg">> {
  const days = new Map<string, WeightSample>();
  for (const sample of samples) {
    if (!Number.isFinite(sample.weightKg) || sample.weightKg <= 0) {
      continue;
    }
    const current = days.get(sample.date);
    if (!current || replaces(sample, current)) {
      days.set(sample.date, sample);
    }
  }
  return [...days.values()]
    .map(({ date, weightKg }) => ({ date, weightKg }))
    .sort((left, right) => daysBetween(right.date, left.date));
}

/**
 * Gap-aware exponential average. Alpha grows with the days since the previous
 * weigh-in (`1 - e^(-dt / tau)`), so a one-day gap nudges the trend and a
 * long gap lets the new scale weight matter more without treating missing days
 * as zero.
 */
export function trendWeightSeries(
  samples: readonly WeightSample[],
  tauDays = TREND_TAU_DAYS
): TrendPoint[] {
  const daily = dailyWeights(samples);
  if (daily.length === 0) {
    return [];
  }
  const tau = tauDays > 0 ? tauDays : TREND_TAU_DAYS;
  const points: TrendPoint[] = [];
  let trend = daily[0]?.weightKg ?? 0;
  for (let index = 0; index < daily.length; index += 1) {
    const sample = daily[index];
    if (!sample) {
      continue;
    }
    if (index > 0) {
      const previous = daily[index - 1];
      const elapsed = Math.max(
        1,
        daysBetween(previous?.date ?? sample.date, sample.date)
      );
      const alpha = 1 - Math.exp(-elapsed / tau);
      trend = alpha * sample.weightKg + (1 - alpha) * trend;
    }
    points.push({
      date: sample.date,
      weightKg: sample.weightKg,
      trendKg: trend,
    });
  }
  return points;
}

/** Latest trend on or before `date`. Missing days keep the previous trend. */
export function trendOn(
  series: readonly TrendPoint[],
  date: string
): number | null {
  // The series is ordered by ISO calendar day. Expenditure asks for this
  // several times per day, so never start a scan back at the first weight.
  let low = 0;
  let high = series.length;
  while (low < high) {
    const middle = Math.floor((low + high) / 2);
    if (series[middle]!.date <= date) {
      low = middle + 1;
    } else {
      high = middle;
    }
  }
  return series[low - 1]?.trendKg ?? null;
}

export function latestTrend(series: readonly TrendPoint[]): number | null {
  return series.at(-1)?.trendKg ?? null;
}
