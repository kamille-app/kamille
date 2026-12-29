import {
  ACTIVITY_SET_TYPES,
  type ActivitySetType,
  isActivitySetType,
} from "@/lib/fitness/set-kind";
import { WORKOUT_LIMITS } from "@/lib/fitness/workout-fields";
import { safeParse, uuid } from "@/lib/validation";

export const ROUTINE_LIMITS = {
  name: WORKOUT_LIMITS.title,
  notes: WORKOUT_LIMITS.notes,
  exercises: WORKOUT_LIMITS.exercises,
  setsPerExercise: WORKOUT_LIMITS.setsPerExercise,
  setsTotal: WORKOUT_LIMITS.setsTotal,
  reps: WORKOUT_LIMITS.reps,
  weightKg: WORKOUT_LIMITS.weightKg,
  setDurationSec: WORKOUT_LIMITS.setDurationSec,
  setDistanceM: WORKOUT_LIMITS.setDistanceM,
  restSeconds: WORKOUT_LIMITS.setDurationSec,
  supersetId: 999,
} as const;

export type RoutineSetInput = {
  setType: ActivitySetType | null;
  reps: number | null;
  repRangeStart: number | null;
  repRangeEnd: number | null;
  weightKg: string | null;
  durationSec: number | null;
  distanceM: number | null;
};

export type RoutineExerciseInput = {
  exerciseId: string;
  restSeconds: number | null;
  notes: string | null;
  supersetId: number | null;
  sets: RoutineSetInput[];
};

export type RoutineWriteInput = {
  id?: string;
  name: string;
  notes: string | null;
  exercises: RoutineExerciseInput[];
};

export function readNewRoutineId(
  data: unknown
): { value: string } | { fields: Record<string, string> } {
  const record =
    data && typeof data === "object" ? (data as Record<string, unknown>) : {};
  const fields: Record<string, string> = {};
  const id = readId(record.id, fields);
  if (!id) {
    fields.id ??= "This routine is missing its id.";
  }
  if (Object.keys(fields).length > 0 || !id) {
    return { fields };
  }
  return { value: id };
}

export function readRoutineWrite(
  data: unknown,
  requireId: boolean
): { value: RoutineWriteInput } | { fields: Record<string, string> } {
  if (!data || typeof data !== "object") {
    return { fields: { name: "Enter a name." } };
  }
  const record = data as Record<string, unknown>;
  const fields: Record<string, string> = {};
  const id = requireId ? readId(record.id, fields) : undefined;
  if (requireId && !id) {
    fields.id ??= "This routine is missing its id.";
  }
  const name = readName(record.name, fields);
  const notes = readNotes(record.notes, "notes", fields);
  const exercises = readExercises(record.exercises, fields);
  if (Object.keys(fields).length > 0 || !name || !exercises) {
    return { fields };
  }
  return {
    value: {
      id: id ?? undefined,
      name,
      notes,
      exercises,
    },
  };
}

function readId(value: unknown, fields: Record<string, string>): string | null {
  if (typeof value !== "string" || !safeParse(uuid, value).success) {
    fields.id = "This routine is missing its id.";
    return null;
  }
  return value;
}

function readName(
  value: unknown,
  fields: Record<string, string>
): string | null {
  if (typeof value !== "string") {
    fields.name = "Enter a name.";
    return null;
  }
  const name = value.trim();
  if (!name) {
    fields.name = "Enter a name.";
    return null;
  }
  if (name.length > ROUTINE_LIMITS.name) {
    fields.name = `Use at most ${ROUTINE_LIMITS.name} characters.`;
    return null;
  }
  return name;
}

function readNotes(
  value: unknown,
  key: string,
  fields: Record<string, string>
): string | null {
  if (value == null || value === "") {
    return null;
  }
  if (typeof value !== "string") {
    fields[key] = "Notes have to be text.";
    return null;
  }
  const notes = value.trim();
  if (!notes) {
    return null;
  }
  if (notes.length > ROUTINE_LIMITS.notes) {
    fields[key] = `Use at most ${ROUTINE_LIMITS.notes} characters.`;
    return null;
  }
  return notes;
}

function readExercises(
  value: unknown,
  fields: Record<string, string>
): RoutineExerciseInput[] | null {
  if (value == null) {
    return [];
  }
  if (!Array.isArray(value)) {
    fields.exercises = "Exercises could not be read.";
    return null;
  }
  if (value.length > ROUTINE_LIMITS.exercises) {
    fields.exercises = `Use at most ${ROUTINE_LIMITS.exercises} exercises.`;
    return null;
  }
  const exercises: RoutineExerciseInput[] = [];
  let totalSets = 0;
  for (let index = 0; index < value.length; index += 1) {
    const prefix = `exercises.${index}`;
    const exercise = readExercise(value[index], prefix, fields);
    if (!exercise) {
      continue;
    }
    totalSets += exercise.sets.length;
    exercises.push(exercise);
  }
  if (totalSets > ROUTINE_LIMITS.setsTotal) {
    fields.exercises = `Use at most ${ROUTINE_LIMITS.setsTotal} sets.`;
  }
  return exercises;
}

