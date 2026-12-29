import {
  isExerciseTrackingType,
  normaliseExerciseName,
  type ExerciseEquipment,
  type ExerciseMuscle,
  type ExerciseTrackingType,
} from "@/lib/fitness/exercise-vocabulary";
import {
  trackedFields,
  type TrackedFields,
} from "@/lib/fitness/workout-fields";

/**
 * Hevy's custom-exercise equipment list has no cable. Cable is sent as other.
 * Confirmed against the public exercise template schema (2026): exercise_type
 * matches Kamille's tracking types, and set type is warmup, normal, failure,
 * or dropset. RPE is a fixed set of numbers, so a set without one omits it.
 */

const HEVY_EQUIPMENT = new Set([
  "none",
  "barbell",
  "dumbbell",
  "kettlebell",
  "machine",
  "plate",
  "resistance_band",
  "suspension",
  "other",
]);

const HEVY_SET_TYPES = ["warmup", "normal", "dropset", "failure"] as const;
export type HevySetType = (typeof HEVY_SET_TYPES)[number];

export const CARDIO_HEVY_TITLES = {
  run: "Running",
  ride: "Cycling",
  walk: "Walking",
  hike: "Hiking",
} as const;

export type CardioExportSport = keyof typeof CARDIO_HEVY_TITLES;

/**
 * How long a claim may sit before another sender may take it. A sender
 * renews it right before each POST and PUT, and those requests time out
 * well inside it, so a request is never still open when another sender
 * takes over.
 */
export const HEVY_EXPORT_CLAIM_MS = 2 * 60 * 1000;

/** One POST or PUT, sent once. Well under the claim. */
export const HEVY_WRITE_TIMEOUT_MS = 20_000;

/** 4xx other than 429. One refusal is not always the last word. */
export const HEVY_PERMANENT_ATTEMPTS = 3;

/** Gaps after each failed try. Later tries wait 6 hours. */
const HEVY_BACKOFF_MS = [30_000, 120_000, 600_000, 1_800_000, 3_600_000];
const HEVY_LONG_BACKOFF_MS = 6 * 60 * 60 * 1000;

/**
 * Timeouts, 429, and 5xx. Five short gaps, then 6 hours, so the tries
 * cover about 3 days and an outage heals by itself.
 */
export const HEVY_TRANSIENT_ATTEMPTS = 17;

/** After this many failed tries the page says Kamille keeps trying. */
export const HEVY_KEEP_TRYING_AFTER = 3;

/** Hevy stores whole seconds. Times this close are the same workout. */
export const HEVY_TIME_TOLERANCE_MS = 2_000;

/**
 * A copy we posted is created after the attempt. This margin covers
 * clock differences between Kamille and Hevy.
 */
export const HEVY_CREATED_MARGIN_MS = 10 * 60 * 1000;

/** Pages of 10. Past this, not finding the copy proves nothing. */
export const HEVY_LOOKUP_PAGE_CAP = 20;

export type HevyOutgoingSet = {
  type: HevySetType;
  weight_kg: number | null;
  reps: number | null;
  distance_meters: number | null;
  duration_seconds: number | null;
  custom_metric: null;
};

export type HevyOutgoingExercise = {
  exercise_template_id: string;
  superset_id: null;
  notes: string | null;
  sets: HevyOutgoingSet[];
};

export type HevyWorkoutRequest = {
  workout: {
    title: string;
    description: string | null;
    start_time: string;
    end_time: string;
    is_private: boolean;
    exercises: HevyOutgoingExercise[];
  };
};

export function hevySetType(value: string | null | undefined): HevySetType {
  if (
    value === "warmup" ||
    value === "normal" ||
    value === "dropset" ||
    value === "failure"
  ) {
    return value;
  }
  return "normal";
}

export function hevyEquipment(
  value: ExerciseEquipment | string | null | undefined
): string {
  if (value === "cable") {
    return "other";
  }
  if (value && HEVY_EQUIPMENT.has(value)) {
    return value;
  }
  return "none";
}

export function hevyNumber(
  value: string | number | null | undefined
): number | null {
  if (value == null || value === "") {
    return null;
  }
  const number = typeof value === "number" ? value : Number(value);
  return Number.isFinite(number) ? number : null;
}

export function hevyWorkoutIsPrivate(visibility: string): boolean {
  return visibility === "private";
}

/** Hevy keeps start and end on a whole second. */
export function wholeSecond(date: Date): Date {
  return new Date(Math.floor(date.getTime() / 1000) * 1000);
}

