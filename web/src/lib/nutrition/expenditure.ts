import {
  addCalendarDays,
  daysBetween,
  eachDate,
  earlierDate,
} from "@/lib/nutrition/calendar";
import {
  trendOn,
  trendWeightSeries,
  type WeightSample,
} from "@/lib/nutrition/trend-weight";

export const KCAL_PER_KG = 7700;
export const CALIBRATION_DAYS = 14;
export const ADHERENCE_WINDOW_DAYS = 7;
export const WEIGH_IN_WINDOW_DAYS = 14;
export const MIN_LOGGED_DAYS = 5;
export const MIN_WEIGH_INS = 2;
export const EXPENDITURE_STEP = 0.2;
export const MAX_TREND_SLOPE_KG_PER_DAY = 0.15;

export type DayStatus = "normal" | "fasting" | "incomplete";
export type ExpenditureConfidence = "calibrating" | "updating" | "holding";
export type ActivityLevel =
  "sedentary" | "light" | "moderate" | "active" | "very_active";

export type IntakeDay = {
  date: string;
  caloriesKcal: number;
  status: DayStatus;
  entryCount: number;
};

export type StaticProfile = {
  sex: "female" | "male";
  birthYear: number;
  heightCm: number;
  activityLevel: ActivityLevel;
  initialExpenditureKcal: number | null;
  minValidDayKcal: number;
};

const ACTIVITY_MULTIPLIER: Record<ActivityLevel, number> = {
  sedentary: 1.2,
  light: 1.375,
  moderate: 1.55,
  active: 1.725,
  very_active: 1.9,
};

export type ExpenditurePoint = {
  date: string;
  intakeKcal: number | null;
  included: boolean;
  expenditureKcal: number;
  trendKg: number | null;
  confidence: ExpenditureConfidence;
};

export type ExpenditureResult = {
  asOf: string;
  staticPriorKcal: number;
  expenditureKcal: number;
  confidence: ExpenditureConfidence;
  impliedKcal: number | null;
  loggedDaysLast7: number;
  weighInsLast14: number;
  includedDays: number;
  series: ExpenditurePoint[];
};

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

function roundKcal(value: number): number {
  return Math.round(value);
}

export function ageYears(birthYear: number, asOf: string): number {
  const year = Number(asOf.slice(0, 4));
  if (!Number.isFinite(year)) {
    return 30;
  }
  return clamp(year - birthYear, 15, 90);
}

/** Mifflin–St Jeor BMR times an activity multiplier, unless the profile overrides it. */
export function staticExpenditure(
  profile: StaticProfile,
  weightKg: number,
  asOf: string
): number {
  if (
    profile.initialExpenditureKcal != null &&
    profile.initialExpenditureKcal > 0
  ) {
    return roundKcal(profile.initialExpenditureKcal);
  }
  const weight = weightKg > 0 ? weightKg : 70;
  const age = ageYears(profile.birthYear, asOf);
  const base =
    10 * weight +
    6.25 * profile.heightCm -
    5 * age +
    (profile.sex === "male" ? 5 : -161);
  return roundKcal(base * ACTIVITY_MULTIPLIER[profile.activityLevel]);
}

/**
 * The days as the estimate may use them. `openFrom` is the account's today:
 * more may still be logged, so half a day would pass for a whole one. Only a
 * day marked as a fast says for certain what will have been eaten.
 */
function finishedDays(
  intake: readonly IntakeDay[],
  openFrom: string | undefined
): IntakeDay[] {
  return intake.filter(
    (day) =>
      openFrom === undefined || day.date < openFrom || day.status === "fasting"
  );
}

export function inclusionFor(
  day: IntakeDay | undefined,
  minValidDayKcal: number
): { included: boolean; caloriesKcal: number } {
  if (!day || day.status === "incomplete") {
    return { included: false, caloriesKcal: 0 };
  }
  if (day.status === "fasting") {
    return { included: true, caloriesKcal: 0 };
  }
  if (day.entryCount <= 0 || day.caloriesKcal < minValidDayKcal) {
    return { included: false, caloriesKcal: Math.max(0, day.caloriesKcal) };
  }
  return { included: true, caloriesKcal: Math.max(0, day.caloriesKcal) };
}

function indexByDate<T extends { date: string }>(
  rows: readonly T[]
): Map<string, T> {
  const map = new Map<string, T>();
  for (const row of rows) {
    map.set(row.date, row);
  }
  return map;
}

