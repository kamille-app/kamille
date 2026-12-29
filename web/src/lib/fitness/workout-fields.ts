import type { ExerciseTrackingType } from "@/lib/fitness/exercise-vocabulary";
import {
  ACTIVITY_SET_TYPES,
  type ActivitySetType,
  isActivitySetType,
} from "@/lib/fitness/set-kind";

export const WORKOUT_LIMITS = {
  title: 200,
  notes: 4000,
  exercises: 40,
  setsPerExercise: 30,
  setsTotal: 200,
  reps: 1000,
  weightKg: 1000,
  setDurationSec: 24 * 60 * 60,
  setDistanceM: 200_000,
  durationSec: 48 * 60 * 60,
  distanceM: 500_000,
  heartRate: 250,
} as const;

/**
 * Neighbouring sets of one exercise, in lists that a save takes. A live
 * workout goes on in a second exercise past the limit, and finished it has
 * its sets in one row.
 */
export function inSetLists<T>(sets: readonly T[]): T[][] {
  const lists: T[][] = [];
  for (let at = 0; at < sets.length; at += WORKOUT_LIMITS.setsPerExercise) {
    lists.push(sets.slice(at, at + WORKOUT_LIMITS.setsPerExercise));
  }
  return lists;
}

/** Shown when a title or notes field is over the shared limit. */
export function activityTextLimitMessage(max: number): string {
  return `Use at most ${max} characters.`;
}

export const CARDIO_SPORTS = ["run", "ride", "walk", "hike", "other"] as const;
export type CardioSport = (typeof CARDIO_SPORTS)[number];

export const CARDIO_SPORT_LABELS: Record<CardioSport, string> = {
  run: "Run",
  ride: "Ride",
  walk: "Walk",
  hike: "Hike",
  other: "Other",
};

const VISIBILITIES = ["public", "followers", "private"] as const;
export type WorkoutVisibility = (typeof VISIBILITIES)[number];

export type TrackedFields = {
  weight: boolean;
  reps: boolean;
  duration: boolean;
  distance: boolean;
};

export function trackedFields(type: ExerciseTrackingType): TrackedFields {
  switch (type) {
    case "weight_reps":
    case "bodyweight_assisted_reps":
      return { weight: true, reps: true, duration: false, distance: false };
    case "reps_only":
    case "bodyweight_reps":
      return { weight: false, reps: true, duration: false, distance: false };
    case "duration":
      return { weight: false, reps: false, duration: true, distance: false };
    case "weight_duration":
      return { weight: true, reps: false, duration: true, distance: false };
    case "distance_duration":
      return { weight: false, reps: false, duration: true, distance: true };
    case "short_distance_weight":
      return { weight: true, reps: false, duration: false, distance: true };
  }
}

export function trackingColumnLabels(type: ExerciseTrackingType): string[] {
  const fields = trackedFields(type);
  const labels: string[] = [];
  if (fields.weight) {
    labels.push("weight");
  }
  if (fields.distance) {
    labels.push("distance");
  }
  if (fields.reps) {
    labels.push("reps");
  }
  if (fields.duration) {
    labels.push("time");
  }
  return labels;
}

/** mm:ss, or h:mm:ss when the duration is an hour or longer. */
export function formatDurationInput(totalSeconds: number): string {
  const seconds = Math.max(0, Math.floor(totalSeconds));
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const remain = seconds % 60;
  if (hours > 0) {
    return `${hours}:${String(minutes).padStart(2, "0")}:${String(remain).padStart(2, "0")}`;
  }
  return `${minutes}:${String(remain).padStart(2, "0")}`;
}