export function hevyWorkoutBody(input: {
  title: string | null;
  notes: string | null;
  start: Date;
  end: Date;
  visibility: string;
  exercises: HevyOutgoingExercise[];
}): HevyWorkoutRequest {
  const title = input.title?.trim() || "Workout";
  const notes = input.notes?.trim() || "";
  return {
    workout: {
      title: title.slice(0, 200),
      description: notes.length > 0 ? notes : null,
      start_time: wholeSecond(input.start).toISOString(),
      end_time: wholeSecond(input.end).toISOString(),
      is_private: hevyWorkoutIsPrivate(input.visibility),
      exercises: input.exercises,
    },
  };
}

export function customExerciseBody(input: {
  name: string;
  trackingType: ExerciseTrackingType;
  equipment: ExerciseEquipment | string | null;
  primaryMuscles: readonly ExerciseMuscle[];
  secondaryMuscles: readonly ExerciseMuscle[];
}): { exercise: Record<string, unknown> } {
  const muscle = input.primaryMuscles[0] ?? "other";
  const other = input.secondaryMuscles.filter((item) => item !== muscle);
  const title = input.name.trim().slice(0, 100) || "Exercise";
  return {
    exercise: {
      title,
      exercise_type: input.trackingType,
      equipment_category: hevyEquipment(input.equipment),
      muscle_group: muscle,
      ...(other.length > 0 ? { other_muscles: other } : {}),
    },
  };
}

function asRecord(value: unknown): Record<string, unknown> | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return null;
  }
  return value as Record<string, unknown>;
}

function idText(value: unknown): string | null {
  if (typeof value === "string" && value.trim().length > 0) {
    return value.trim();
  }
  if (typeof value === "number" && Number.isFinite(value)) {
    return String(value);
  }
  return null;
}

/**
 * Hevy's documented create response is `{ workout: [ { id } ] }`.
 * An object, a bare workout, or a top-level array are accepted too.
 * No id means the outcome is unknown.
 */
export function readHevyWorkoutId(body: unknown): string | null {
  const items: unknown[] = [];
  if (Array.isArray(body)) {
    items.push(...body);
  } else {
    const record = asRecord(body);
    if (!record) {
      return null;
    }
    if ("workout" in record) {
      const workout = record.workout;
      if (Array.isArray(workout)) {
        items.push(...workout);
      } else {
        items.push(workout);
      }
    } else {
      items.push(record);
    }
  }
  for (const item of items) {
    const id = idText(asRecord(item)?.id);
    if (id) {
      return id;
    }
  }
  return null;
}

/** `{ id }` as a number or a string. A missing id is an unknown outcome. */
export function readHevyTemplateId(body: unknown): string | null {
  const record = asRecord(body);
  if (!record) {
    return null;
  }
  return (
    idText(record.id) ??
    idText(asRecord(record.exercise)?.id) ??
    idText(asRecord(record.exercise_template)?.id)
  );
}

export type HevyListedWorkout = {
  id: string;
  title: string;
  start: Date;
  end: Date;
  /** When Hevy created it, if the reply says. */
  createdAt: Date | null;
};

function readListedWorkout(item: unknown): HevyListedWorkout | null {
  const row = asRecord(item);
  const id = idText(row?.id);
  if (!row || !id) {
    return null;
  }
  const start = new Date(String(row.start_time ?? ""));
  const end = new Date(String(row.end_time ?? ""));
  if (Number.isNaN(start.getTime()) || Number.isNaN(end.getTime())) {
    return null;
  }
  const created =
    typeof row.created_at === "string" ? new Date(row.created_at) : null;
  return {
    id,
    title: typeof row.title === "string" ? row.title : "",
    start,
    end,
    createdAt: created && !Number.isNaN(created.getTime()) ? created : null,
  };
}

export function readHevyWorkoutPage(body: unknown): {
  workouts: HevyListedWorkout[];
  pageCount: number | null;
} {
  const record = asRecord(body);
  const list = Array.isArray(body)
    ? body
    : Array.isArray(record?.workouts)
      ? record.workouts
      : Array.isArray(record?.data)
        ? record.data
        : [];
  const workouts = list.flatMap((item) => {
    const workout = readListedWorkout(item);
    return workout ? [workout] : [];
  });
  return { workouts, pageCount: pageCountOf(record) };
}

function pageCountOf(record: Record<string, unknown> | null): number | null {
  return record && typeof record.page_count === "number"
    ? record.page_count
    : null;
}

/**
 * `GET /v1/workouts/events`: `{ events: [{ type, workout }] }`, newest
 * first. A deleted event has only an id and cannot be matched by time.
 */
