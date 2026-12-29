import type { DistanceUnit } from "@/lib/fitness/distance";
import { formatDistance } from "@/lib/fitness/distance";
import { kgToLbs, type WeightUnit } from "@/lib/fitness/weight";
import { formatDurationSec } from "@/lib/muse/format";
import {
  type CardioEntry,
  type LiftingEntry,
  taskFraction,
  type TrainingWeekDay,
  type WhoopDaySignal,
} from "@/lib/training-week/assemble";

/** A bold number, or the words around it. One piece is one phone grid cell. */
export type TodaySegment = {
  text: string;
  strong?: boolean;
};

/**
 * One item on the Today row. A session is a single item, the way the day
 * card draws it: "Run 8.2 km", or "2 cardio 21.4 km" when several share a lane.
 */
export type TodayPiece = {
  key: string;
  segments: TodaySegment[];
  link: TodayLink;
};

export function piecePlain(piece: TodayPiece): string {
  return piece.segments.map((segment) => segment.text).join("");
}

export type TodayLink =
  | { to: "/dashboard/fitness" }
  | { to: "/dashboard/fitness/workouts/$id"; params: { id: string } }
  | { to: "/dashboard/health"; search: { tab: "food" | "whoop"; date: string } }
  | { to: "/dashboard/tasks"; search: { view: "today" } };

const SPORT_LABELS: Record<string, string> = {
  run: "Run",
  ride: "Ride",
  walk: "Walk",
  hike: "Hike",
  swim: "Swim",
  strength: "Lift",
  workout: "Lift",
  weighttraining: "Lift",
};

function sportLabel(sport: string): string {
  const key = sport.trim().toLowerCase();
  if (SPORT_LABELS[key]) {
    return SPORT_LABELS[key];
  }
  if (!key) {
    return "Activity";
  }
  return key.charAt(0).toUpperCase() + key.slice(1);
}

function wholeVolume(volumeKg: number, unit: WeightUnit): string | null {
  if (!(volumeKg > 0)) {
    return null;
  }
  const amount = unit === "lbs" ? kgToLbs(volumeKg) : volumeKg;
  if (amount == null || !Number.isFinite(amount)) {
    return null;
  }
  return `${Math.round(amount).toLocaleString()} ${unit}`;
}

function distanceText(distanceM: number, unit: DistanceUnit): string | null {
  if (!(distanceM > 0)) {
    return null;
  }
  const formatted = formatDistance(distanceM, unit);
  return formatted === "-" ? null : formatted;
}

function durationText(durationSec: number): string | null {
  if (!(durationSec > 0)) {
    return null;
  }
  const formatted = formatDurationSec(durationSec);
  return formatted === "-" ? null : formatted;
}

function workoutLink(id: string): TodayLink {
  return { to: "/dashboard/fitness/workouts/$id", params: { id } };
}

function fitnessLink(): TodayLink {
  return { to: "/dashboard/fitness" };
}

function healthLink(tab: "food" | "whoop", date: string): TodayLink {
  return { to: "/dashboard/health", search: { tab, date } };
}

function cardioMeasure(activities: readonly CardioEntry[], unit: DistanceUnit) {
  const distanceM = activities.reduce(
    (sum, item) =>
      sum + (item.distanceM != null && item.distanceM > 0 ? item.distanceM : 0),
    0
  );
  const distance = distanceText(distanceM, unit);
  if (distance) {
    return distance;
  }
  const durationSec = activities.reduce(
    (sum, item) =>
      sum +
      (item.durationSec != null && item.durationSec > 0 ? item.durationSec : 0),
    0
  );
  return durationText(durationSec);
}

function cardioPieces(day: TrainingWeekDay, unit: DistanceUnit): TodayPiece[] {
  const activities = day.cardio.activities;
  if (activities.length === 0) {
    return [];
  }
  const link =
    activities.length === 1 ? workoutLink(activities[0].id) : fitnessLink();
  const measure = cardioMeasure(activities, unit);
  if (activities.length === 1) {
    const sport = sportLabel(activities[0].sport);
    return [
      {
        key: "cardio",
        segments: measure
          ? [{ text: `${sport} ` }, { text: measure, strong: true }]
          : [{ text: sport, strong: true }],
        link,
      },
    ];
  }
  const segments: TodaySegment[] = [
    { text: String(activities.length), strong: true },
    { text: " cardio" },
  ];
  if (measure) {
    segments.push({ text: ` ${measure}`, strong: true });
  }
  return [{ key: "cardio", segments, link }];
}

function liftingVolume(workouts: readonly LiftingEntry[], unit: WeightUnit) {
  const volumeKg = workouts.reduce(
    (sum, item) => sum + (item.volumeKg > 0 ? item.volumeKg : 0),
    0
  );
  return wholeVolume(volumeKg, unit);
}

