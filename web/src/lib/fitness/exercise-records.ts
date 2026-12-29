/**
 * Personal records for a logged exercise.
 *
 * Estimated 1RM uses Hevy's rep-to-percentage table:
 * estimated 1RM = weightKg / (percentage / 100).
 * Reps above 30 stay at 50%. Warm-up sets do not count.
 */

import { isWorkingSet } from "@/lib/fitness/set-kind";

const HEVY_ONE_REP_MAX_PERCENTS = [
  100, 97, 94, 92, 89, 86, 83, 81, 78, 75, 73, 71, 70, 68, 67, 65, 64, 63, 61,
  60, 59, 58, 57, 56, 55, 54, 53, 52, 51, 50,
] as const;

const RECENT_SESSION_COUNT = 12;
const RECORD_TIE_KG = 0.000_001;

export type ExerciseRecordHit = {
  valueKg: number;
  weightKg: number;
  reps: number | null;
  activityId: string;
  performedAt: string | null;
};

export type ExerciseRecords = {
  estimatedOneRepMax: ExerciseRecordHit | null;
  heaviestWeight: ExerciseRecordHit | null;
  bestSetVolume: ExerciseRecordHit | null;
};

export type LoggedExerciseSet = {
  exerciseName: string;
  weightKg: number | string | null;
  reps: number | null;
  activityId: string;
  activityTitle: string | null;
  performedAt: Date | string | null;
  setType?: string | null;
};

export type ExerciseSummary = {
  name: string;
  estimatedOneRepMaxKg: number | null;
  heaviestWeightKg: number | null;
  bestSetVolumeKg: number | null;
  lastPerformedAt: string | null;
  recentVolumes: Array<{ performedAt: string | null; volumeKg: number }>;
};

export type ExerciseDetail = ExerciseRecords & {
  name: string;
  volumeSeries: Array<{
    activityId: string;
    title: string | null;
    performedAt: string | null;
    volumeKg: number;
    heaviestWeightKg: number | null;
    estimatedOneRepMaxKg: number | null;
  }>;
  workouts: Array<{
    id: string;
    title: string | null;
    performedAt: string | null;
    volumeKg: number;
    setCount: number;
  }>;
};

type RecordSet = {
  weightKg: number | string | null;
  reps: number | null;
  activityId: string;
  performedAt: Date | string | null;
  setType?: string | null;
};

export type SessionBucket = {
  activityId: string;
  title: string | null;
  performedAt: string | null;
  volumeKg: number;
  heaviestWeightKg: number | null;
  estimatedOneRepMaxKg: number | null;
  setCount: number;
};

/** Percentage of 1RM for a rep count. Null when the set has no full rep. */
export function hevyOneRepMaxPercent(reps: number): number | null {
  if (!Number.isFinite(reps) || reps < 1) {
    return null;
  }
  const repCount = Math.min(Math.floor(reps), HEVY_ONE_REP_MAX_PERCENTS.length);
  return HEVY_ONE_REP_MAX_PERCENTS[repCount - 1] ?? null;
}

/** Hevy estimated 1RM in kilograms. Null when weight or reps cannot count. */
export function estimatedOneRepMaxKg(
  weightKg: number,
  reps: number
): number | null {
  if (!Number.isFinite(weightKg) || weightKg <= 0) {
    return null;
  }
  const percent = hevyOneRepMaxPercent(reps);
  if (percent == null) {
    return null;
  }
  return (weightKg * 100) / percent;
}

/**
 * Volume of one set. Skips missing weight, missing reps, non-finite numbers,
 * zero weight, and zero reps — the same exclusions as computeVolumeKg.
 */
export function setVolumeKg(
  weightKg: number | string | null | undefined,
  reps: number | null | undefined
): number | null {
  if (weightKg == null || reps == null || !Number.isFinite(reps)) {
    return null;
  }
  const weight = parseWeightKg(weightKg);
  if (weight == null || weight === 0 || reps === 0) {
    return null;
  }
  const volume = weight * reps;
  return Number.isFinite(volume) ? volume : null;
}

