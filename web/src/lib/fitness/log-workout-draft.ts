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
import type { ActivitySetType } from "@/lib/fitness/set-kind";
import {
  CARDIO_SPORTS,
  formatDurationInput,
  inSetLists,
  parseDurationInput,
  type CardioSport,
  type WorkoutVisibility,
} from "@/lib/fitness/workout-fields";
import type { WeightUnit } from "@/lib/fitness/weight";

export type SetDraft = {
  key: string;
  setType: ActivitySetType | null;
  weight: string;
  reps: string;
  duration: string;
  distance: string;
  originalWeight: string | null;
  originalWeightKg: string | null;
  originalDistance: string | null;
  originalDistanceM: number | null;
};

export type ExerciseDraft = {
  key: string;
  exerciseId: string;
  name: string;
  trackingType: ExerciseTrackingType;
  sets: SetDraft[];
};

export type LogDraft = {
  kind: "strength" | "cardio";
  sport: CardioSport;
  title: string;
  date: string;
  startTime: string;
  durationMin: string;
  cardioTime: string;
  distance: string;
  avgHr: string;
  notes: string;
  visibility: WorkoutVisibility;
  exercises: ExerciseDraft[];
  originalDurationSec: number | null;
  originalDurationDisplay: string | null;
  originalCardioDisplay: string | null;
  originalDistance: string | null;
  originalDistanceM: number | null;
  originalDate: string | null;
  originalTime: string | null;
  originalZone: string | null;
  originalStartUtc: string | null;
  /** An older manual workout that was saved with no sets. */
  allowEmptySets: boolean;
  /** An older manual workout that was saved with no duration. */
  allowEmptyDuration: boolean;
};

export function emptySet(previous?: SetDraft): SetDraft {
  return {
    key: newKey(),
    setType: null,
    weight: previous?.weight ?? "",
    reps: previous?.reps ?? "",
    duration: previous?.duration ?? "",
    distance: previous?.distance ?? "",
    originalWeight: previous?.originalWeight ?? null,
    originalWeightKg: previous?.originalWeightKg ?? null,
    originalDistance: previous?.originalDistance ?? null,
    originalDistanceM: previous?.originalDistanceM ?? null,
  };
}

export function emptyExercise(input: {
  exerciseId: string;
  name: string;
  trackingType: ExerciseTrackingType;
}): ExerciseDraft {
  const first = emptySet();
  return {
    key: newKey(),
    exerciseId: input.exerciseId,
    name: input.name,
    trackingType: input.trackingType,
    sets: [first],
  };
}

export function freshDraft(now: { date: string; time: string }): LogDraft {
  return {
    kind: "strength",
    sport: "run",
    title: "",
    date: now.date,
    startTime: now.time,
    durationMin: "",
    cardioTime: "",
    distance: "",
    avgHr: "",
    notes: "",
    visibility: "followers",
    exercises: [],
    originalDurationSec: null,
    originalDurationDisplay: null,
    originalCardioDisplay: null,
    originalDistance: null,
    originalDistanceM: null,
    originalDate: null,
    originalTime: null,
    originalZone: null,
    originalStartUtc: null,
    allowEmptySets: false,
    allowEmptyDuration: false,
  };
}

export type StoredSet = {
  exerciseId: string | null;
  exerciseName: string;
  setType: string | null;
  reps: number | null;
  weightKg: string | number | null;
  durationSec: number | null;
  distanceM: number | null;
  trackingType: ExerciseTrackingType | null;
};

export function draftFromWorkout(
  workout: {
    sport: string;
    title: string | null;
    notes: string | null;
    durationSec: number | null;
    distanceM: number | null;
    avgHr: number | null;
    visibility: string;
    startTimeUtc: string | null;
    sets: StoredSet[];
  },
  units: { weight: WeightUnit; distance: DistanceUnit },
  when: { date: string; time: string },
  timeZone: string
): LogDraft {
  const kind = workout.sport === "strength" ? "strength" : "cardio";
  const sport = (CARDIO_SPORTS as readonly string[]).includes(workout.sport)
    ? (workout.sport as CardioSport)
    : "run";
  const durationSec = workout.durationSec;
  const strengthDisplay =
    durationSec == null ? "" : String(Math.round(durationSec / 60));
  const cardioDisplay =
    durationSec == null ? "" : formatDurationInput(durationSec);
  const distanceDisplay =
    workout.distanceM == null
      ? ""
      : displayDistanceFromMeters(workout.distanceM, units.distance);
  return {
    kind,
    sport,
    title: workout.title?.trim() || defaultTitle(workout.sport),
    date: when.date,
    startTime: when.time,
    durationMin: kind === "strength" ? strengthDisplay : "",
    cardioTime: kind === "cardio" ? cardioDisplay : "",
    distance: kind === "cardio" ? distanceDisplay : "",
    avgHr: workout.avgHr == null ? "" : String(workout.avgHr),
    notes: workout.notes ?? "",
    visibility:
      workout.visibility === "public" || workout.visibility === "private"
        ? workout.visibility
        : "followers",
    exercises: kind === "strength" ? groupSets(workout.sets, units) : [],
    originalDurationSec: durationSec,
    originalDurationDisplay: kind === "strength" ? strengthDisplay : null,
    originalCardioDisplay: kind === "cardio" ? cardioDisplay : null,
    originalDistance: kind === "cardio" ? distanceDisplay : null,
    originalDistanceM: workout.distanceM,
    originalDate: workout.startTimeUtc ? when.date : null,
    originalTime: workout.startTimeUtc ? when.time : null,
    originalZone: workout.startTimeUtc ? timeZone : null,
    originalStartUtc: workout.startTimeUtc,
    allowEmptySets: kind === "strength" && workout.sets.length === 0,
    allowEmptyDuration: durationSec == null,
  };
}