function readExercise(
  value: unknown,
  prefix: string,
  fields: Record<string, string>
): RoutineExerciseInput | null {
  if (!value || typeof value !== "object") {
    fields[prefix] = "This exercise could not be read.";
    return null;
  }
  const record = value as Record<string, unknown>;
  const exerciseId =
    typeof record.exerciseId === "string" ? record.exerciseId : "";
  if (!safeParse(uuid, exerciseId).success) {
    fields[`${prefix}.exerciseId`] = "Choose an exercise.";
  }
  const restSeconds = readBoundedInt(
    record.restSeconds,
    ROUTINE_LIMITS.restSeconds,
    `${prefix}.restSeconds`,
    "rest",
    fields
  );
  const notes = readNotes(record.notes, `${prefix}.notes`, fields);
  const supersetId = readSuperset(record.supersetId, prefix, fields);
  const sets = readSets(record.sets, prefix, fields);
  if (!safeParse(uuid, exerciseId).success || !sets) {
    return null;
  }
  return {
    exerciseId,
    restSeconds,
    notes,
    supersetId,
    sets,
  };
}

function readSuperset(
  value: unknown,
  prefix: string,
  fields: Record<string, string>
): number | null {
  if (value == null || value === "") {
    return null;
  }
  const parsed = readBoundedInt(
    value,
    ROUTINE_LIMITS.supersetId,
    `${prefix}.supersetId`,
    "superset",
    fields
  );
  return parsed;
}

function readSets(
  value: unknown,
  prefix: string,
  fields: Record<string, string>
): RoutineSetInput[] | null {
  if (value == null) {
    return [];
  }
  if (!Array.isArray(value)) {
    fields[`${prefix}.sets`] = "Sets could not be read.";
    return null;
  }
  if (value.length > ROUTINE_LIMITS.setsPerExercise) {
    fields[`${prefix}.sets`] =
      `Use at most ${ROUTINE_LIMITS.setsPerExercise} sets.`;
    return null;
  }
  const sets: RoutineSetInput[] = [];
  for (let index = 0; index < value.length; index += 1) {
    const set = readSet(value[index], `${prefix}.sets.${index}`, fields);
    if (set) {
      sets.push(set);
    }
  }
  return sets;
}

function readSet(
  value: unknown,
  prefix: string,
  fields: Record<string, string>
): RoutineSetInput | null {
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
  const reps = readBoundedInt(
    record.reps,
    ROUTINE_LIMITS.reps,
    `${prefix}.reps`,
    "reps",
    fields
  );
  const repRangeStart = readBoundedInt(
    record.repRangeStart,
    ROUTINE_LIMITS.reps,
    `${prefix}.repRangeStart`,
    "reps",
    fields
  );
  const repRangeEnd = readBoundedInt(
    record.repRangeEnd,
    ROUTINE_LIMITS.reps,
    `${prefix}.repRangeEnd`,
    "reps",
    fields
  );
  if (
    (repRangeStart == null) !== (repRangeEnd == null) ||
    (repRangeStart != null &&
      repRangeEnd != null &&
      repRangeStart > repRangeEnd)
  ) {
    fields[`${prefix}.reps`] = "Enter reps or a range like 8–12.";
  }
  const weightKg = readWeight(record.weightKg, `${prefix}.weight`, fields);
  const durationSec = readBoundedInt(
    record.durationSec,
    ROUTINE_LIMITS.setDurationSec,
    `${prefix}.duration`,
    "time",
    fields
  );
  const distanceM = readBoundedInt(
    record.distanceM,
    ROUTINE_LIMITS.setDistanceM,
    `${prefix}.distance`,
    "distance",
    fields
  );
  return {
    setType,
    reps,
    repRangeStart,
    repRangeEnd,
    weightKg,
    durationSec,
    distanceM,
  };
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
  if (!Number.isFinite(kg) || kg > ROUTINE_LIMITS.weightKg) {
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
  const number =
    typeof value === "number"
      ? value
      : typeof value === "string" && value.trim()
        ? Number(value)
        : Number.NaN;
  if (!Number.isInteger(number) || number < 0 || number > max) {
    fields[key] = `Enter a ${label} up to ${max}.`;
    return null;
  }
  return number;
}