/** Parse mm:ss or h:mm:ss. Empty is null. Anything else is invalid. */
export function parseDurationInput(
  value: string
): { ok: true; seconds: number | null } | { ok: false } {
  const trimmed = value.trim();
  if (!trimmed) {
    return { ok: true, seconds: null };
  }
  const parts = trimmed.split(":");
  if (parts.some((part) => part.length === 0 || !/^\d+$/.test(part))) {
    return { ok: false };
  }
  const numbers = parts.map((part) => Number(part));
  if (parts.length === 2) {
    const [minutes, seconds] = numbers;
    if (
      minutes == null ||
      seconds == null ||
      seconds > 59 ||
      parts[1]?.length !== 2
    ) {
      return { ok: false };
    }
    return { ok: true, seconds: minutes * 60 + seconds };
  }
  if (parts.length === 3) {
    const [hours, minutes, seconds] = numbers;
    if (
      hours == null ||
      minutes == null ||
      seconds == null ||
      minutes > 59 ||
      seconds > 59 ||
      parts[1]?.length !== 2 ||
      parts[2]?.length !== 2
    ) {
      return { ok: false };
    }
    return { ok: true, seconds: hours * 3600 + minutes * 60 + seconds };
  }
  return { ok: false };
}

export type LoggedSetInput = {
  setType: ActivitySetType | null;
  reps: number | null;
  weightKg: string | null;
  durationSec: number | null;
  distanceM: number | null;
};

export type LoggedExerciseInput = {
  exerciseId: string;
  sets: LoggedSetInput[];
};

export type WorkoutLogInput = {
  id: string | null;
  kind: "strength" | "cardio";
  sport: CardioSport | "strength";
  title: string;
  notes: string | null;
  date: string;
  startTime: string;
  timeZone: string;
  visibility: WorkoutVisibility;
  durationSec: number | null;
  preservedStart: string | null;
  distanceM: number | null;
  avgHr: number | null;
  exercises: LoggedExerciseInput[];
};

export function readWorkoutLogBody(
  data: unknown,
  options: {
    requireId: boolean;
    allowEmptyStrength?: boolean;
    allowEmptyDuration?: boolean;
  }
): { value: WorkoutLogInput } | { fields: Record<string, string> } {
  const fields: Record<string, string> = {};
  if (!data || typeof data !== "object" || Array.isArray(data)) {
    return { fields: { form: "This workout could not be read." } };
  }
  const body = data as Record<string, unknown>;
  const kind =
    body.kind === "cardio"
      ? "cardio"
      : body.kind === "strength"
        ? "strength"
        : null;
  if (!kind) {
    fields.kind = "Choose strength or cardio.";
  }
  const title = typeof body.title === "string" ? body.title.trim() : "";
  if (!title) {
    fields.title = "Name this workout.";
  } else if (title.length > WORKOUT_LIMITS.title) {
    fields.title = activityTextLimitMessage(WORKOUT_LIMITS.title);
  }
  let notes: string | null = null;
  if (body.notes != null && body.notes !== "") {
    if (typeof body.notes !== "string") {
      fields.notes = "Notes must be text.";
    } else if (body.notes.trim().length > WORKOUT_LIMITS.notes) {
      fields.notes = activityTextLimitMessage(WORKOUT_LIMITS.notes);
    } else {
      notes = body.notes.trim() || null;
    }
  }
  const date = typeof body.date === "string" ? body.date : "";
  const startTime = typeof body.startTime === "string" ? body.startTime : "";
  const timeZone = typeof body.timeZone === "string" ? body.timeZone : "";
  if (!/^\d{4}-\d{2}-\d{2}$/.test(date)) {
    fields.date = "Enter a date.";
  }
  if (!/^\d{2}:\d{2}$/.test(startTime)) {
    fields.startTime = "Enter a start time.";
  }
  if (!timeZone) {
    fields.startTime ??= "Enter a start time.";
  }
  const visibility =
    VISIBILITIES.find((item) => item === body.visibility) ?? "followers";
  const sport = readSport(kind, body.sport, fields);
  const durationSec = readDuration(
    body.durationSec,
    fields,
    options.allowEmptyDuration === true
  );
  const preservedStart =
    typeof body.preservedStart === "string" && body.preservedStart
      ? body.preservedStart
      : null;
  const distanceM =
    kind === "cardio"
      ? readOptionalInt(
          body.distanceM,
          WORKOUT_LIMITS.distanceM,
          "distance",
          fields
        )
      : null;
  const avgHr = kind === "cardio" ? readOptionalHr(body.avgHr, fields) : null;
  const exercises =
    kind === "strength"
      ? readExercises(
          body.exercises,
          fields,
          options.allowEmptyStrength === true
        )
      : [];
  if (
    kind === "cardio" &&
    Array.isArray(body.exercises) &&
    body.exercises.length > 0
  ) {
    fields.exercises = "A cardio workout doesn't include exercises.";
  }
  let id: string | null = null;
  if (options.requireId) {
    id = typeof body.id === "string" ? body.id : "";
    if (!id) {
      fields.id = "This workout is missing its id.";
    }
  }
  if (Object.keys(fields).length > 0 || !kind || sport == null) {
    return { fields };
  }
  return {
    value: {
      id,
      kind,
      sport,
      title,
      notes,
      date,
      startTime,
      timeZone,
      preservedStart,
      visibility,
      durationSec,
      distanceM,
      avgHr,
      exercises,
    },
  };
}

