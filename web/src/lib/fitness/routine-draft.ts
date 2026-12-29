import { plainNumberMessage } from "@/lib/typed-number";
import type { DistanceUnit } from "@/lib/fitness/distance";
import {
  canonicalCarryDistanceM,
  canonicalDistanceM,
  canonicalWeightKg,
  displayCarryDistance,
  displayDistanceFromMeters,
  displayWeightFromKg,
} from "@/lib/fitness/display-units";
import type { ExerciseTrackingType } from "@/lib/fitness/exercise-vocabulary";
import { emptySet, type SetDraft } from "@/lib/fitness/log-workout-draft";
import type { RoutineWriteInput } from "@/lib/fitness/routine-body";
import type { ActivitySetType } from "@/lib/fitness/set-kind";
import {
  formatDurationInput,
  parseDurationInput,
} from "@/lib/fitness/workout-fields";
import type { WeightUnit } from "@/lib/fitness/weight";

export type RoutineExerciseDraft = {
  key: string;
  exerciseId: string;
  name: string;
  trackingType: ExerciseTrackingType;
  rest: string;
  notes: string;
  supersetId: number | null;
  sets: SetDraft[];
};

export type RoutineDraft = {
  name: string;
  notes: string;
  exercises: RoutineExerciseDraft[];
};

export type StoredRoutineSet = {
  setType: string | null;
  reps: number | null;
  repRangeStart: number | null;
  repRangeEnd: number | null;
  weightKg: string | number | null;
  durationSec: number | null;
  distanceM: number | null;
};

export type StoredRoutineExercise = {
  exerciseId: string | null;
  name: string;
  trackingType: ExerciseTrackingType | null;
  restSeconds: number | null;
  notes: string | null;
  supersetId: number | null;
  sets: StoredRoutineSet[];
};

export function emptyRoutineDraft(): RoutineDraft {
  return { name: "", notes: "", exercises: [] };
}

export function emptyRoutineExercise(input: {
  exerciseId: string;
  name: string;
  trackingType: ExerciseTrackingType;
}): RoutineExerciseDraft {
  return {
    key: crypto.randomUUID(),
    exerciseId: input.exerciseId,
    name: input.name,
    trackingType: input.trackingType,
    rest: "",
    notes: "",
    supersetId: null,
    sets: [emptySet()],
  };
}

export function draftFromRoutine(
  routine: {
    name: string | null;
    notes: string | null;
    exercises: StoredRoutineExercise[];
  },
  units: { weight: WeightUnit; distance: DistanceUnit }
): RoutineDraft {
  return {
    name: routine.name ?? "",
    notes: routine.notes ?? "",
    exercises: routine.exercises.map((exercise) => ({
      key: crypto.randomUUID(),
      exerciseId: exercise.exerciseId ?? "",
      name: exercise.name,
      trackingType: exercise.trackingType ?? "weight_reps",
      rest: exercise.restSeconds == null ? "" : String(exercise.restSeconds),
      notes: exercise.notes ?? "",
      supersetId: exercise.supersetId,
      sets:
        exercise.sets.length > 0
          ? exercise.sets.map((set) =>
              setDraft(set, exercise.trackingType, units)
            )
          : [emptySet()],
    })),
  };
}

export function buildRoutineRequest(
  draft: RoutineDraft,
  units: { weight: WeightUnit; distance: DistanceUnit },
  clientId?: string
): { body: RoutineWriteInput } | { fields: Record<string, string> } {
  const fields: Record<string, string> = {};
  const name = draft.name.trim();
  if (!name) {
    fields.name = "Enter a name.";
  }
  const exercises = draft.exercises.map((exercise, index) => {
    const prefix = `exercises.${index}`;
    if (!exercise.exerciseId) {
      fields[`${prefix}.exerciseId`] = "Choose an exercise.";
    }
    const rest = readRest(exercise.rest, prefix, fields);
    return {
      exerciseId: exercise.exerciseId,
      restSeconds: rest,
      notes: exercise.notes.trim() || null,
      supersetId: exercise.supersetId,
      sets: exercise.sets.map((set, setIndex) =>
        buildSet(
          set,
          exercise.trackingType,
          units,
          `${prefix}.sets.${setIndex}`,
          fields
        )
      ),
    };
  });
  if (Object.keys(fields).length > 0) {
    return { fields };
  }
  return {
    body: {
      id: clientId,
      name,
      notes: draft.notes.trim() || null,
      exercises,
    },
  };
}