export function recordsForSets(sets: readonly RecordSet[]): ExerciseRecords {
  let estimatedOneRepMax: ExerciseRecordHit | null = null;
  let heaviestWeight: ExerciseRecordHit | null = null;
  let bestSetVolume: ExerciseRecordHit | null = null;

  for (const loggedSet of sets) {
    if (!isWorkingSet(loggedSet.setType)) {
      continue;
    }
    const weight = parseWeightKg(loggedSet.weightKg);
    const performedAt = toIso(loggedSet.performedAt);
    const reps = finiteReps(loggedSet.reps);

    if (weight != null && weight > 0) {
      heaviestWeight = preferRecord(heaviestWeight, {
        valueKg: weight,
        weightKg: weight,
        reps,
        activityId: loggedSet.activityId,
        performedAt,
      });
    }

    if (weight != null && weight > 0 && reps != null && reps >= 1) {
      const estimate = estimatedOneRepMaxKg(weight, reps);
      if (estimate != null) {
        estimatedOneRepMax = preferRecord(estimatedOneRepMax, {
          valueKg: estimate,
          weightKg: weight,
          reps,
          activityId: loggedSet.activityId,
          performedAt,
        });
      }
    }

    const volume = setVolumeKg(loggedSet.weightKg, reps);
    if (volume != null && volume > 0 && weight != null && weight > 0) {
      bestSetVolume = preferRecord(bestSetVolume, {
        valueKg: volume,
        weightKg: weight,
        reps,
        activityId: loggedSet.activityId,
        performedAt,
      });
    }
  }

  return { estimatedOneRepMax, heaviestWeight, bestSetVolume };
}

export function summarizeExercises(
  sets: readonly LoggedExerciseSet[],
  query?: string | null
): ExerciseSummary[] {
  const needle = query?.trim().toLowerCase() ?? "";
  const summaries: ExerciseSummary[] = [];

  for (const [name, grouped] of groupByExercise(sets)) {
    if (needle && !name.toLowerCase().includes(needle)) {
      continue;
    }
    summaries.push(summarizeExercise(name, grouped));
  }

  summaries.sort((left, right) => {
    const byDate = compareIso(right.lastPerformedAt, left.lastPerformedAt);
    if (byDate !== 0) {
      return byDate;
    }
    return left.name.localeCompare(right.name);
  });

  return summaries;
}

/** The summary of one exercise from all of its sets. */
export function summarizeExercise(
  name: string,
  sets: readonly LoggedExerciseSet[]
): ExerciseSummary {
  const records = recordsForSets(sets);
  const sessions = sessionsForSets(sets);
  return {
    name,
    estimatedOneRepMaxKg: records.estimatedOneRepMax?.valueKg ?? null,
    heaviestWeightKg: records.heaviestWeight?.valueKg ?? null,
    bestSetVolumeKg: records.bestSetVolume?.valueKg ?? null,
    lastPerformedAt: sessions.at(-1)?.performedAt ?? null,
    recentVolumes: sessions.slice(-RECENT_SESSION_COUNT).map((session) => ({
      performedAt: session.performedAt,
      volumeKg: session.volumeKg,
    })),
  };
}

export function exerciseDetail(
  sets: readonly LoggedExerciseSet[],
  exerciseName: string
): ExerciseDetail | null {
  const matching = sets.filter(
    (loggedSet) => loggedSet.exerciseName === exerciseName
  );
  if (matching.length === 0) {
    return null;
  }
  const working = matching.filter((loggedSet) =>
    isWorkingSet(loggedSet.setType)
  );

  const sessions = sessionsForSets(matching);
  return {
    name: exerciseName,
    ...recordsForSets(working),
    volumeSeries: sessions.map((session) => ({
      activityId: session.activityId,
      title: session.title,
      performedAt: session.performedAt,
      volumeKg: session.volumeKg,
      heaviestWeightKg: session.heaviestWeightKg,
      estimatedOneRepMaxKg: session.estimatedOneRepMaxKg,
    })),
    workouts: [...sessions].reverse().map((session) => ({
      id: session.activityId,
      title: session.title,
      performedAt: session.performedAt,
      volumeKg: session.volumeKg,
      setCount: session.setCount,
    })),
  };
}

function groupByExercise(
  sets: readonly LoggedExerciseSet[]
): Map<string, LoggedExerciseSet[]> {
  const groups = new Map<string, LoggedExerciseSet[]>();
  for (const loggedSet of sets) {
    if (!loggedSet.exerciseName) {
      continue;
    }
    const grouped = groups.get(loggedSet.exerciseName);
    if (grouped) {
      grouped.push(loggedSet);
    } else {
      groups.set(loggedSet.exerciseName, [loggedSet]);
    }
  }
  return groups;
}