function readSport(
  kind: "strength" | "cardio" | null,
  value: unknown,
  fields: Record<string, string>
): WorkoutLogInput["sport"] | null {
  if (kind === "strength") {
    return "strength";
  }
  if (kind !== "cardio") {
    return null;
  }
  if (
    typeof value === "string" &&
    (CARDIO_SPORTS as readonly string[]).includes(value)
  ) {
    return value as CardioSport;
  }
  fields.sport = "Choose a type.";
  return null;
}

function readDuration(
  value: unknown,
  fields: Record<string, string>,
  allowEmpty: boolean
): number | null {
  if (value == null || value === "") {
    if (allowEmpty) {
      return null;
    }
    fields.durationSec = "Enter a duration.";
    return null;
  }
  if (typeof value !== "number" || !Number.isInteger(value) || value < 1) {
    fields.durationSec = "Enter a duration.";
    return null;
  }
  if (value > WORKOUT_LIMITS.durationSec) {
    fields.durationSec = "That duration is too long.";
    return null;
  }
  return value;
}

function readOptionalInt(
  value: unknown,
  max: number,
  key: string,
  fields: Record<string, string>
): number | null {
  if (value == null || value === "") {
    return null;
  }
  if (
    typeof value !== "number" ||
    !Number.isInteger(value) ||
    value < 0 ||
    value > max
  ) {
    fields[key] = "Enter a valid distance.";
    return null;
  }
  return value;
}

function readOptionalHr(
  value: unknown,
  fields: Record<string, string>
): number | null {
  if (value == null || value === "") {
    return null;
  }
  if (
    typeof value !== "number" ||
    !Number.isInteger(value) ||
    value < 1 ||
    value > WORKOUT_LIMITS.heartRate
  ) {
    fields.avgHr = `Heart rate must be between 1 and ${WORKOUT_LIMITS.heartRate}.`;
    return null;
  }
  return value;
}