function liftingPieces(day: TrainingWeekDay, unit: WeightUnit): TodayPiece[] {
  const workouts = day.lifting.workouts;
  if (workouts.length === 0) {
    return [];
  }
  const link =
    workouts.length === 1 ? workoutLink(workouts[0].id) : fitnessLink();
  const volume = liftingVolume(workouts, unit);
  if (workouts.length === 1) {
    return [
      {
        key: "lifting",
        segments: volume
          ? [{ text: "Lift " }, { text: volume, strong: true }]
          : [{ text: "Lift", strong: true }],
        link,
      },
    ];
  }
  const segments: TodaySegment[] = [
    { text: String(workouts.length), strong: true },
    { text: " lifting" },
  ];
  if (volume) {
    segments.push({ text: ` ${volume}`, strong: true });
  }
  return [{ key: "lifting", segments, link }];
}

function formatStrain(value: number): string {
  return value.toLocaleString(undefined, {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  });
}

function formatMinutes(minutes: number): string {
  const total = Math.max(0, Math.round(minutes));
  const hours = Math.floor(total / 60);
  const rest = total % 60;
  if (hours === 0) {
    return `${rest}m`;
  }
  return `${hours}h ${rest}m`;
}

function whoopPieces(day: TrainingWeekDay): TodayPiece[] {
  if (day.whoop.connection !== "connected" || !day.whoop.signal) {
    return [];
  }
  const signal = day.whoop.signal;
  const link = healthLink("whoop", day.date);
  const pieces: TodayPiece[] = [];
  if (signal.recoveryScore != null && Number.isFinite(signal.recoveryScore)) {
    pieces.push({
      key: "recovery",
      segments: [
        { text: `${Math.round(signal.recoveryScore)}%`, strong: true },
        { text: " recovery" },
      ],
      link,
    });
  }
  if (signal.strain != null && Number.isFinite(signal.strain)) {
    pieces.push({
      key: "strain",
      segments: [
        { text: formatStrain(signal.strain), strong: true },
        { text: " strain" },
      ],
      link,
    });
  }
  const sleep = sleepPiece(signal);
  if (sleep) {
    pieces.push({ key: "sleep", segments: sleep, link });
  }
  if (signal.stepCount != null && Number.isFinite(signal.stepCount)) {
    pieces.push({
      key: "steps",
      segments: [
        { text: Math.round(signal.stepCount).toLocaleString(), strong: true },
        { text: " steps" },
      ],
      link,
    });
  }
  if (
    signal.caloriesBurnedKcal != null &&
    signal.caloriesBurnedKcal > 0 &&
    Number.isFinite(signal.caloriesBurnedKcal)
  ) {
    pieces.push({
      key: "burned",
      segments: [
        {
          text: Math.round(signal.caloriesBurnedKcal).toLocaleString(),
          strong: true,
        },
        { text: " kcal burned" },
      ],
      link,
    });
  }
  return pieces;
}

/**
 * Whoop's Sleep stat is the performance score. Duration is the fallback
 * when the cycle has time asleep (or time in bed) and no score yet.
 */
function sleepPiece(signal: WhoopDaySignal): TodaySegment[] | null {
  if (
    signal.sleepPerformance != null &&
    Number.isFinite(signal.sleepPerformance)
  ) {
    return [
      { text: `${Math.round(signal.sleepPerformance)}%`, strong: true },
      { text: " sleep" },
    ];
  }
  if (signal.timeAsleepMin != null && signal.timeAsleepMin > 0) {
    return [
      { text: formatMinutes(signal.timeAsleepMin), strong: true },
      { text: " sleep" },
    ];
  }
  return null;
}

function counted(value: number): string {
  return Math.round(value).toLocaleString();
}

function foodPieces(
  day: TrainingWeekDay,
  targetCaloriesKcal: number | null,
  targetProteinG: number | null
): TodayPiece[] {
  const nutrition = day.nutrition;
  if (!nutrition?.logged) {
    return [];
  }
  const link = healthLink("food", day.date);
  if (nutrition.status === "fasting") {
    return [
      { key: "food", segments: [{ text: "Fasting", strong: true }], link },
    ];
  }
  if (nutrition.status === "incomplete") {
    return [
      { key: "food", segments: [{ text: "Incomplete", strong: true }], link },
    ];
  }
  const calorieTarget =
    targetCaloriesKcal != null && targetCaloriesKcal > 0
      ? Math.round(targetCaloriesKcal)
      : null;
  const eaten = counted(nutrition.caloriesKcal);
  const pieces: TodayPiece[] = [
    {
      key: "food",
      segments: [
        {
          text:
            calorieTarget != null
              ? `${eaten} / ${calorieTarget.toLocaleString()}`
              : eaten,
          strong: true,
        },
        { text: " kcal eaten" },
      ],
      link,
    },
  ];
  const proteinTarget =
    targetProteinG != null && targetProteinG > 0
      ? Math.round(targetProteinG)
      : null;
  const protein = Math.round(nutrition.proteinG);
  if (proteinTarget != null) {
    pieces.push({
      key: "protein",
      segments: [
        {
          text: `${protein.toLocaleString()} / ${proteinTarget.toLocaleString()}`,
          strong: true,
        },
        { text: " g protein" },
      ],
      link,
    });
  } else if (protein > 0) {
    pieces.push({
      key: "protein",
      segments: [
        { text: protein.toLocaleString(), strong: true },
        { text: " g protein" },
      ],
      link,
    });
  }
  return pieces;
}