export function readHevyWorkoutEvents(body: unknown): {
  workouts: HevyListedWorkout[];
  pageCount: number | null;
  wellFormed: boolean;
} {
  const record = asRecord(body);
  const list = Array.isArray(record?.events)
    ? record.events
    : Array.isArray(record?.workout_events)
      ? record.workout_events
      : null;
  if (!list) {
    return { workouts: [], pageCount: null, wellFormed: false };
  }
  const workouts: HevyListedWorkout[] = [];
  for (const item of list) {
    const event = asRecord(item);
    if (!event || event.type === "deleted") {
      continue;
    }
    const workout = readListedWorkout(asRecord(event.workout) ?? event);
    if (workout) {
      workouts.push(workout);
    }
  }
  return { workouts, pageCount: pageCountOf(record), wellFormed: true };
}

export function hevyTimesClose(
  left: { start: Date; end: Date },
  right: { start: Date; end: Date }
): boolean {
  return (
    Math.abs(left.start.getTime() - right.start.getTime()) <=
      HEVY_TIME_TOLERANCE_MS &&
    Math.abs(left.end.getTime() - right.end.getTime()) <= HEVY_TIME_TOLERANCE_MS
  );
}

/**
 * The copy a POST may have created: start and end within 2 seconds, created
 * after the attempt when Hevy says when. A single time match is ours whatever
 * its title. The title only chooses among several. Ids already stored for
 * another workout are not candidates.
 */
export function findListedHevyWorkout(
  workouts: readonly HevyListedWorkout[],
  target: {
    start: Date;
    end: Date;
    title: string;
    attemptedAt?: Date | null;
    takenIds?: ReadonlySet<string>;
  }
): HevyListedWorkout | null {
  const earliest = target.attemptedAt
    ? target.attemptedAt.getTime() - HEVY_CREATED_MARGIN_MS
    : null;
  const seen = new Set<string>();
  const timed = workouts.filter((workout) => {
    if (seen.has(workout.id) || target.takenIds?.has(workout.id)) {
      return false;
    }
    seen.add(workout.id);
    if (
      earliest != null &&
      workout.createdAt &&
      workout.createdAt.getTime() < earliest
    ) {
      return false;
    }
    return hevyTimesClose(workout, target);
  });
  if (timed.length <= 1) {
    return timed[0] ?? null;
  }
  const title = target.title.trim();
  const titled = timed.filter((workout) => workout.title.trim() === title);
  const pool = titled.length > 0 ? titled : timed;
  return (
    [...pool].sort((left, right) =>
      left.id < right.id ? -1 : left.id > right.id ? 1 : 0
    )[0] ?? null
  );
}

export type TemplateCandidate = {
  externalId: string;
  name: string;
  trackingType: string;
  canonicalExerciseId: string | null;
};

function byExternalId(
  left: TemplateCandidate,
  right: TemplateCandidate
): number {
  if (left.externalId < right.externalId) {
    return -1;
  }
  if (left.externalId > right.externalId) {
    return 1;
  }
  return 0;
}

/** Exact name first. Otherwise the lowest template id, which does not change between runs. */
export function pickStableTemplate(
  rows: readonly TemplateCandidate[],
  name: string
): TemplateCandidate | null {
  if (rows.length === 0) {
    return null;
  }
  const key = normaliseExerciseName(name);
  const exact = rows.filter((row) => normaliseExerciseName(row.name) === key);
  const pool = exact.length > 0 ? exact : rows;
  return [...pool].sort(byExternalId)[0] ?? null;
}

/** The fields these sets really hold a value in. */
export function usedSetFields(
  sets: ReadonlyArray<{
    weightKg?: string | number | null;
    reps?: number | null;
    durationSec?: number | null;
    distanceM?: number | null;
  }>
): TrackedFields {
  return {
    weight: sets.some((set) => set.weightKg != null && set.weightKg !== ""),
    reps: sets.some((set) => set.reps != null),
    duration: sets.some((set) => set.durationSec != null),
    distance: sets.some((set) => set.distanceM != null),
  };
}

/**
 * A template fits when it can store every field these sets use. Hevy's
 * reps-only template holds a bodyweight set with reps and no weight.
 */
export function templateHoldsUsed(
  trackingType: string,
  used: TrackedFields
): boolean {
  if (!isExerciseTrackingType(trackingType)) {
    return false;
  }
  const held = trackedFields(trackingType);
  return (
    (!used.weight || held.weight) &&
    (!used.reps || held.reps) &&
    (!used.duration || held.duration) &&
    (!used.distance || held.distance)
  );
}

export type StrengthMatch =
  { kind: "template"; templateId: string } | { kind: "create" };

/**
 * Own Hevy id, then a live template linked to a shared exercise, then an
 * exact name, then a template Kamille already created. Never a fuzzy name.
 */
