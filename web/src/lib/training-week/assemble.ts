import { formatInTimeZone } from "date-fns-tz";
import { resolveAnalyticsTimeZone } from "@/lib/analytics/time-bucket";
import {
  whoopCaloriesKcal,
  whoopMinutes,
  whoopTimeAsleepMinutes,
} from "@/lib/muse/whoop";

const CALENDAR_DAY = /^(\d{4}-\d{2}-\d{2})/;
const DAY_MS = 86_400_000;

const CARDIO_SPORTS = new Set(["run", "ride", "walk", "hike"]);

export type ProviderConnection = "connected" | "disconnected";

export type LaneKind = "disconnected" | "empty" | "sessions";

export type LaneSummary = {
  connection: ProviderConnection;
  count: number;
  kind: LaneKind;
};

export type WhoopCycleRef = {
  userId: string;
  localDate: string;
  startTime: Date | string;
  recoveryScore: number | string | null;
  strain: number | string | null;
  stepCount?: number | string | null;
  /** Whoop sleep performance, 0–100. */
  sleepPerformance?: number | string | null;
  inBedMilli?: number | string | null;
  awakeMilli?: number | string | null;
  kilojoule?: number | string | null;
};

export type WhoopBadge = {
  recoveryScore: number | null;
  strain: number | null;
};

/**
 * A day on the Dashboard: the activity badge, the cycle's steps, and the
 * sleep and calorie figures the Whoop day already stores.
 */
export type WhoopDaySignal = WhoopBadge & {
  stepCount: number | null;
  sleepPerformance: number | null;
  /** Minutes asleep, or minutes in bed when Whoop has no awake split. */
  timeAsleepMin: number | null;
  caloriesBurnedKcal: number | null;
};

export type WeekActivity = {
  id: string;
  userId: string;
  providerSlug: string | null;
  sport: string;
  title: string | null;
  startTime: Date | string | null;
  durationSec: number | null;
  distanceM: number | null;
  setCount: number;
  exerciseCount: number;
  volumeKg: number;
};

export type CardioEntry = {
  id: string;
  sport: string;
  title: string | null;
  durationSec: number | null;
  distanceM: number | null;
};

export type LiftingEntry = {
  id: string;
  title: string | null;
  setCount: number;
  exerciseCount: number;
  volumeKg: number;
};

export type NutritionDayStatus = "normal" | "fasting" | "incomplete";

export type TrainingWeekNutritionDay = {
  date: string;
  caloriesKcal: number;
  proteinG: number;
  status: NutritionDayStatus;
};

/**
 * Tasks for one day: completions that happened that local day, and tasks
 * still open that are due that day. Together they are the day's tasks.
 */
export type TaskDayCounts = {
  completed: number;
  open: number;
};

/**
 * Done out of the period's tasks: what got done, plus what is still open and
 * due. A task done early or with no date still counts once, on the day it
 * was done.
 */
export function taskFraction(tasks: TaskDayCounts): string {
  return `${tasks.completed.toLocaleString()}/${(
    tasks.completed + tasks.open
  ).toLocaleString()}`;
}

export type TrainingWeekTaskDay = TaskDayCounts & { date: string };

export type TrainingWeekDay = {
  /** Owner-only dashboard metric. Disabled accounts receive no field. */
  privateCounter?: { label: string; count: number; lastTime: string | null };
  date: string;
  isToday: boolean;
  tasks: TaskDayCounts;
  nutrition: {
    caloriesKcal: number;
    proteinG: number;
    status: NutritionDayStatus;
    logged: boolean;
  } | null;
  whoop: {
    connection: ProviderConnection;
    signal: WhoopDaySignal | null;
  };
  cardio: {
    connection: ProviderConnection;
    activities: CardioEntry[];
  };
  lifting: {
    connection: ProviderConnection;
    workouts: LiftingEntry[];
  };
};

export type TrainingWeek = {
  timeZone: string;
  today: string;
  weekStart: string;
  weekEnd: string;
  isCurrentWeek: boolean;
  canGoNext: boolean;
  previousWeek: string;
  nextWeek: string | null;
  summary: {
    cardio: LaneSummary;
    lifting: LaneSummary;
    recovery: {
      connection: ProviderConnection;
      average: number | null;
    };
    nutrition: {
      configured: boolean;
      averageCaloriesKcal: number | null;
      targetCaloriesKcal: number | null;
      targetProteinG: number | null;
    };
    /** Done this week, and still open with a due date this week. */
    tasks: TaskDayCounts;
  };
  days: TrainingWeekDay[];
};