function defaultTitle(sport: string): string {
  if (sport === "strength") {
    return "Strength workout";
  }
  if ((CARDIO_SPORTS as readonly string[]).includes(sport)) {
    const labels: Record<string, string> = {
      run: "Run",
      ride: "Ride",
      walk: "Walk",
      hike: "Hike",
      other: "Workout",
    };
    return labels[sport] ?? "Workout";
  }
  return "Workout";
}

export function buildLogRequest(
  draft: LogDraft,
  units: { weight: WeightUnit; distance: DistanceUnit },
  timeZone: string,
  clientId: string
): { body: Record<string, unknown> } | { fields: Record<string, string> } {
  const fields: Record<string, string> = {};
  const durationSec =
    draft.kind === "strength"
      ? strengthSeconds(draft, fields)
      : cardioSeconds(draft, fields);
  const distanceM =
    draft.kind === "cardio"
      ? cardioDistance(draft, units.distance, fields)
      : null;
  const avgHr = draft.kind === "cardio" ? heartRate(draft, fields) : null;
  const exercises =
    draft.kind === "strength" ? strengthExercises(draft, units, fields) : [];
  if (!draft.title.trim()) {
    fields.title = "Name this workout.";
  }
  if (!draft.date) {
    fields.date = "Enter a date.";
  }
  if (!draft.startTime) {
    fields.startTime = "Enter a start time.";
  }
  if (
    draft.kind === "strength" &&
    exercises.length === 0 &&
    !draft.allowEmptySets &&
    !fields.exercises
  ) {
    fields.exercises = "Add at least one exercise.";
  }
  if (
    Object.keys(fields).length > 0 ||
    (durationSec == null && !draft.allowEmptyDuration)
  ) {
    return { fields };
  }
  return {
    body: {
      id: clientId,
      kind: draft.kind,
      sport: draft.kind === "strength" ? "strength" : draft.sport,
      title: draft.title.trim(),
      notes: draft.notes.trim() || null,
      date: draft.date,
      startTime: draft.startTime,
      timeZone,
      preservedStart: preservedStart(draft, timeZone),
      visibility: draft.visibility,
      durationSec,
      distanceM,
      avgHr,
      exercises,
    },
  };
}

function strengthSeconds(
  draft: LogDraft,
  fields: Record<string, string>
): number | null {
  const trimmed = draft.durationMin.trim();
  if (
    draft.originalDurationSec != null &&
    draft.originalDurationDisplay != null &&
    trimmed === draft.originalDurationDisplay
  ) {
    return draft.originalDurationSec;
  }
  if (!trimmed && draft.allowEmptyDuration) {
    return null;
  }
  if (!/^\d+$/.test(trimmed) || Number(trimmed) < 1) {
    fields.durationMin = "Enter the duration in minutes.";
    return null;
  }
  return Number(trimmed) * 60;
}

function cardioSeconds(
  draft: LogDraft,
  fields: Record<string, string>
): number | null {
  const trimmed = draft.cardioTime.trim();
  if (
    draft.originalDurationSec != null &&
    draft.originalCardioDisplay != null &&
    trimmed === draft.originalCardioDisplay
  ) {
    return draft.originalDurationSec;
  }
  if (!trimmed && draft.allowEmptyDuration) {
    return null;
  }
  const parsed = parseDurationInput(trimmed);
  if (!parsed.ok || parsed.seconds == null || parsed.seconds < 1) {
    fields.cardioTime = "Enter a time as mm:ss or h:mm:ss.";
    return null;
  }
  return parsed.seconds;
}

function cardioDistance(
  draft: LogDraft,
  unit: DistanceUnit,
  fields: Record<string, string>
): number | null {
  if (!draft.distance.trim()) {
    return null;
  }
  const meters = canonicalDistanceM({
    display: draft.distance,
    originalDisplay: draft.originalDistance,
    originalMeters: draft.originalDistanceM,
    unit,
  });
  if (meters == null) {
    fields.distance = `${plainNumberMessage("a distance", "1500 or 5.2")}.`;
    return null;
  }
  return meters;
}