export function computeExpenditure(input: {
  profile: StaticProfile;
  weightKg: number;
  samples: readonly WeightSample[];
  intake: readonly IntakeDay[];
  asOf: string;
  /** The first day that isn't over. Without it, every day is. */
  openFrom?: string;
}): ExpenditureResult {
  const trend = trendWeightSeries(input.samples);
  const prior = staticExpenditure(
    input.profile,
    trend[0]?.weightKg ?? input.weightKg,
    input.asOf
  );
  const intake = finishedDays(input.intake, input.openFrom);
  const intakeByDate = indexByDate(intake);
  const weightDates = new Set(trend.map((point) => point.date));
  const includedDates = intake
    .filter((day) => inclusionFor(day, input.profile.minValidDayKcal).included)
    .map((day) => day.date);
  const firstSignal = [trend[0]?.date, ...includedDates]
    .filter((date): date is string => Boolean(date))
    .reduce<string | null>(
      (earliest, date) => (earliest ? earlierDate(earliest, date) : date),
      null
    );

  if (!firstSignal || daysBetween(firstSignal, input.asOf) < 0) {
    return {
      asOf: input.asOf,
      staticPriorKcal: prior,
      expenditureKcal: prior,
      confidence: "calibrating",
      impliedKcal: null,
      loggedDaysLast7: 0,
      weighInsLast14: 0,
      includedDays: 0,
      series: [],
    };
  }

  let expenditure = prior;
  let confidence: ExpenditureConfidence = "calibrating";
  let impliedKcal: number | null = null;
  let loggedDaysLast7 = 0;
  let weighInsLast14 = 0;
  let includedDays = 0;
  const series: ExpenditurePoint[] = [];

  for (const date of eachDate(firstSignal, input.asOf)) {
    const inclusion = inclusionFor(
      intakeByDate.get(date),
      input.profile.minValidDayKcal
    );
    if (inclusion.included) {
      includedDays += 1;
    }
    // The last seven days that are over, so logging shows no gap for today.
    const isOpen =
      input.openFrom !== undefined &&
      date >= input.openFrom &&
      !intakeByDate.has(date);
    const windowEnd = isOpen ? addCalendarDays(input.openFrom!, -1) : date;
    const windowStart = addCalendarDays(
      windowEnd,
      -(ADHERENCE_WINDOW_DAYS - 1)
    );
    const weighStart = addCalendarDays(date, -(WEIGH_IN_WINDOW_DAYS - 1));
    loggedDaysLast7 = countIncluded(
      intakeByDate,
      windowStart,
      windowEnd,
      input.profile.minValidDayKcal
    );
    weighInsLast14 = countWeighIns(weightDates, weighStart, date);
    const pastCalibration = daysBetween(firstSignal, date) >= CALIBRATION_DAYS;
    const canUpdate =
      pastCalibration &&
      loggedDaysLast7 >= MIN_LOGGED_DAYS &&
      weighInsLast14 >= MIN_WEIGH_INS;

    if (canUpdate) {
      confidence = "updating";
      impliedKcal = impliedExpenditure(
        intakeByDate,
        trend,
        windowStart,
        windowEnd,
        date,
        input.profile.minValidDayKcal
      );
      if (impliedKcal != null) {
        const clamped = clamp(
          impliedKcal,
          Math.max(1000, expenditure * 0.75),
          Math.min(8000, expenditure * 1.35)
        );
        impliedKcal = clamped;
        expenditure += EXPENDITURE_STEP * (clamped - expenditure);
      }
    } else if (pastCalibration) {
      confidence = "holding";
      impliedKcal = null;
    } else {
      confidence = "calibrating";
      impliedKcal = null;
    }

    series.push({
      date,
      intakeKcal: inclusion.included ? inclusion.caloriesKcal : null,
      included: inclusion.included,
      expenditureKcal: roundKcal(expenditure),
      trendKg: trendOn(trend, date),
      confidence,
    });
  }

  const latest = series.at(-1);
  return {
    asOf: input.asOf,
    staticPriorKcal: prior,
    expenditureKcal: latest?.expenditureKcal ?? prior,
    confidence: latest?.confidence ?? "calibrating",
    impliedKcal,
    loggedDaysLast7,
    weighInsLast14,
    includedDays,
    series,
  };
}

function countIncluded(
  intakeByDate: ReadonlyMap<string, IntakeDay>,
  start: string,
  end: string,
  minValidDayKcal: number
): number {
  let count = 0;
  for (const date of eachDate(start, end)) {
    if (inclusionFor(intakeByDate.get(date), minValidDayKcal).included) {
      count += 1;
    }
  }
  return count;
}

function countWeighIns(
  weightDates: ReadonlySet<string>,
  start: string,
  end: string
): number {
  let count = 0;
  for (const date of eachDate(start, end)) {
    if (weightDates.has(date)) {
      count += 1;
    }
  }
  return count;
}

function impliedExpenditure(
  intakeByDate: ReadonlyMap<string, IntakeDay>,
  trend: ReturnType<typeof trendWeightSeries>,
  start: string,
  end: string,
  /** The weights go up to this day, also when its food doesn't count yet. */
  weightsThrough: string,
  minValidDayKcal: number
): number | null {
  let sum = 0;
  let count = 0;
  for (const date of eachDate(start, end)) {
    const inclusion = inclusionFor(intakeByDate.get(date), minValidDayKcal);
    if (!inclusion.included) {
      continue;
    }
    sum += inclusion.caloriesKcal;
    count += 1;
  }
  if (count === 0) {
    return null;
  }
  const trendStart = trendOn(trend, start);
  const trendEnd = trendOn(trend, weightsThrough);
  if (trendStart == null || trendEnd == null) {
    return null;
  }
  const span = Math.max(1, daysBetween(start, weightsThrough));
  const slope = clamp(
    (trendEnd - trendStart) / span,
    -MAX_TREND_SLOPE_KG_PER_DAY,
    MAX_TREND_SLOPE_KG_PER_DAY
  );
  return sum / count - slope * KCAL_PER_KG;
}