/** One entry per workout, oldest first. */
export function sessionsForSets(
  sets: readonly LoggedExerciseSet[]
): SessionBucket[] {
  const sessions = new Map<string, SessionBucket>();

  for (const loggedSet of sets) {
    const performedAt = toIso(loggedSet.performedAt);
    if (!isWorkingSet(loggedSet.setType)) {
      if (!sessions.has(loggedSet.activityId)) {
        sessions.set(loggedSet.activityId, {
          activityId: loggedSet.activityId,
          title: loggedSet.activityTitle,
          performedAt,
          volumeKg: 0,
          heaviestWeightKg: null,
          estimatedOneRepMaxKg: null,
          setCount: 0,
        });
      }
      continue;
    }
    const metrics = metricsForSet(loggedSet);
    const existing = sessions.get(loggedSet.activityId);

    if (!existing) {
      sessions.set(loggedSet.activityId, {
        activityId: loggedSet.activityId,
        title: loggedSet.activityTitle,
        performedAt,
        volumeKg: metrics.volumeKg,
        heaviestWeightKg: metrics.heaviestWeightKg,
        estimatedOneRepMaxKg: metrics.estimatedOneRepMaxKg,
        setCount: 1,
      });
      continue;
    }

    existing.setCount += 1;
    existing.volumeKg += metrics.volumeKg;
    existing.heaviestWeightKg = higherKg(
      existing.heaviestWeightKg,
      metrics.heaviestWeightKg
    );
    existing.estimatedOneRepMaxKg = higherKg(
      existing.estimatedOneRepMaxKg,
      metrics.estimatedOneRepMaxKg
    );
    if (
      performedAt != null &&
      (existing.performedAt == null || performedAt < existing.performedAt)
    ) {
      existing.performedAt = performedAt;
    }
  }

  return [...sessions.values()].sort(compareSessions);
}

function metricsForSet(loggedSet: LoggedExerciseSet): {
  volumeKg: number;
  heaviestWeightKg: number | null;
  estimatedOneRepMaxKg: number | null;
} {
  const weight = parseWeightKg(loggedSet.weightKg);
  const reps = finiteReps(loggedSet.reps);
  const volume = setVolumeKg(loggedSet.weightKg, reps);
  const heaviestWeightKg = weight != null && weight > 0 ? weight : null;
  const oneRepMaxKg =
    heaviestWeightKg != null && reps != null && reps >= 1
      ? estimatedOneRepMaxKg(heaviestWeightKg, reps)
      : null;

  return {
    volumeKg: volume != null && volume > 0 ? volume : 0,
    heaviestWeightKg,
    estimatedOneRepMaxKg: oneRepMaxKg,
  };
}

function higherKg(current: number | null, next: number | null): number | null {
  if (next == null) {
    return current;
  }
  if (current == null || next > current) {
    return next;
  }
  return current;
}

function preferRecord(
  current: ExerciseRecordHit | null,
  candidate: ExerciseRecordHit
): ExerciseRecordHit {
  if (!current || candidate.valueKg > current.valueKg + RECORD_TIE_KG) {
    return candidate;
  }
  if (current.valueKg > candidate.valueKg + RECORD_TIE_KG) {
    return current;
  }
  if (
    candidate.performedAt != null &&
    candidate.performedAt > (current.performedAt ?? "")
  ) {
    return candidate;
  }
  return current;
}

function compareSessions(left: SessionBucket, right: SessionBucket): number {
  const byDate = compareIso(left.performedAt, right.performedAt);
  if (byDate !== 0) {
    return byDate;
  }
  return left.activityId < right.activityId
    ? -1
    : left.activityId > right.activityId
      ? 1
      : 0;
}

function compareIso(left: string | null, right: string | null): number {
  if (left === right) {
    return 0;
  }
  if (left == null) {
    return -1;
  }
  if (right == null) {
    return 1;
  }
  return left < right ? -1 : 1;
}

function parseWeightKg(
  weightKg: number | string | null | undefined
): number | null {
  if (weightKg == null || weightKg === "") {
    return null;
  }
  const weight =
    typeof weightKg === "string" ? Number.parseFloat(weightKg) : weightKg;
  return Number.isFinite(weight) ? weight : null;
}

function finiteReps(reps: number | null | undefined): number | null {
  if (reps == null || !Number.isFinite(reps)) {
    return null;
  }
  return reps;
}

function toIso(value: Date | string | null | undefined): string | null {
  if (value == null || value === "") {
    return null;
  }
  const date = value instanceof Date ? value : new Date(value);
  if (Number.isNaN(date.getTime())) {
    return null;
  }
  return date.toISOString();
}
