/**
 * Where a goal started, how far along it is, and when it may be reached.
 * Goals are stored without weights, so these come from the weight trend.
 */
import { addCalendarDays, daysBetween } from "@/lib/nutrition/calendar";
import {
  boundedWeeklyRate,
  CHECK_IN_MIN_WEIGH_INS,
  type GoalType,
} from "@/lib/nutrition/coaching";
import { WEIGH_IN_WINDOW_DAYS } from "@/lib/nutrition/expenditure";
import type { TrendPoint } from "@/lib/nutrition/trend-weight";

/** A weight says something of a day only when it was taken this near to it. */
const NEAR_DAYS = 14;
/** Weights show one decimal, so what shows as the goal weight is reached. */
const REACHED_WITHIN_KG = 0.05;
/** A trend that moved less than this the other way has not turned. */
const MOVING_AWAY_KG = 0.2;
const MOVING_AWAY_MIN_DAYS = 7;
/** A date further off than this says nothing. */
const MAX_ESTIMATE_WEEKS = 260;

export type StoredGoal = {
  goalType: GoalType;
  ratePctPerWeek: number;
  targetWeightKg: number | null;
  startedOn: string;
  /** Null for the active goal. */
  endedOn: string | null;
};

const direction = (goalType: GoalType) =>
  goalType === "lose" ? -1 : goalType === "gain" ? 1 : 0;

function atGoal(goal: StoredGoal, weightKg: number): boolean {
  const way = direction(goal.goalType);
  return (
    way !== 0 &&
    goal.targetWeightKg !== null &&
    (weightKg - goal.targetWeightKg) * way >= -REACHED_WITHIN_KG
  );
}

const lastUpTo = (series: readonly TrendPoint[], day: string) =>
  series.filter(({ date }) => date <= day).at(-1);

/** The trend at the start of a goal: the last weigh-in before, else the first after. */
function startPoint(
  series: readonly TrendPoint[],
  day: string
): TrendPoint | null {
  const before = lastUpTo(series, day);
  if (before && daysBetween(before.date, day) <= NEAR_DAYS) {
    return before;
  }
  const after = series.find(({ date }) => date > day);
  return after && daysBetween(day, after.date) <= NEAR_DAYS ? after : null;
}

/** Whether the goal weight was reached while the goal was on, and not before. */
function wasReached(goal: StoredGoal, series: readonly TrendPoint[]): boolean {
  const start = startPoint(series, goal.startedOn);
  return (
    start !== null &&
    !atGoal(goal, start.trendKg) &&
    series.some(
      ({ date, trendKg }) =>
        date > start.date &&
        (goal.endedOn === null || date <= goal.endedOn) &&
        atGoal(goal, trendKg)
    )
  );
}

/**
 * Stored goals, oldest first, as the goals a person had. Every change is a row
 * of its own, so a new rate, or a goal weight that was added or moved, carries
 * the same goal on. One that turns around does not, and neither does a further
 * goal weight after the first was reached. A goal that was replaced on the day
 * it was set never ran, so it is left out.
 */
export function goalRuns(
  stored: readonly StoredGoal[],
  series: readonly TrendPoint[]
): StoredGoal[] {
  const runs: StoredGoal[] = [];
  for (const goal of stored) {
    if (goal.endedOn !== null && goal.endedOn <= goal.startedOn) {
      continue;
    }
    const last = runs.at(-1);
    const carriesOn =
      last !== undefined &&
      last.goalType === goal.goalType &&
      (last.targetWeightKg === goal.targetWeightKg ||
        !wasReached(last, series));
    if (carriesOn) {
      runs[runs.length - 1] = { ...goal, startedOn: last.startedOn };
    } else {
      runs.push(goal);
    }
  }
  return runs;
}

export type PastGoal = {
  goalType: GoalType;
  targetWeightKg: number | null;
  startedOn: string;
  endedOn: string;
  /** Null when there was no weigh-in near that day. */
  startWeightKg: number | null;
  endWeightKg: number | null;
  reached: boolean;
};