/**
 * What the Today row lists, in order. A missing service or an empty log is
 * left out: no "0 cardio" and no connect prompt (those stay on the week row).
 */
export function todaySummaryPieces(input: {
  day: TrainingWeekDay;
  targetCaloriesKcal: number | null;
  targetProteinG: number | null;
  distanceUnit: DistanceUnit;
  weightUnit: WeightUnit;
}): TodayPiece[] {
  const { day } = input;
  const pieces = [
    ...cardioPieces(day, input.distanceUnit),
    ...liftingPieces(day, input.weightUnit),
    ...whoopPieces(day),
    ...foodPieces(day, input.targetCaloriesKcal, input.targetProteinG),
  ];
  if (day.tasks.completed + day.tasks.open > 0) {
    pieces.push({
      key: "tasks",
      segments: [
        { text: taskFraction(day.tasks), strong: true },
        { text: " tasks done" },
      ],
      link: { to: "/dashboard/tasks", search: { view: "today" } },
    });
  }
  return pieces;
}

export function todayCard(input: {
  day: TrainingWeekDay;
  targetCaloriesKcal: number | null;
  targetProteinG: number | null;
  distanceUnit: DistanceUnit;
  weightUnit: WeightUnit;
}): TodayCard {
  const { day } = input;
  const sessions: TodaySession[] = [];
  for (const activity of day.cardio.activities) {
    const measure = sessionMeasure(
      activity.distanceM,
      activity.durationSec,
      input.distanceUnit
    );
    const sport = sportLabel(activity.sport);
    sessions.push({
      id: activity.id,
      label: measure ? `${sport} ${measure}` : sport,
      link: workoutLink(activity.id),
    });
  }
  for (const workout of day.lifting.workouts) {
    const volume = wholeVolume(workout.volumeKg, input.weightUnit);
    sessions.push({
      id: workout.id,
      label: volume ? `Lift ${volume}` : "Lift",
      link: workoutLink(workout.id),
    });
  }

  const whoopLink = healthLink("whoop", day.date);
  const signal = day.whoop.connection === "connected" ? day.whoop.signal : null;
  const recovery =
    signal?.recoveryScore != null && Number.isFinite(signal.recoveryScore)
      ? signal.recoveryScore
      : null;
  const strain =
    signal?.strain != null && Number.isFinite(signal.strain)
      ? formatStrain(signal.strain)
      : null;
  const sleepSegments = signal ? sleepPiece(signal) : null;
  const sleep = sleepSegments?.[0]?.text ?? null;
  const steps =
    signal?.stepCount != null && Number.isFinite(signal.stepCount)
      ? Math.round(signal.stepCount).toLocaleString()
      : null;
  const burned =
    signal?.caloriesBurnedKcal != null &&
    signal.caloriesBurnedKcal > 0 &&
    Number.isFinite(signal.caloriesBurnedKcal)
      ? Math.round(signal.caloriesBurnedKcal)
      : null;
  const whoop =
    recovery != null ||
    strain != null ||
    sleep != null ||
    steps != null ||
    burned != null;

  const nutrition = day.nutrition?.logged ? day.nutrition : null;
  const food: TodayFoodCard | null = nutrition
    ? {
        status: nutrition.status,
        eaten: Math.round(nutrition.caloriesKcal),
        target:
          input.targetCaloriesKcal != null && input.targetCaloriesKcal > 0
            ? Math.round(input.targetCaloriesKcal)
            : null,
        protein: Math.round(nutrition.proteinG),
        proteinTarget:
          input.targetProteinG != null && input.targetProteinG > 0
            ? Math.round(input.targetProteinG)
            : null,
        link: healthLink("food", day.date),
      }
    : null;

  const taskTotal = day.tasks.completed + day.tasks.open;
  return {
    sessions,
    recovery,
    strain,
    sleep,
    steps,
    burned,
    food,
    tasks:
      taskTotal > 0
        ? { completed: day.tasks.completed, open: day.tasks.open }
        : null,
    whoopLink: whoop ? whoopLink : null,
    tasksLink:
      taskTotal > 0
        ? { to: "/dashboard/tasks", search: { view: "today" } }
        : null,
  };
}

export type TodaySession = {
  id: string;
  label: string;
  link: TodayLink;
};

export type TodayFoodCard = {
  status: "normal" | "fasting" | "incomplete";
  eaten: number;
  target: number | null;
  protein: number;
  proteinTarget: number | null;
  link: TodayLink;
};

/** Structured today, for the tile and ring cards. Same omissions as the pieces. */
export type TodayCard = {
  sessions: TodaySession[];
  recovery: number | null;
  strain: string | null;
  sleep: string | null;
  steps: string | null;
  burned: number | null;
  food: TodayFoodCard | null;
  tasks: { completed: number; open: number } | null;
  whoopLink: TodayLink | null;
  tasksLink: TodayLink | null;
};

function sessionMeasure(
  distanceM: number | null,
  durationSec: number | null,
  unit: DistanceUnit
): string | null {
  return distanceText(distanceM ?? 0, unit) ?? durationText(durationSec ?? 0);
}