export function matchStrengthTemplate(input: {
  exercise: {
    id: string;
    source: string;
    externalId: string | null;
    name: string;
    trackingType: string;
    deleted: boolean;
  };
  templates: readonly TemplateCandidate[];
  rememberedTemplateId: string | null;
  used: TrackedFields;
}): StrengthMatch {
  const live = input.templates.filter(
    (row) =>
      row.externalId.length > 0 &&
      templateHoldsUsed(row.trackingType, input.used)
  );
  if (
    input.exercise.source === "hevy" &&
    !input.exercise.deleted &&
    input.exercise.externalId
  ) {
    return { kind: "template", templateId: input.exercise.externalId };
  }
  const linked = live.filter(
    (row) => row.canonicalExerciseId === input.exercise.id
  );
  const linkedPick = pickStableTemplate(linked, input.exercise.name);
  if (linkedPick) {
    return { kind: "template", templateId: linkedPick.externalId };
  }
  const named = live.filter(
    (row) =>
      normaliseExerciseName(row.name) ===
      normaliseExerciseName(input.exercise.name)
  );
  const namedPick = pickStableTemplate(named, input.exercise.name);
  if (namedPick) {
    return { kind: "template", templateId: namedPick.externalId };
  }
  if (input.rememberedTemplateId) {
    return { kind: "template", templateId: input.rememberedTemplateId };
  }
  return { kind: "create" };
}

export function matchCardioTemplate(input: {
  sport: CardioExportSport;
  hasDistance: boolean;
  templates: readonly TemplateCandidate[];
}): string | null {
  const title = CARDIO_HEVY_TITLES[input.sport];
  const key = normaliseExerciseName(title);
  const used: TrackedFields = {
    weight: false,
    reps: false,
    duration: true,
    distance: input.hasDistance,
  };
  const matches = input.templates.filter(
    (row) =>
      normaliseExerciseName(row.name) === key &&
      templateHoldsUsed(row.trackingType, used)
  );
  if (matches.length === 0) {
    return null;
  }
  const preferred = input.hasDistance ? "distance_duration" : "duration";
  const preferredRows = matches.filter((row) => row.trackingType === preferred);
  const pool = preferredRows.length > 0 ? preferredRows : matches;
  return [...pool].sort(byExternalId)[0]?.externalId ?? null;
}

/**
 * A workout Kamille sent is newest in Hevy's list. It is a stopping point
 * only after a finished import has walked past it: before that, older Hevy
 * workouts below it may never have been imported.
 */
export function hevyIncrementalShouldStop(input: {
  /** Something further down may never have been imported. */
  mayMissOlder: boolean;
  knownHevyActivity: boolean;
  kamilleExport: boolean;
  exportAlreadyPassed?: boolean;
}): boolean {
  if (input.mayMissOlder) {
    return false;
  }
  if (input.kamilleExport) {
    return input.exportAlreadyPassed === true;
  }
  return input.knownHevyActivity;
}

export function hevyBackoffMs(attempt: number): number {
  return HEVY_BACKOFF_MS[Math.max(1, attempt) - 1] ?? HEVY_LONG_BACKOFF_MS;
}

export type HevyHttpKind = "timeout" | "rate" | "permanent" | "transient";

/** Status only. The response body is never part of the result. */
export function classifyHevyFailure(error: unknown): {
  kind: HevyHttpKind;
  status: number | null;
} {
  const message = error instanceof Error ? error.message : "";
  if (
    (error instanceof Error && error.name === "AbortError") ||
    /timeout/i.test(message.split(" - ")[0] ?? "")
  ) {
    return { kind: "timeout", status: null };
  }
  const match = /^HTTP (\d{3})/.exec(message);
  const status = match ? Number(match[1]) : null;
  if (status === 429) {
    return { kind: "rate", status };
  }
  if (status != null && status >= 400 && status < 500) {
    return { kind: "permanent", status };
  }
  return { kind: "transient", status };
}

export function hevyFailureReason(input: {
  kind: HevyHttpKind;
  status: number | null;
  /** 403 from creating a custom exercise. A workout 403 is the API key. */
  exerciseLimit?: boolean;
}): string {
  if (input.exerciseLimit) {
    return "Hevy's custom exercise limit is reached.";
  }
  if (input.status === 401 || input.status === 403) {
    return "Hevy didn't accept the connection. Check the API key.";
  }
  if (input.kind === "permanent") {
    return "Hevy refused this workout.";
  }
  return "Hevy didn't answer.";
}

/** Reasons follow a headline such as "Not sent to Hevy", so they don't repeat it. */
export const CARDIO_MISSING_REASON =
  "Hevy has no matching exercise for this activity.";