export type TrainingWeekInput = {
  viewerId: string;
  timeZone: string;
  weekStart: string | null;
  now: Date;
  connections: {
    strava: ProviderConnection;
    hevy: ProviderConnection;
    whoop: ProviderConnection;
  };
  activities: readonly WeekActivity[];
  cycles: readonly WhoopCycleRef[];
  nutrition?: {
    configured: boolean;
    targetCaloriesKcal: number | null;
    targetProteinG?: number | null;
    days: readonly TrainingWeekNutritionDay[];
  };
  tasks?: readonly TrainingWeekTaskDay[];
};

export function readBrowserTimeZone(): string {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
  } catch {
    return "UTC";
  }
}

export function calendarDayKey(
  value: string | Date | null | undefined
): string | null {
  if (value == null || value === "") {
    return null;
  }
  if (value instanceof Date) {
    if (Number.isNaN(value.getTime())) {
      return null;
    }
    const month = String(value.getUTCMonth() + 1).padStart(2, "0");
    const day = String(value.getUTCDate()).padStart(2, "0");
    return `${value.getUTCFullYear()}-${month}-${day}`;
  }
  const match = CALENDAR_DAY.exec(value);
  return match ? match[1] : null;
}

export function addCalendarDays(day: string, days: number): string {
  const key = calendarDayKey(day);
  if (!key) {
    return day;
  }
  const [year, month, date] = key.split("-").map(Number);
  return (
    calendarDayKey(new Date(Date.UTC(year, month - 1, date + days))) ?? key
  );
}

/** Monday on or before a calendar date. Weeks match Postgres DATE_TRUNC('week'). */
export function mondayOnOrBefore(day: string): string {
  const key = calendarDayKey(day);
  if (!key) {
    return day;
  }
  const [year, month, date] = key.split("-").map(Number);
  const utc = new Date(Date.UTC(year, month - 1, date));
  const daysFromMonday = (utc.getUTCDay() + 6) % 7;
  return (
    calendarDayKey(new Date(utc.getTime() - daysFromMonday * DAY_MS)) ?? key
  );
}

export function localCalendarDate(
  instant: Date,
  timeZone: string
): string | null {
  if (Number.isNaN(instant.getTime())) {
    return null;
  }
  const zone = resolveAnalyticsTimeZone({ requested: timeZone });
  try {
    return formatInTimeZone(instant, zone, "yyyy-MM-dd");
  } catch {
    return formatInTimeZone(instant, "UTC", "yyyy-MM-dd");
  }
}

/**
 * Calendar day of an activity instant in the viewer zone.
 * Pass an absolute instant. Stored `start_time` values are UTC clock times,
 * so format them with a Z before calling this.
 */
export function activityLocalDate(
  startTime: Date | string | null | undefined,
  timeZone: string
): string | null {
  if (startTime == null || startTime === "") {
    return null;
  }
  const instant = startTime instanceof Date ? startTime : new Date(startTime);
  return localCalendarDate(instant, timeZone);
}

export function weekStartMonday(instant: Date, timeZone: string): string {
  const day =
    localCalendarDate(instant, timeZone) ??
    localCalendarDate(instant, "UTC") ??
    "1970-01-01";
  return mondayOnOrBefore(day);
}

export function clampWeekStart(
  requested: string | null,
  now: Date,
  timeZone: string
): {
  weekStart: string;
  weekEnd: string;
  isCurrentWeek: boolean;
  canGoNext: boolean;
  previousWeek: string;
  nextWeek: string | null;
} {
  const current = weekStartMonday(now, timeZone);
  const requestedMonday = requested ? mondayOnOrBefore(requested) : current;
  const weekStart = requestedMonday > current ? current : requestedMonday;
  const isCurrentWeek = weekStart === current;
  return {
    weekStart,
    weekEnd: addCalendarDays(weekStart, 6),
    isCurrentWeek,
    canGoNext: !isCurrentWeek,
    previousWeek: addCalendarDays(weekStart, -7),
    nextWeek: isCurrentWeek ? null : addCalendarDays(weekStart, 7),
  };
}

/**
 * Default dashboard row: seven days with today in the 4th column or later.
 * Starts on the earlier of this week's Monday and (today minus three days).
 * Thursday–Sunday stay on the Monday–Sunday week; Monday–Wednesday slide back.
 */