function readExercises(
  value: unknown,
  fields: Record<string, string>,
  allowEmpty: boolean
): LoggedExerciseInput[] {
  if (!Array.isArray(value) || value.length === 0) {
    if (!allowEmpty) {
      fields.exercises = "Add at least one exercise.";
    }
    return [];
  }
  if (value.length > WORKOUT_LIMITS.exercises) {
    fields.exercises = `Use at most ${WORKOUT_LIMITS.exercises} exercises.`;
    return [];
  }
  let totalSets = 0;
  let valued = false;
  const exercises: LoggedExerciseInput[] = [];
  for (let index = 0; index < value.length; index += 1) {
    const entry = value[index];
    const prefix = `exercises.${index}`;
    if (!entry || typeof entry !== "object") {
      fields[`${prefix}.exerciseId`] = "Choose an exercise.";
      continue;
    }
    const record = entry as Record<string, unknown>;
    const exerciseId =
      typeof record.exerciseId === "string" ? record.exerciseId : "";
    if (!exerciseId) {
      fields[`${prefix}.exerciseId`] = "Choose an exercise.";
    }
    const rawSets = Array.isArray(record.sets) ? record.sets : [];
    if (rawSets.length === 0) {
      fields[`${prefix}.sets`] = "Add at least one set.";
    } else if (rawSets.length > WORKOUT_LIMITS.setsPerExercise) {
      fields[`${prefix}.sets`] =
        `Use at most ${WORKOUT_LIMITS.setsPerExercise} sets.`;
    }
    totalSets += rawSets.length;
    const sets: LoggedSetInput[] = [];
    for (let setIndex = 0; setIndex < rawSets.length; setIndex += 1) {
      const set = readSet(
        rawSets[setIndex],
        `${prefix}.sets.${setIndex}`,
        fields
      );
      if (!set) {
        continue;
      }
      if (
        set.weightKg != null ||
        set.reps != null ||
        set.durationSec != null ||
        set.distanceM != null
      ) {
        valued = true;
      }
      sets.push(set);
    }
    exercises.push({ exerciseId, sets });
  }
  if (totalSets > WORKOUT_LIMITS.setsTotal) {
    fields.exercises = `Use at most ${WORKOUT_LIMITS.setsTotal} sets.`;
  }
  if (!valued && !fields.exercises) {
    fields.exercises =
      "Add at least one set with a weight, reps, time, or distance.";
  }
  return exercises;
}

function readSet(
  value: unknown,
  prefix: string,
  fields: Record<string, string>
): LoggedSetInput | null {
  if (!value || typeof value !== "object") {
    fields[prefix] = "This set could not be read.";
    return null;
  }
  const record = value as Record<string, unknown>;
  let setType: ActivitySetType | null = null;
  if (record.setType != null && record.setType !== "") {
    if (
      typeof record.setType !== "string" ||
      !isActivitySetType(record.setType)
    ) {
      fields[`${prefix}.setType`] =
        `Set type must be ${ACTIVITY_SET_TYPES.join(", ")}.`;
    } else {
      setType = record.setType === "normal" ? null : record.setType;
    }
  }
  const weightKg = readWeight(record.weightKg, `${prefix}.weight`, fields);
  const reps = readBoundedInt(
    record.reps,
    WORKOUT_LIMITS.reps,
    `${prefix}.reps`,
    "reps",
    fields
  );
  const durationSec = readBoundedInt(
    record.durationSec,
    WORKOUT_LIMITS.setDurationSec,
    `${prefix}.duration`,
    "time",
    fields
  );
  const distanceM = readBoundedInt(
    record.distanceM,
    WORKOUT_LIMITS.setDistanceM,
    `${prefix}.distance`,
    "distance",
    fields
  );
  return { setType, reps, weightKg, durationSec, distanceM };
}

function readWeight(
  value: unknown,
  key: string,
  fields: Record<string, string>
): string | null {
  if (value == null || value === "") {
    return null;
  }
  const text =
    typeof value === "number"
      ? String(value)
      : typeof value === "string"
        ? value.trim()
        : "";
  if (!text || !/^\d+(\.\d+)?$/.test(text)) {
    fields[key] = "Enter a weight.";
    return null;
  }
  const kg = Number(text);
  if (!Number.isFinite(kg) || kg > WORKOUT_LIMITS.weightKg) {
    fields[key] = "That weight is too heavy.";
    return null;
  }
  return kg.toFixed(2);
}

function readBoundedInt(
  value: unknown,
  max: number,
  key: string,
  label: string,
  fields: Record<string, string>
): number | null {
  if (value == null || value === "") {
    return null;
  }
  if (
    typeof value !== "number" ||
    !Number.isInteger(value) ||
    value < 0 ||
    value > max
  ) {
    fields[key] = `Enter a valid ${label}.`;
    return null;
  }
  return value;
}