function heartRate(
  draft: LogDraft,
  fields: Record<string, string>
): number | null {
  const trimmed = draft.avgHr.trim();
  if (!trimmed) {
    return null;
  }
  if (!/^\d+$/.test(trimmed)) {
    fields.avgHr = "Enter a heart rate.";
    return null;
  }
  return Number(trimmed);
}

function strengthExercises(
  draft: LogDraft,
  units: { weight: WeightUnit; distance: DistanceUnit },
  fields: Record<string, string>
) {
  return draft.exercises.map((exercise, index) => ({
    exerciseId: exercise.exerciseId,
    sets: exercise.sets.map((set, setIndex) => {
      const prefix = `exercises.${index}.sets.${setIndex}`;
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
        ? setDistanceM(exercise.trackingType, set, units.distance)
        : null;
      if (set.distance.trim() && distanceM == null) {
        fields[`${prefix}.distance`] =
          `${plainNumberMessage("a distance", "1500 or 5.2")}.`;
      }
      const reps = set.reps.trim();
      if (reps && !/^\d+$/.test(reps)) {
        fields[`${prefix}.reps`] = "Enter reps.";
      }
      return {
        setType: set.setType === "normal" ? null : set.setType,
        reps: reps && /^\d+$/.test(reps) ? Number(reps) : null,
        weightKg,
        durationSec: duration.ok ? duration.seconds : null,
        distanceM,
      };
    }),
  }));
}

function groupSets(
  sets: StoredSet[],
  units: { weight: WeightUnit; distance: DistanceUnit }
): ExerciseDraft[] {
  const groups: ExerciseDraft[] = [];
  for (const set of sets) {
    const trackingType = set.trackingType ?? "weight_reps";
    const previous = groups.at(-1);
    const draft = setDraft(set, units);
    if (
      previous &&
      previous.exerciseId === (set.exerciseId ?? "") &&
      previous.name === set.exerciseName
    ) {
      previous.sets.push(draft);
      continue;
    }
    groups.push({
      key: newKey(),
      exerciseId: set.exerciseId ?? "",
      name: set.exerciseName,
      trackingType,
      sets: [draft],
    });
  }
  return groups.flatMap(inParts);
}

/** As a live workout does: past the limit it goes on in a second exercise. */
const inParts = (exercise: ExerciseDraft): ExerciseDraft[] =>
  inSetLists(exercise.sets).map((sets, part) => ({
    ...exercise,
    key: part === 0 ? exercise.key : newKey(),
    sets,
  }));

/** Adds sets after those of the same exercise, or at the end. */
export function withSets(
  draft: LogDraft,
  added: ReadonlyArray<{
    exerciseId: string;
    name: string;
    trackingType: ExerciseTrackingType;
    sets: ReadonlyArray<
      Omit<StoredSet, "exerciseId" | "exerciseName" | "trackingType">
    >;
  }>,
  units: { weight: WeightUnit; distance: DistanceUnit }
): LogDraft {
  const exercises = [...draft.exercises];
  for (const { sets, ...exercise } of added) {
    const drafts = sets.map((set) =>
      setDraft(
        {
          ...set,
          exerciseId: exercise.exerciseId,
          exerciseName: exercise.name,
          trackingType: exercise.trackingType,
        },
        units
      )
    );
    const at = exercises
      .map(({ exerciseId }) => exerciseId)
      .lastIndexOf(exercise.exerciseId);
    const before =
      at === -1 ? { ...exercise, key: newKey(), sets: [] } : exercises[at]!;
    exercises.splice(
      at === -1 ? exercises.length : at,
      at === -1 ? 0 : 1,
      ...inParts({ ...before, sets: [...before.sets, ...drafts] })
    );
  }
  return { ...draft, exercises };
}

function setDraft(
  set: StoredSet,
  units: { weight: WeightUnit; distance: DistanceUnit }
): SetDraft {
  const weight =
    set.weightKg == null ? "" : displayWeightFromKg(set.weightKg, units.weight);
  const distance =
    set.distanceM == null
      ? ""
      : shownSetDistance(set.trackingType, set.distanceM, units.distance);
  const setType =
    set.setType === "warmup" ||
    set.setType === "dropset" ||
    set.setType === "failure" ||
    set.setType === "normal"
      ? set.setType
      : null;
  return {
    key: newKey(),
    setType,
    weight,
    reps: set.reps == null ? "" : String(set.reps),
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

function preservedStart(draft: LogDraft, timeZone: string): string | null {
  if (
    !draft.originalStartUtc ||
    draft.originalDate == null ||
    draft.originalTime == null ||
    draft.originalZone == null
  ) {
    return null;
  }
  if (
    draft.date === draft.originalDate &&
    draft.startTime === draft.originalTime &&
    timeZone === draft.originalZone
  ) {
    return draft.originalStartUtc;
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

function newKey(): string {
  return crypto.randomUUID();
}