export function dashboardDefaultWeekStart(today: string): string {
  const monday = mondayOnOrBefore(today);
  const slid = addCalendarDays(today, -3);
  return slid < monday ? slid : monday;
}

/**
 * Bounds for a training-week response. A past requested date stays a
 * Monday-to-Sunday calendar week. No request, or a request that resolves
 * to the current week, is the dashboard default row.
 */
export function resolveTrainingWeekBounds(
  requested: string | null,
  now: Date,
  timeZone: string
): {
  weekStart: string;
  weekEnd: string;
  isCurrentWeek: boolean;
  canGoNext: boolean;
  previousWeek: string;
  nextWeek: string | null;
} {
  if (requested) {
    const calendar = clampWeekStart(requested, now, timeZone);
    if (!calendar.isCurrentWeek) {
      return calendar;
    }
  }
  const today =
    localCalendarDate(now, timeZone) ??
    localCalendarDate(now, "UTC") ??
    "1970-01-01";
  const currentMonday = mondayOnOrBefore(today);
  const weekStart = dashboardDefaultWeekStart(today);
  return {
    weekStart,
    weekEnd: addCalendarDays(weekStart, 6),
    isCurrentWeek: true,
    canGoNext: false,
    previousWeek: addCalendarDays(currentMonday, -7),
    nextWeek: null,
  };
}

/** UTC-date pad around a seven-day window, covering zone offsets at both ends. */
export function trainingWeekQueryRange(weekStart: string): {
  queryStart: string;
  queryEnd: string;
} {
  return {
    queryStart: addCalendarDays(weekStart, -2),
    queryEnd: addCalendarDays(weekStart, 9),
  };
}

export function weekDates(weekStart: string): string[] {
  return Array.from({ length: 7 }, (_, index) =>
    addCalendarDays(weekStart, index)
  );
}

function finiteNumber(
  value: number | string | null | undefined
): number | null {
  if (value == null || value === "") {
    return null;
  }
  const number = typeof value === "number" ? value : Number(value);
  return Number.isFinite(number) ? number : null;
}

function startMillis(value: Date | string): number {
  const time = new Date(value).getTime();
  return Number.isFinite(time) ? time : 0;
}

/**
 * One Whoop cycle for a user and local date. Multiple rows prefer the latest
 * start_time. Another user's row never matches.
 */
export function pickWhoopForLocalDate(
  cycles: readonly WhoopCycleRef[],
  userId: string,
  localDate: string
): WhoopBadge | null {
  const latest = latestWhoopCycle(cycles, userId, localDate);
  if (!latest) {
    return null;
  }
  return {
    recoveryScore: finiteNumber(latest.recoveryScore),
    strain: finiteNumber(latest.strain),
  };
}

function latestWhoopCycle(
  cycles: readonly WhoopCycleRef[],
  userId: string,
  localDate: string
): WhoopCycleRef | null {
  let latest: WhoopCycleRef | null = null;
  let latestStart = Number.NEGATIVE_INFINITY;
  for (const cycle of cycles) {
    if (cycle.userId !== userId || cycle.localDate !== localDate) {
      continue;
    }
    const start = startMillis(cycle.startTime);
    if (!latest || start >= latestStart) {
      latest = cycle;
      latestStart = start;
    }
  }
  return latest;
}

function sleepMinutes(cycle: WhoopCycleRef): number | null {
  const inBed = finiteNumber(cycle.inBedMilli);
  const awake = finiteNumber(cycle.awakeMilli);
  const asleep = whoopTimeAsleepMinutes(inBed, awake);
  if (asleep != null) {
    return asleep;
  }
  // No awake split: the Whoop panel's "In bed" time is the sleep we have.
  if (awake == null) {
    return whoopMinutes(inBed);
  }
  return null;
}

/**
 * Recovery, strain, steps, sleep and calories burned for one of the viewer's
 * own days. Whoop counts steps and calories per cycle (wake to wake), so the
 * day takes its latest cycle. Null when that cycle has none of them.
 */