function buildSet(
  set: SetDraft,
  trackingType: ExerciseTrackingType,
  units: { weight: WeightUnit; distance: DistanceUnit },
  prefix: string,
  fields: Record<string, string>
) {
  const duration = parseDurationInput(set.duration);
  if (!duration.ok) {
    fields[`${prefix}.duration`] = "Enter a time as mm:ss.";
  }
  const weightKg = set.weight.trim()
    ? canonicalWeightKg({
        display: set.weight,
        originalDisplay: set.originalWeight,
        originalKg: set.originalWeightKg,
        unit: units.weight,
      })
    : null;
  if (set.weight.trim() && weightKg == null) {
    fields[`${prefix}.weight`] =
      `${plainNumberMessage("a weight", "100 or 22.5")}.`;
  }
  const distanceM = set.distance.trim()
    ? setDistanceM(trackingType, set, units.distance)
    : null;
  if (set.distance.trim() && distanceM == null) {
    fields[`${prefix}.distance`] =
      `${plainNumberMessage("a distance", "1500 or 5.2")}.`;
  }
  const reps = parseRepTarget(set.reps);
  if (set.reps.trim() && !reps.ok) {
    fields[`${prefix}.reps`] = "Enter reps or a range like 8–12.";
  }
  const setType = set.setType === "normal" ? null : set.setType;
  return {
    setType,
    reps: reps.ok ? reps.reps : null,
    repRangeStart: reps.ok ? reps.repRangeStart : null,
    repRangeEnd: reps.ok ? reps.repRangeEnd : null,
    weightKg,
    durationSec: duration.ok ? duration.seconds : null,
    distanceM,
  };
}

export function parseRepTarget(value: string):
  | {
      ok: true;
      reps: number | null;
      repRangeStart: number | null;
      repRangeEnd: number | null;
    }
  | { ok: false } {
  const trimmed = value.trim();
  if (!trimmed) {
    return { ok: true, reps: null, repRangeStart: null, repRangeEnd: null };
  }
  if (/^\d+$/.test(trimmed)) {
    return {
      ok: true,
      reps: Number(trimmed),
      repRangeStart: null,
      repRangeEnd: null,
    };
  }
  const range = /^(\d+)(?:\s*[-–—]\s*|\s+)(\d+)$/.exec(trimmed);
  if (!range) {
    return { ok: false };
  }
  const start = Number(range[1]);
  const end = Number(range[2]);
  if (start > end) {
    return { ok: false };
  }
  return { ok: true, reps: null, repRangeStart: start, repRangeEnd: end };
}

function readRest(
  value: string,
  prefix: string,
  fields: Record<string, string>
): number | null {
  const trimmed = value.trim();
  if (!trimmed) {
    return null;
  }
  if (!/^\d+$/.test(trimmed)) {
    fields[`${prefix}.restSeconds`] = "Enter rest in seconds.";
    return null;
  }
  return Number(trimmed);
}

function setDraft(
  set: StoredRoutineSet,
  trackingType: ExerciseTrackingType | null,
  units: { weight: WeightUnit; distance: DistanceUnit }
): SetDraft {
  const weight =
    set.weightKg == null ? "" : displayWeightFromKg(set.weightKg, units.weight);
  const distance =
    set.distanceM == null
      ? ""
      : shownSetDistance(trackingType, set.distanceM, units.distance);
  const setType = knownSetType(set.setType);
  const reps =
    set.repRangeStart != null && set.repRangeEnd != null
      ? `${set.repRangeStart}–${set.repRangeEnd}`
      : set.reps == null
        ? ""
        : String(set.reps);
  return {
    key: crypto.randomUUID(),
    setType,
    weight,
    reps,
    duration:
      set.durationSec == null ? "" : formatDurationInput(set.durationSec),
    distance,
    originalWeight: weight || null,
    originalWeightKg:
      set.weightKg == null ? null : Number(set.weightKg).toFixed(2),
    originalDistance: distance || null,
    originalDistanceM: set.distanceM,
  };
}

function knownSetType(value: string | null): ActivitySetType | null {
  if (
    value === "warmup" ||
    value === "dropset" ||
    value === "failure" ||
    value === "normal"
  ) {
    return value;
  }
  return null;
}

function setDistanceM(
  trackingType: ExerciseTrackingType,
  set: SetDraft,
  unit: DistanceUnit
): number | null {
  const input = {
    display: set.distance,
    originalDisplay: set.originalDistance,
    originalMeters: set.originalDistanceM,
    unit,
  };
  if (trackingType === "short_distance_weight") {
    return canonicalCarryDistanceM(input);
  }
  return canonicalDistanceM(input);
}

function shownSetDistance(
  trackingType: ExerciseTrackingType | null,
  meters: number,
  unit: DistanceUnit
): string {
  if (trackingType === "short_distance_weight") {
    return displayCarryDistance(meters, unit);
  }
  return displayDistanceFromMeters(meters, unit);
}