export function pastGoal(
  goal: StoredGoal & { endedOn: string },
  series: readonly TrendPoint[]
): PastGoal {
  const start = startPoint(series, goal.startedOn);
  const end = lastUpTo(series, goal.endedOn);
  // One weigh-in can't be both ends of it.
  const known =
    end &&
    start &&
    end.date > start.date &&
    daysBetween(end.date, goal.endedOn) <= NEAR_DAYS;
  return {
    goalType: goal.goalType,
    targetWeightKg: goal.targetWeightKg,
    startedOn: goal.startedOn,
    endedOn: goal.endedOn,
    startWeightKg: start && start.date <= goal.endedOn ? start.trendKg : null,
    endWeightKg: known ? end.trendKg : null,
    reached: wasReached(goal, series),
  };
}

/** Why there is no estimated date. */
export type NoEstimate =
  | "maintaining"
  | "no_goal_weight"
  | "few_weigh_ins"
  | "reached"
  | "other_side"
  | "moving_away"
  | "calorie_floor"
  | "slow_rate";

export type GoalProgress = {
  startedOn: string;
  startWeightKg: number | null;
  trendWeightKg: number | null;
  /** The day of the last weigh-in. */
  trendOn: string | null;
  /** What the plan aims for, as used: at most 1% down or 0.5% up. */
  ratePctPerWeek: number;
  /** The same in kilograms at the trend weight; below 0 for losing. */
  weeklyChangeKg: number | null;
  estimatedOn: string | null;
  noEstimate: NoEstimate | null;
};

export function goalProgress(input: {
  goal: StoredGoal;
  series: readonly TrendPoint[];
  today: string;
  /** The coached calories can't go low enough for the rate. */
  atCalorieFloor: boolean;
}): GoalProgress {
  const { goal, series, today } = input;
  const now = series.at(-1) ?? null;
  const start = startPoint(series, goal.startedOn);
  const rate = boundedWeeklyRate(goal.goalType, goal.ratePctPerWeek);
  const signedRate = (direction(goal.goalType) * rate) / 100;
  const weeks =
    now && goal.targetWeightKg !== null && signedRate !== 0
      ? Math.log(goal.targetWeightKg / now.trendKg) / Math.log1p(signedRate)
      : null;

  const noEstimate = ((): NoEstimate | null => {
    if (goal.goalType === "maintain") {
      return "maintaining";
    }
    if (goal.targetWeightKg === null) {
      return "no_goal_weight";
    }
    if (now && atGoal(goal, now.trendKg)) {
      return start && atGoal(goal, start.trendKg) ? "other_side" : "reached";
    }
    const from = addCalendarDays(today, 1 - WEIGH_IN_WINDOW_DAYS);
    const recent = series.filter(({ date }) => date >= from);
    if (!now || recent.length < CHECK_IN_MIN_WEIGH_INS) {
      return "few_weigh_ins";
    }
    if (movedAway(goal, series, now, from)) {
      return "moving_away";
    }
    if (input.atCalorieFloor) {
      return "calorie_floor";
    }
    return weeks === null || weeks > MAX_ESTIMATE_WEEKS ? "slow_rate" : null;
  })();

  return {
    startedOn: goal.startedOn,
    startWeightKg: start?.trendKg ?? null,
    trendWeightKg: now?.trendKg ?? null,
    trendOn: now?.date ?? null,
    ratePctPerWeek: rate,
    weeklyChangeKg: now && signedRate * now.trendKg,
    estimatedOn:
      noEstimate === null && weeks !== null
        ? addCalendarDays(today, Math.ceil(weeks * 7))
        : null,
    noEstimate,
  };
}

/** Whether the trend went the other way lately, counted from the goal's start. */
function movedAway(
  goal: StoredGoal,
  series: readonly TrendPoint[],
  now: TrendPoint,
  from: string
): boolean {
  const since = goal.startedOn > from ? goal.startedOn : from;
  const base = startPoint(series, since);
  return (
    base !== null &&
    daysBetween(base.date < since ? since : base.date, now.date) >=
      MOVING_AWAY_MIN_DAYS &&
    (now.trendKg - base.trendKg) * direction(goal.goalType) < -MOVING_AWAY_KG
  );
}