export function whoopSignalForDay(input: {
  cycles: readonly WhoopCycleRef[];
  viewerId: string;
  localDate: string;
}): WhoopDaySignal | null {
  const latest = latestWhoopCycle(
    input.cycles,
    input.viewerId,
    input.localDate
  );
  if (!latest) {
    return null;
  }
  const recoveryScore = finiteNumber(latest.recoveryScore);
  const strain = finiteNumber(latest.strain);
  const steps = finiteNumber(latest.stepCount);
  const stepCount = steps == null || steps < 0 ? null : Math.round(steps);
  const performance = finiteNumber(latest.sleepPerformance);
  const sleepPerformance =
    performance == null || performance < 0 ? null : performance;
  const asleep = sleepMinutes(latest);
  const timeAsleepMin = asleep == null || asleep < 0 ? null : asleep;
  const burned = whoopCaloriesKcal(finiteNumber(latest.kilojoule));
  const caloriesBurnedKcal = burned == null || burned < 0 ? null : burned;
  if (
    recoveryScore == null &&
    strain == null &&
    stepCount == null &&
    sleepPerformance == null &&
    timeAsleepMin == null &&
    caloriesBurnedKcal == null
  ) {
    return null;
  }
  return {
    recoveryScore,
    strain,
    stepCount,
    sleepPerformance,
    timeAsleepMin,
    caloriesBurnedKcal,
  };
}

/** Badge for the viewer's own activity. Missing cycles omit the badge. */
export function whoopBadgeForActivity(input: {
  cycles: readonly WhoopCycleRef[];
  activityUserId: string;
  viewerId: string;
  localDate: string | null;
}): WhoopBadge | null {
  if (input.activityUserId !== input.viewerId || !input.localDate) {
    return null;
  }
  const signal = pickWhoopForLocalDate(
    input.cycles,
    input.viewerId,
    input.localDate
  );
  if (!signal || (signal.recoveryScore == null && signal.strain == null)) {
    return null;
  }
  return signal;
}

/** Average of recovery scores that exist. Nulls and missing days are skipped. */
export function averageRecovery(
  scores: readonly (number | null | undefined)[]
): number | null {
  let sum = 0;
  let count = 0;
  for (const score of scores) {
    if (typeof score !== "number" || !Number.isFinite(score)) {
      continue;
    }
    sum += score;
    count += 1;
  }
  if (count === 0) {
    return null;
  }
  return sum / count;
}

export function formatRecoveryAverage(value: number): string {
  const rounded = Math.round(value * 10) / 10;
  return Number.isInteger(rounded) ? String(rounded) : rounded.toFixed(1);
}

/**
 * A disconnected provider is not the same as a connected provider with no
 * sessions. Callers must not render a zero for the disconnected case.
 */
export function summarizeLane(
  connection: ProviderConnection,
  count: number
): LaneSummary {
  if (connection === "disconnected") {
    return { connection, count, kind: "disconnected" };
  }
  if (count <= 0) {
    return { connection, count: 0, kind: "empty" };
  }
  return { connection, count, kind: "sessions" };
}

export function isCardioActivity(activity: {
  providerSlug: string | null;
  sport: string;
}): boolean {
  if (activity.providerSlug === "hevy") {
    return false;
  }
  if (activity.providerSlug === "strava") {
    return true;
  }
  return CARDIO_SPORTS.has(activity.sport);
}

/**
 * Hevy workouts and manually logged strength sessions both belong in the
 * lifting lane. Strava activities stay in cardio, even a Strava strength
 * session, so one workout is never counted in both lanes.
 */
export function isLiftingActivity(activity: {
  providerSlug: string | null;
  sport: string;
}): boolean {
  if (activity.providerSlug === "hevy") {
    return true;
  }
  if (activity.providerSlug === "strava") {
    return false;
  }
  return activity.sport === "strength";
}

export function bucketActivitiesByLocalDate(
  activities: readonly WeekActivity[],
  timeZone: string
): Map<string, WeekActivity[]> {
  const buckets = new Map<string, WeekActivity[]>();
  for (const activity of activities) {
    const date = activityLocalDate(activity.startTime, timeZone);
    if (!date) {
      continue;
    }
    const list = buckets.get(date) ?? [];
    list.push(activity);
    buckets.set(date, list);
  }
  return buckets;
}

function byStartTime(left: WeekActivity, right: WeekActivity): number {
  const leftTime = left.startTime ? startMillis(left.startTime) : 0;
  const rightTime = right.startTime ? startMillis(right.startTime) : 0;
  return leftTime - rightTime;
}

export function assembleTrainingWeek(input: TrainingWeekInput): TrainingWeek {
  const timeZone = resolveAnalyticsTimeZone({ requested: input.timeZone });
  const bounds = resolveTrainingWeekBounds(
    input.weekStart,
    input.now,
    timeZone
  );
  const today = localCalendarDate(input.now, timeZone) ?? bounds.weekStart;
  const dates = weekDates(bounds.weekStart);
  const buckets = bucketActivitiesByLocalDate(input.activities, timeZone);
  const nutritionByDate = new Map(
    (input.nutrition?.days ?? []).map((day) => [day.date, day])
  );
  const nutritionConfigured = input.nutrition?.configured === true;
  const tasksByDate = new Map<string, TaskDayCounts>();
  for (const row of input.tasks ?? []) {
    const current = tasksByDate.get(row.date) ?? { completed: 0, open: 0 };
    tasksByDate.set(row.date, {
      completed: current.completed + Math.max(0, row.completed),
      open: current.open + Math.max(0, row.open),
    });
  }

  let cardioCount = 0;
  let liftingCount = 0;
  let nutritionCalories = 0;
  let nutritionLoggedDays = 0;
  let tasksCompleted = 0;
  let tasksOpen = 0;
  const days = dates.map((date) => {
    const taskCounts = tasksByDate.get(date) ?? { completed: 0, open: 0 };
    tasksCompleted += taskCounts.completed;
    tasksOpen += taskCounts.open;
    const activities = (buckets.get(date) ?? [])
      .filter((activity) => activity.userId === input.viewerId)
      .sort(byStartTime);
    const cardio = activities.filter(isCardioActivity);
    const lifting = activities.filter(isLiftingActivity);
    cardioCount += cardio.length;
    liftingCount += lifting.length;
    const nutritionDay = nutritionByDate.get(date);
    const nutritionStatus = nutritionDay?.status ?? "normal";
    const nutritionCaloriesKcal = nutritionDay?.caloriesKcal ?? 0;
    const nutritionLogged =
      nutritionConfigured &&
      (nutritionStatus !== "normal" || nutritionCaloriesKcal > 0);
    if (nutritionLogged && nutritionStatus !== "incomplete") {
      nutritionCalories +=
        nutritionStatus === "fasting" ? 0 : nutritionCaloriesKcal;
      nutritionLoggedDays += 1;
    }
    const signal =
      input.connections.whoop === "connected"
        ? whoopSignalForDay({
            cycles: input.cycles,
            viewerId: input.viewerId,
            localDate: date,
          })
        : null;
    return {
      date,
      isToday: date === today,
      tasks: taskCounts,
      nutrition: nutritionConfigured
        ? {
            caloriesKcal: nutritionCaloriesKcal,
            proteinG: nutritionDay?.proteinG ?? 0,
            status: nutritionStatus,
            logged: nutritionLogged,
          }
        : null,
      whoop: {
        connection: input.connections.whoop,
        signal,
      },
      cardio: {
        connection: input.connections.strava,
        activities: cardio.map((activity) => ({
          id: activity.id,
          sport: activity.sport,
          title: activity.title,
          durationSec: activity.durationSec,
          distanceM: activity.distanceM,
        })),
      },
      lifting: {
        connection: input.connections.hevy,
        workouts: lifting.map((activity) => ({
          id: activity.id,
          title: activity.title,
          setCount: activity.setCount,
          exerciseCount: activity.exerciseCount,
          volumeKg: activity.volumeKg,
        })),
      },
    };
  });

  return {
    timeZone,
    today,
    weekStart: bounds.weekStart,
    weekEnd: bounds.weekEnd,
    isCurrentWeek: bounds.isCurrentWeek,
    canGoNext: bounds.canGoNext,
    previousWeek: bounds.previousWeek,
    nextWeek: bounds.nextWeek,
    summary: {
      cardio: summarizeLane(input.connections.strava, cardioCount),
      lifting: summarizeLane(input.connections.hevy, liftingCount),
      recovery: {
        connection: input.connections.whoop,
        average:
          input.connections.whoop === "connected"
            ? averageRecovery(
                days.map((day) => day.whoop.signal?.recoveryScore)
              )
            : null,
      },
      nutrition: {
        configured: nutritionConfigured,
        averageCaloriesKcal:
          nutritionLoggedDays > 0
            ? Math.round(nutritionCalories / nutritionLoggedDays)
            : null,
        targetCaloriesKcal: input.nutrition?.targetCaloriesKcal ?? null,
        targetProteinG: input.nutrition?.targetProteinG ?? null,
      },
      tasks: { completed: tasksCompleted, open: tasksOpen },
    },
    days,
  };
}
