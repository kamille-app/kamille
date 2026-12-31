/**
 * Pure rules for a workout logged live in the gym. The database and the
 * page both call these so a tick, a reload, and a second device agree.
 */

import { plainNumberMessage, readTypedNumber } from "@/lib/typed-number";
import { estimatedOneRepMaxKg } from "@/lib/fitness/exercise-records";
import {
  EXERCISE_TRACKING_TYPES,
  type ExerciseTrackingType,
} from "@/lib/fitness/exercise-vocabulary";
import {
  ACTIVITY_SET_TYPES,
  isActivitySetType,
  isWorkingSet,
  type ActivitySetType,
} from "@/lib/fitness/set-kind";
import {
  displayCarryDistance,
  displayDistanceFromMeters,
  displayWeightFromKg,
  formatLoggedSetDistance,
  kgStringForEnteredWeight,
  metersForCarryDistance,
  metersForEnteredDistance,
} from "@/lib/fitness/display-units";
import type { DistanceUnit } from "@/lib/fitness/distance";
import {
  formatDurationInput,
  parseDurationInput,
  WORKOUT_LIMITS,
} from "@/lib/fitness/workout-fields";
import { kgToLbs, type WeightUnit } from "@/lib/fitness/weight";

export const DEFAULT_REST_SEC = 120;
export const MIN_REST_SEC = 15;
export const MAX_REST_SEC = 15 * 60;
export const REST_PRESETS_SEC = [60, 90, 120, 180, 300] as const;
const REST_LENGTH_MESSAGE = "Enter a rest from 0:15 to 15:00.";
/** A finish this long after the last tick asks where the session ended. */
export const STALE_FINISH_GAP_MS = 3 * 60 * 60 * 1000;
export const LIVE_BODY_LIMIT = 256_000;
const RECORD_TIE_KG = 0.000_001;
const KEY_LIMIT = 80;
const UUID_KEY = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;
const EXERCISE_ID =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;

function isExerciseId(value: string): boolean {
  return EXERCISE_ID.test(value);
}

export type LivePlan = {
  weightKg: string | null;
  reps: number | null;
  durationSec: number | null;
  distanceM: number | null;
};

export type LiveSet = {
  key: string;
  setType: ActivitySetType | null;
  weightKg: string | null;
  reps: number | null;
  durationSec: number | null;
  distanceM: number | null;
  completed: boolean;
  completedAt: string | null;
  plan: LivePlan;
};

export type LiveExercise = {
  key: string;
  exerciseId: string;
  name: string;
  trackingType: ExerciseTrackingType;
  restSeconds: number | null;
  sets: LiveSet[];
};

export type LiveRest = {
  endsAt: string;
  durationSec: number;
  /** Exercise that started this rest. Absent on documents saved before it. */
  exerciseKey?: string | null;
  /** When this rest started. Absent on older documents; -15s does not move it. */
  startedAt?: string | null;
};

export type LiveDocument = {
  exercises: LiveExercise[];
  rest: LiveRest | null;
  notice: string | null;
  /**
   * Rest for exercises that don't have their own, for this workout.
   * Absent on older documents: use the account preference, or 2:00.
   */
  defaultRestSec?: number | null;
};

export type LiveWorkoutView = {
  id: string;
  activityId: string;
  version: number;
  title: string;
  notes: string | null;
  startedAt: string;
  routineId: string | null;
  document: LiveDocument;
  previous: Record<string, PreviousSet[]>;
  bests: Record<string, ExerciseBest>;
};

export type PreviousSet = {
  setType: string | null;
  weightKg: string | null;
  reps: number | null;
  durationSec: number | null;
  distanceM: number | null;
};

export type LivePr = {
  setKey: string;
  kind: "estimatedOneRepMax" | "heaviestWeight";
  valueKg: number;
  previousKg: number;
};

const EMPTY_PLAN: LivePlan = {
  weightKg: null,
  reps: null,
  durationSec: null,
  distanceM: null,
};

export function emptyDocument(): LiveDocument {
  return { exercises: [], rest: null, notice: null };
}

export function emptyLiveSet(
  key: string,
  plan: LivePlan = EMPTY_PLAN
): LiveSet {
  return {
    key,
    setType: null,
    weightKg: null,
    reps: null,
    durationSec: null,
    distanceM: null,
    completed: false,
    completedAt: null,
    plan: { ...plan },
  };
}

export class LiveWorkoutError extends Error {
  readonly status: number;
  readonly code: string;
  readonly details: Record<string, unknown>;

  constructor(
    status: number,
    message: string,
    code = "invalid",
    details: Record<string, unknown> = {}
  ) {
    super(message);
    this.name = "LiveWorkoutError";
    this.status = status;
    this.code = code;
    this.details = details;
  }
}

export function readLiveDocument(data: unknown): LiveDocument {
  const document = readDocument(data, WORKOUT_LIMITS);
  if (liveSetCount(document) > WORKOUT_LIMITS.setsTotal) {
    throw new LiveWorkoutError(400, "This workout has too many sets.");
  }
  return document;
}

type LengthLimits = Record<"exercises" | "setsPerExercise", number>;
const NO_LIMITS: LengthLimits = {
  exercises: Infinity,
  setsPerExercise: Infinity,
};

/** The limits are for each exercise as it is in `data`, before any joining. */
function readDocument(data: unknown, limits: LengthLimits): LiveDocument {
  if (!data || typeof data !== "object" || Array.isArray(data)) {
    throw new LiveWorkoutError(400, "This workout could not be read.");
  }
  const body = data as Record<string, unknown>;
  const exercises = body.exercises;
  if (!Array.isArray(exercises)) {
    throw new LiveWorkoutError(400, "This workout could not be read.");
  }
  if (exercises.length > limits.exercises) {
    throw new LiveWorkoutError(400, "This workout has too many exercises.");
  }
  const entries = exercises.map((entry) =>
    readExercise(entry, limits.setsPerExercise)
  );
  assertDifferentKeys(entries);
  const parsed = joinByKey(entries, (first, second) => ({
    ...first,
    restSeconds: first.restSeconds ?? second.restSeconds,
    sets: joinByKey([...first.sets, ...second.sets], tickedOf),
  }));
  return {
    exercises: inParts(parsed),
    rest: readRest(body.rest),
    notice: readNotice(body.notice),
    defaultRestSec: readDefaultRest(body.defaultRestSec),
  };
}

function readExercise(data: unknown, maxSets: number): LiveExercise {
  if (!data || typeof data !== "object") {
    throw new LiveWorkoutError(400, "This workout could not be read.");
  }
  const body = data as Record<string, unknown>;
  const exerciseId = typeof body.exerciseId === "string" ? body.exerciseId : "";
  if (!isExerciseId(exerciseId)) {
    throw new LiveWorkoutError(400, "Choose an exercise.");
  }
  const name = typeof body.name === "string" ? body.name.trim() : "";
  if (!name || name.length > 160) {
    throw new LiveWorkoutError(400, "Choose an exercise.");
  }
  const trackingType = EXERCISE_TRACKING_TYPES.find(
    (type) => type === body.trackingType
  );
  if (!trackingType) {
    throw new LiveWorkoutError(400, "This workout could not be read.");
  }
  if (!Array.isArray(body.sets)) {
    throw new LiveWorkoutError(400, "This workout could not be read.");
  }
  if (body.sets.length > maxSets) {
    throw new LiveWorkoutError(400, "This exercise has too many sets.");
  }
  const sets = body.sets.map(readSet);
  assertDifferentKeys(sets);
  return {
    key: readKey(body.key),
    exerciseId,
    name,
    trackingType,
    restSeconds: readOptionalSeconds(body.restSeconds),
    sets: joinByKey(sets, tickedOf),
  };
}

function readSet(data: unknown): LiveSet {
  if (!data || typeof data !== "object") {
    throw new LiveWorkoutError(400, "This workout could not be read.");
  }
  const body = data as Record<string, unknown>;
  const setType = readSetType(body.setType);
  const completed = body.completed === true;
  return {
    key: readKey(body.key),
    setType,
    weightKg: readWeight(body.weightKg),
    reps: readOptionalInt(body.reps, WORKOUT_LIMITS.reps),
    durationSec: readOptionalInt(
      body.durationSec,
      WORKOUT_LIMITS.setDurationSec
    ),
    distanceM: readOptionalInt(body.distanceM, WORKOUT_LIMITS.setDistanceM),
    completed,
    completedAt: completed ? readInstant(body.completedAt) : null,
    plan: readPlan(body.plan),
  };
}

function readPlan(data: unknown): LivePlan {
  if (!data || typeof data !== "object") {
    return { ...EMPTY_PLAN };
  }
  const body = data as Record<string, unknown>;
  return {
    weightKg: readWeight(body.weightKg),
    reps: readOptionalInt(body.reps, WORKOUT_LIMITS.reps),
    durationSec: readOptionalInt(
      body.durationSec,
      WORKOUT_LIMITS.setDurationSec
    ),
    distanceM: readOptionalInt(body.distanceM, WORKOUT_LIMITS.setDistanceM),
  };
}

function readRest(data: unknown): LiveRest | null {
  if (data == null) {
    return null;
  }
  if (!data || typeof data !== "object") {
    throw new LiveWorkoutError(400, "This workout could not be read.");
  }
  const body = data as Record<string, unknown>;
  const durationSec = readOptionalInt(
    body.durationSec,
    WORKOUT_LIMITS.setDurationSec
  );
  const endsAt = readInstant(body.endsAt);
  if (durationSec == null || !endsAt) {
    throw new LiveWorkoutError(400, "This workout could not be read.");
  }
  return {
    endsAt,
    durationSec,
    exerciseKey: readExerciseKey(body.exerciseKey),
    startedAt: readOptionalInstant(body.startedAt),
  };
}

function readDefaultRest(value: unknown): number | null {
  if (value == null || value === "") {
    return null;
  }
  if (
    typeof value !== "number" ||
    !Number.isInteger(value) ||
    value < MIN_REST_SEC ||
    value > MAX_REST_SEC
  ) {
    throw new LiveWorkoutError(400, "This workout could not be read.");
  }
  return value;
}

function readExerciseKey(value: unknown): string | null {
  if (value == null || value === "") {
    return null;
  }
  if (typeof value !== "string" || value.length > KEY_LIMIT) {
    throw new LiveWorkoutError(400, "This workout could not be read.");
  }
  return oneForm(value);
}

function readNotice(data: unknown): string | null {
  if (data == null || data === "") {
    return null;
  }
  if (typeof data !== "string" || data.trim().length > 240) {
    throw new LiveWorkoutError(400, "This workout could not be read.");
  }
  return data.trim();
}

/**
 * A key that is a UUID, in small letters: Swift writes capitals, and the merge
 * finds things by key.
 */
const oneForm = (key: string) => (UUID_KEY.test(key) ? key.toLowerCase() : key);

function assertDifferentKeys(items: readonly { key: string }[]): void {
  if (new Set(items.map(({ key }) => key)).size !== items.length) {
    throw new LiveWorkoutError(400, "This workout could not be read.");
  }
}

/**
 * Puts the keys in one form. A merge from before that could keep the same
 * exercise or set twice, once in capitals. `join` makes one of the two.
 */
function joinByKey<T extends { key: string }>(
  items: readonly T[],
  join: (first: T, second: T) => T
): T[] {
  const byKey = new Map<string, T>();
  for (const item of items) {
    const key = oneForm(item.key);
    const first = byKey.get(key);
    byKey.set(key, { ...(first ? join(first, item) : item), key });
  }
  return [...byKey.values()];
}

/** More than enough for all the sets that a workout can have. */
const MOST_PARTS = 10;

/**
 * The key of the part after this one. Every device has to come to the same
 * one, and it is a UUID where the key is, because the app expects that.
 */
function nextPartKey(key: string): string {
  if (!UUID_KEY.test(key)) {
    return `${key}~`;
  }
  const next = (Number.parseInt(key.slice(-12), 16) + 1) % 16 ** 12;
  return key.slice(0, -12) + next.toString(16).padStart(12, "0");
}

type Part = Pick<LiveExercise, "key" | "exerciseId">;

/** True for the same exercise, and for two parts of one that was too long. */
export function isPartOf(one: Part, other: Part): boolean {
  if (one.key === other.key) {
    return true;
  }
  const comesAfter = (first: string, second: string) => {
    let key = first;
    for (let part = 1; part < MOST_PARTS; part++) {
      key = nextPartKey(key);
      if (key === second) {
        return true;
      }
    }
    return false;
  };
  return (
    one.exerciseId === other.exerciseId &&
    (comesAfter(one.key, other.key) || comesAfter(other.key, one.key))
  );
}

/**
 * Joining or merging two copies of an exercise can give it more sets than one
 * can have. The rest go on in a second part, so that no set is lost and the
 * workout can still be read, saved and finished.
 */
function inParts(exercises: readonly LiveExercise[]): LiveExercise[] {
  const parts = [...exercises];
  for (let index = 0; index < parts.length; index++) {
    const long = parts[index]!;
    const rest = long.sets.slice(WORKOUT_LIMITS.setsPerExercise);
    const key = nextPartKey(long.key);
    const next = parts.findIndex((part) => part.key === key);
    if (
      rest.length === 0 ||
      key.length > KEY_LIMIT ||
      (next !== -1 && parts[next]!.exerciseId !== long.exerciseId)
    ) {
      continue;
    }
    parts[index] = {
      ...long,
      sets: long.sets.slice(0, WORKOUT_LIMITS.setsPerExercise),
    };
    if (next === -1) {
      parts.splice(index + 1, 0, { ...long, key, sets: rest });
      continue;
    }
    parts[next] = { ...parts[next]!, sets: [...parts[next]!.sets, ...rest] };
    // That part can be too long now, also when it stands before this one.
    index = Math.min(index, next - 1);
  }
  return parts;
}

/**
 * Two copies can also be too long as a whole. Then nothing is saved, and each
 * device keeps its own.
 */
export function assertMergeFits(merged: LiveDocument): void {
  if (
    merged.exercises.length > WORKOUT_LIMITS.exercises ||
    liveSetCount(merged) > WORKOUT_LIMITS.setsTotal ||
    merged.exercises.some(
      ({ sets }) => sets.length > WORKOUT_LIMITS.setsPerExercise
    )
  ) {
    throw new LiveWorkoutError(
      400,
      "This workout was also changed on another device, and both together are too long to save. Remove some sets here, or finish it on the other device.",
      "merge_over_limits"
    );
  }
}

const tickedOf = (first: LiveSet, second: LiveSet) =>
  second.completed && !first.completed ? second : first;

/** As it was sent. `joinByKey` puts it in one form. */
function readKey(value: unknown): string {
  if (
    typeof value !== "string" ||
    value.length < 1 ||
    value.length > KEY_LIMIT
  ) {
    throw new LiveWorkoutError(400, "This workout could not be read.");
  }
  return value;
}

function readSetType(value: unknown): ActivitySetType | null {
  if (value == null || value === "") {
    return null;
  }
  if (typeof value === "string" && isActivitySetType(value)) {
    return value;
  }
  if (
    typeof value === "string" &&
    ACTIVITY_SET_TYPES.includes(value as ActivitySetType)
  ) {
    return value as ActivitySetType;
  }
  throw new LiveWorkoutError(400, "This workout could not be read.");
}

function readWeight(value: unknown): string | null {
  if (value == null || value === "") {
    return null;
  }
  if (typeof value !== "string" || !/^\d+(\.\d{1,2})?$/.test(value)) {
    throw new LiveWorkoutError(400, "Enter a weight.");
  }
  if (Number(value) > WORKOUT_LIMITS.weightKg) {
    throw new LiveWorkoutError(400, "That weight is too heavy.");
  }
  return Number(value).toFixed(2);
}

function readOptionalInt(value: unknown, max: number): number | null {
  if (value == null || value === "") {
    return null;
  }
  if (
    typeof value !== "number" ||
    !Number.isInteger(value) ||
    value < 0 ||
    value > max
  ) {
    throw new LiveWorkoutError(400, "This workout could not be read.");
  }
  return value;
}

function readOptionalSeconds(value: unknown): number | null {
  return readOptionalInt(value, WORKOUT_LIMITS.setDurationSec);
}

function readOptionalInstant(value: unknown): string | null {
  if (value == null || value === "") {
    return null;
  }
  return readInstant(value);
}

function readInstant(value: unknown): string | null {
  if (typeof value !== "string" || !value) {
    return null;
  }
  const parsed = new Date(value);
  if (Number.isNaN(parsed.getTime())) {
    throw new LiveWorkoutError(400, "This workout could not be read.");
  }
  return parsed.toISOString();
}

/**
 * The newer document wins. Sets ticked on the copy that lost the race are
 * kept, including a set the newer copy does not have yet.
 */
export function mergeLiveDocuments(
  newer: LiveDocument,
  local: LiveDocument
): LiveDocument {
  const exercises = newer.exercises.map((exercise) => {
    const previous = local.exercises.find((item) => item.key === exercise.key);
    return {
      ...exercise,
      restSeconds:
        exercise.restSeconds != null
          ? exercise.restSeconds
          : (previous?.restSeconds ?? null),
      sets: exercise.sets.map((set) => {
        const ticked = findSet(local, exercise, set.key);
        if (ticked?.completed && !set.completed) {
          return applyTick(set, ticked);
        }
        return set;
      }),
    };
  });

  for (const exercise of local.exercises) {
    const ticked = exercise.sets.filter((set) => set.completed);
    if (ticked.length === 0) {
      continue;
    }
    const parts = exercises.filter((item) => isPartOf(item, exercise));
    if (parts.length === 0) {
      const missing = ticked.filter(
        (set) =>
          !exercises.some((item) =>
            item.sets.some((row) => row.key === set.key)
          )
      );
      if (missing.length > 0) {
        exercises.push({
          ...exercise,
          sets: missing.map((set) => ({ ...set })),
        });
      }
      continue;
    }
    const missing = ticked.filter(
      (set) =>
        !parts.some(({ sets }) => sets.some(({ key }) => key === set.key))
    );
    const target = parts.find(({ key }) => key === exercise.key) ?? parts[0]!;
    exercises[exercises.indexOf(target)] = {
      ...target,
      sets: [...target.sets, ...missing.map((set) => ({ ...set }))],
    };
  }

  return {
    exercises: inParts(exercises),
    rest: mergeRest(newer.rest, local.rest),
    notice: newer.notice,
    defaultRestSec: mergeDefaultRest(
      newer.defaultRestSec,
      local.defaultRestSec
    ),
  };
}

function mergeDefaultRest(
  newer: number | null | undefined,
  local: number | null | undefined
): number | null {
  if (typeof newer === "number") {
    return newer;
  }
  if (typeof local === "number") {
    return local;
  }
  return null;
}

function mergeRest(
  newer: LiveRest | null,
  local: LiveRest | null
): LiveRest | null {
  if (!newer) {
    return null;
  }
  const sameRest = local?.endsAt === newer.endsAt;
  return {
    ...newer,
    exerciseKey:
      newer.exerciseKey || (sameRest ? (local?.exerciseKey ?? null) : null),
    startedAt:
      newer.startedAt || (sameRest ? (local?.startedAt ?? null) : null),
  };
}

function findSet(
  document: LiveDocument,
  exercise: LiveExercise,
  setKey: string
): LiveSet | null {
  for (const part of document.exercises) {
    const found = part.sets.find((set) => set.key === setKey);
    if (found && isPartOf(part, exercise)) {
      return found;
    }
  }
  return null;
}

function applyTick(server: LiveSet, local: LiveSet): LiveSet {
  return {
    ...server,
    setType: local.setType,
    weightKg: local.weightKg,
    reps: local.reps,
    durationSec: local.durationSec,
    distanceM: local.distanceM,
    completed: true,
    completedAt: local.completedAt,
  };
}

export type SaveSent = { revision: number; version: number };

/** A device never conflicts with its own last write when the reply was lost. */
export function classifyLiveSave(
  row: {
    version: number;
    clientId: string | null;
    clientBaseVersion: number | null;
  },
  sent: { version: number; clientId: string }
): "match" | "own-retry" | "conflict" {
  if (row.version === sent.version) {
    return "match";
  }
  if (
    row.clientId === sent.clientId &&
    row.clientBaseVersion === sent.version
  ) {
    return "own-retry";
  }
  return "conflict";
}

/**
 * Never show a copy older than the one this device already has. A newer
 * server copy replaces local state only when nothing here is unsaved.
 */
export function adoptLiveCopy(
  server: { version: number; document: LiveDocument },
  stored: {
    version: number;
    document: LiveDocument;
    dirty: boolean;
    revision: number;
  } | null
): {
  version: number;
  document: LiveDocument;
  dirty: boolean;
  revision: number;
} {
  if (!stored) {
    return {
      version: server.version,
      document: server.document,
      dirty: false,
      revision: 1,
    };
  }
  if (stored.version > server.version) {
    return stored;
  }
  if (stored.version === server.version && stored.dirty) {
    return stored;
  }
  if (stored.dirty && stored.version < server.version) {
    return {
      version: server.version,
      document: mergeLiveDocuments(server.document, stored.document),
      dirty: true,
      revision: stored.revision,
    };
  }
  return {
    version: server.version,
    document: server.document,
    dirty: false,
    revision: stored.revision || 1,
  };
}

/**
 * What an open page does with the workout its loader brought. `pinnedId` is one
 * just started here, which an answer of "nothing running" from before that may
 * not wipe. An account has one at a time, so any other one replaces it.
 */
export function liveVisitDecision(input: {
  incoming: { id: string } | null;
  intent: string;
  pinnedId: string | null;
}): { offerResume: boolean; begin: boolean; replace: boolean } {
  if (input.intent) {
    if (!input.incoming) {
      return { offerResume: false, begin: true, replace: true };
    }
    if (input.incoming.id === input.pinnedId) {
      return { offerResume: false, begin: false, replace: false };
    }
    return { offerResume: true, begin: false, replace: true };
  }
  if (input.pinnedId && !input.incoming) {
    return { offerResume: false, begin: false, replace: false };
  }
  return { offerResume: false, begin: false, replace: true };
}

export function setCanBeTicked(
  set: LiveSet,
  last: PreviousSet | null
): boolean {
  return setHasNumbers(acceptPlaceholder(set, last, new Date(0).toISOString()));
}

export type SaveResponse =
  | { kind: "saved"; version: number; document: LiveDocument }
  | { kind: "conflict"; version: number; document: LiveDocument };

/**
 * A response for an older edit must not replace what was typed since.
 * A conflict keeps the newer workout and the sets ticked on this device.
 */
export function reduceSaveResponse(
  local: { document: LiveDocument; revision: number; version: number },
  sent: SaveSent,
  response: SaveResponse
): { document: LiveDocument; version: number; dirty: boolean } {
  if (response.kind === "conflict") {
    return {
      document: mergeLiveDocuments(response.document, local.document),
      version: response.version,
      dirty: true,
    };
  }
  if (local.revision !== sent.revision) {
    return {
      document: local.document,
      version: response.version,
      dirty: true,
    };
  }
  return {
    document: response.document,
    version: response.version,
    dirty: false,
  };
}

/** Warm-ups line up with warm-ups, working sets with working sets. */
export function matchLastByPosition(
  previous: readonly PreviousSet[],
  current: ReadonlyArray<{ setType: string | null }>
): Array<PreviousSet | null> {
  const previousWarm = previous.filter((set) => !isWorkingSet(set.setType));
  const previousWork = previous.filter((set) => isWorkingSet(set.setType));
  let warm = 0;
  let work = 0;
  return current.map((set) => {
    if (!isWorkingSet(set.setType)) {
      const match = previousWarm[warm] ?? null;
      warm += 1;
      return match;
    }
    const match = previousWork[work] ?? null;
    work += 1;
    return match;
  });
}

export function placeholderFor(
  set: LiveSet,
  last: PreviousSet | null
): LivePlan {
  return {
    weightKg: set.plan.weightKg ?? last?.weightKg ?? null,
    reps: set.plan.reps ?? last?.reps ?? null,
    durationSec: set.plan.durationSec ?? last?.durationSec ?? null,
    distanceM: set.plan.distanceM ?? last?.distanceM ?? null,
  };
}

/** Ticking an empty row accepts the placeholder for each empty field. */
export function acceptPlaceholder(
  set: LiveSet,
  last: PreviousSet | null,
  completedAt: string
): LiveSet {
  const placeholder = placeholderFor(set, last);
  return {
    ...set,
    weightKg: set.weightKg ?? placeholder.weightKg,
    reps: set.reps ?? placeholder.reps,
    durationSec: set.durationSec ?? placeholder.durationSec,
    distanceM: set.distanceM ?? placeholder.distanceM,
    completed: true,
    completedAt,
  };
}

export function setHasNumbers(set: LiveSet): boolean {
  return (
    set.weightKg != null ||
    set.reps != null ||
    set.durationSec != null ||
    set.distanceM != null
  );
}

export function untickedWithNumbers(document: LiveDocument): number {
  let count = 0;
  for (const exercise of document.exercises) {
    for (const set of exercise.sets) {
      if (!set.completed && setHasNumbers(set)) {
        count += 1;
      }
    }
  }
  return count;
}

export function lastTickAt(document: LiveDocument): string | null {
  let latest: string | null = null;
  for (const exercise of document.exercises) {
    for (const set of exercise.sets) {
      if (!set.completed || !set.completedAt) {
        continue;
      }
      if (!latest || set.completedAt > latest) {
        latest = set.completedAt;
      }
    }
  }
  return latest;
}

export function finishNeedsEndChoice(
  document: LiveDocument,
  now: Date,
  endChoice: "now" | "last-set" | null
): boolean {
  if (endChoice) {
    return false;
  }
  const last = lastTickAt(document);
  if (!last) {
    return false;
  }
  return now.getTime() - new Date(last).getTime() > STALE_FINISH_GAP_MS;
}

export function finishEnd(
  startedAt: Date,
  document: LiveDocument,
  now: Date,
  endChoice: "now" | "last-set" | null
): Date {
  if (endChoice === "last-set") {
    const last = lastTickAt(document);
    if (last) {
      const instant = new Date(last);
      if (
        instant.getTime() >= startedAt.getTime() &&
        instant.getTime() <= now.getTime()
      ) {
        return instant;
      }
    }
  }
  return now;
}

type HistorySet = {
  weightKg: number | string | null;
  reps: number | null;
  setType?: string | null;
};

export type ExerciseBest = {
  estimatedOneRepMaxKg: number | null;
  heaviestWeightKg: number | null;
};

export const EMPTY_BEST: ExerciseBest = {
  estimatedOneRepMaxKg: null,
  heaviestWeightKg: null,
};

/** All-time best from finished working sets. Warm-ups do not count. */
export function bestFromSets(sets: readonly HistorySet[]): ExerciseBest {
  return {
    estimatedOneRepMaxKg: bestOf(sets, "estimatedOneRepMax"),
    heaviestWeightKg: bestOf(sets, "heaviestWeight"),
  };
}

/**
 * A ticked working set is a record when it beats the person's all-time best
 * estimated 1RM or heaviest weight. The first set with no earlier history is
 * not a record. Warm-ups never count. Later sets include this workout.
 */
export function recordsForLiveSets(
  best: ExerciseBest,
  sets: readonly LiveSet[]
): LivePr | null {
  let bestE1 = best.estimatedOneRepMaxKg;
  let bestWeight = best.heaviestWeightKg;
  let strip: LivePr | null = null;

  for (const set of sets) {
    if (!set.completed || !isWorkingSet(set.setType)) {
      continue;
    }
    const weight = set.weightKg == null ? null : Number(set.weightKg);
    if (weight == null || !Number.isFinite(weight) || weight <= 0) {
      continue;
    }
    const estimate =
      set.reps != null && set.reps >= 1
        ? estimatedOneRepMaxKg(weight, set.reps)
        : null;
    const hadBaseline = bestE1 != null || bestWeight != null;
    let kind: LivePr["kind"] | null = null;
    let value = 0;
    let previous = 0;
    if (
      hadBaseline &&
      estimate != null &&
      bestE1 != null &&
      estimate > bestE1 + RECORD_TIE_KG
    ) {
      kind = "estimatedOneRepMax";
      value = estimate;
      previous = bestE1;
    } else if (
      hadBaseline &&
      bestWeight != null &&
      weight > bestWeight + RECORD_TIE_KG
    ) {
      kind = "heaviestWeight";
      value = weight;
      previous = bestWeight;
    }
    if (kind) {
      strip = { setKey: set.key, kind, valueKg: value, previousKg: previous };
    }
    if (estimate != null && (bestE1 == null || estimate > bestE1)) {
      bestE1 = estimate;
    }
    if (bestWeight == null || weight > bestWeight) {
      bestWeight = weight;
    }
  }
  return strip;
}

function bestOf(
  sets: readonly HistorySet[],
  kind: LivePr["kind"]
): number | null {
  let best: number | null = null;
  for (const set of sets) {
    if (!isWorkingSet(set.setType)) {
      continue;
    }
    const weight = set.weightKg == null ? null : Number(set.weightKg);
    if (weight == null || !Number.isFinite(weight) || weight <= 0) {
      continue;
    }
    const value =
      kind === "heaviestWeight"
        ? weight
        : set.reps != null && set.reps >= 1
          ? estimatedOneRepMaxKg(weight, set.reps)
          : null;
    if (value != null && (best == null || value > best)) {
      best = value;
    }
  }
  return best;
}

export function restRemainingMs(rest: LiveRest, nowMs: number): number {
  const ends = new Date(rest.endsAt).getTime();
  if (Number.isNaN(ends)) {
    return 0;
  }
  return Math.max(0, ends - nowMs);
}

export function restProgress(rest: LiveRest, nowMs: number): number {
  const total = rest.durationSec * 1000;
  if (total <= 0) {
    return 0;
  }
  return Math.max(0, Math.min(1, restRemainingMs(rest, nowMs) / total));
}

export function startRest(
  nowMs: number,
  seconds: number,
  exerciseKey: string | null = null
): LiveRest {
  const durationSec = Math.max(0, Math.round(seconds));
  return {
    endsAt: new Date(nowMs + durationSec * 1000).toISOString(),
    durationSec,
    exerciseKey,
    startedAt: new Date(nowMs).toISOString(),
  };
}

export function shiftRest(
  rest: LiveRest,
  deltaSec: number,
  nowMs: number
): LiveRest {
  const ends = new Date(rest.endsAt).getTime();
  const nextEnds = Math.max(
    nowMs,
    (Number.isNaN(ends) ? nowMs : ends) + deltaSec * 1000
  );
  const remaining = Math.ceil((nextEnds - nowMs) / 1000);
  return {
    endsAt: new Date(nextEnds).toISOString(),
    durationSec: Math.max(rest.durationSec, remaining),
    exerciseKey: rest.exerciseKey ?? null,
    startedAt: rest.startedAt ?? null,
  };
}

/** New length, counted from when this rest started. A past end means it is over. */
export function resizeRest(rest: LiveRest, durationSec: number): LiveRest {
  const started = rest.startedAt
    ? new Date(rest.startedAt).getTime()
    : Number.NaN;
  const ends = new Date(rest.endsAt).getTime();
  const start = !Number.isNaN(started)
    ? started
    : Number.isNaN(ends)
      ? Date.now()
      : ends - rest.durationSec * 1000;
  return {
    endsAt: new Date(start + durationSec * 1000).toISOString(),
    durationSec,
    exerciseKey: rest.exerciseKey ?? null,
    startedAt: new Date(start).toISOString(),
  };
}

export function restLengthMessage(seconds: number): string | null {
  if (
    !Number.isInteger(seconds) ||
    seconds < MIN_REST_SEC ||
    seconds > MAX_REST_SEC
  ) {
    return REST_LENGTH_MESSAGE;
  }
  return null;
}

export function restPartText(totalSeconds: number): {
  minutes: string;
  seconds: string;
} {
  const safe = Math.max(0, Math.trunc(totalSeconds));
  return {
    minutes: String(Math.floor(safe / 60)),
    seconds: String(safe % 60).padStart(2, "0"),
  };
}

export function parseRestParts(
  minutesText: string,
  secondsText: string
): { seconds: number | null; message: string | null } {
  const minutes = minutesText.trim();
  const seconds = secondsText.trim();
  if (
    (minutes !== "" && !/^\d{1,2}$/.test(minutes)) ||
    (seconds !== "" && !/^\d{1,2}$/.test(seconds))
  ) {
    return { seconds: null, message: REST_LENGTH_MESSAGE };
  }
  if (minutes === "" && seconds === "") {
    return { seconds: null, message: REST_LENGTH_MESSAGE };
  }
  const total =
    (minutes === "" ? 0 : Number(minutes)) * 60 +
    (seconds === "" ? 0 : Number(seconds));
  const message = restLengthMessage(total);
  return { seconds: message ? null : total, message };
}

export function nudgeRestDraft(
  minutesText: string,
  secondsText: string,
  deltaSec: number
): { minutes: string; seconds: string } {
  const minutes = minutesText.trim();
  const seconds = secondsText.trim();
  const minuteValue = /^\d{1,2}$/.test(minutes) ? Number(minutes) : 0;
  const secondValue = /^\d{1,2}$/.test(seconds) ? Number(seconds) : 0;
  return restPartText(Math.max(0, minuteValue * 60 + secondValue + deltaSec));
}

export type RestLengthScope = "account" | "exercise";

/** A routine rest stays on that exercise. Anything else is the account default. */
export function restLengthScope(
  document: LiveDocument,
  exerciseKey: string | null
): RestLengthScope {
  if (!exerciseKey) {
    return "account";
  }
  const exercise = document.exercises.find((item) => item.key === exerciseKey);
  if (exercise?.restSeconds != null) {
    return "exercise";
  }
  return "account";
}

export function restLengthNote(scope: RestLengthScope): string {
  return scope === "exercise"
    ? "Used for this exercise in this workout"
    : "Used for all your rests";
}

export function secondsForNextRest(
  document: LiveDocument,
  exercise: LiveExercise,
  accountRest: number | null
): number {
  if (exercise.restSeconds != null) {
    return exercise.restSeconds;
  }
  if (document.defaultRestSec != null) {
    return document.defaultRestSec;
  }
  if (accountRest != null) {
    return accountRest;
  }
  return DEFAULT_REST_SEC;
}

export function restLengthToEdit(
  document: LiveDocument,
  exerciseKey: string | null,
  accountRest: number | null,
  fromRest: boolean
): number {
  if (fromRest && document.rest) {
    return document.rest.durationSec;
  }
  if (exerciseKey) {
    const exercise = document.exercises.find(
      (item) => item.key === exerciseKey
    );
    if (exercise?.restSeconds != null) {
      return exercise.restSeconds;
    }
  }
  return document.defaultRestSec ?? accountRest ?? DEFAULT_REST_SEC;
}

export function applyRestLength(
  document: LiveDocument,
  input: { exerciseKey: string | null; durationSec: number }
): { document: LiveDocument; remember: boolean } {
  const scope = restLengthScope(document, input.exerciseKey);
  const exercises =
    scope === "exercise" && input.exerciseKey
      ? document.exercises.map((exercise) =>
          exercise.key === input.exerciseKey
            ? { ...exercise, restSeconds: input.durationSec }
            : exercise
        )
      : document.exercises;
  let rest = document.rest;
  if (rest) {
    const owner = rest.exerciseKey
      ? document.exercises.find(
          (exercise) => exercise.key === rest?.exerciseKey
        )
      : undefined;
    const usesDefault =
      !rest.exerciseKey || owner == null || owner.restSeconds == null;
    const shouldResize =
      scope === "account"
        ? usesDefault
        : rest.exerciseKey === input.exerciseKey;
    if (shouldResize) {
      rest = resizeRest(rest, input.durationSec);
    }
  }
  return {
    remember: scope === "account",
    document: {
      ...document,
      exercises,
      rest,
      defaultRestSec:
        scope === "account"
          ? input.durationSec
          : (document.defaultRestSec ?? null),
    },
  };
}

const REST_FADE_MS = 10_000;
/** A chime only counts if we notice the end on this tick, not after a sleep. */
const REST_CHIME_WINDOW_MS = 1_000;

/**
 * The 10 second fade is measured from the rest's real end. A rest that is
 * already past that fade is dismissed at once and does not chime. While the
 * editor is open the bar stays. A save that puts the end in the past starts
 * its own 10 seconds at `savedAtMs`. The chime has one chance, at that end;
 * `chimeSpent` is set even when the page does not play it.
 */
export function restCompletionPlan(input: {
  endsAtMs: number;
  nowMs: number;
  holdOpen: boolean;
  alreadyChimed: boolean;
  savedAtMs: number | null;
}): {
  chime: boolean;
  dismissInMs: number | null;
  chimeSpent: boolean;
} {
  if (input.savedAtMs == null && input.nowMs < input.endsAtMs) {
    return { chime: false, dismissInMs: null, chimeSpent: false };
  }
  const anchor = input.savedAtMs ?? input.endsAtMs;
  const since = Math.max(0, input.nowMs - anchor);
  const atEnd = since <= REST_CHIME_WINDOW_MS;
  const chime = !input.alreadyChimed && atEnd;
  const chimeSpent = true;
  if (input.holdOpen) {
    return { chime, dismissInMs: null, chimeSpent };
  }
  if (since >= REST_FADE_MS) {
    return { chime: false, dismissInMs: 0, chimeSpent };
  }
  return { chime, dismissInMs: REST_FADE_MS - since, chimeSpent };
}

export function formatClock(totalSeconds: number): string {
  const seconds = Math.max(0, Math.floor(totalSeconds));
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const remain = seconds % 60;
  if (hours > 0) {
    return `${hours}:${String(minutes).padStart(2, "0")}:${String(remain).padStart(2, "0")}`;
  }
  return `${minutes}:${String(remain).padStart(2, "0")}`;
}

export function elapsedSeconds(startedAt: string, nowMs: number): number {
  const start = new Date(startedAt).getTime();
  if (Number.isNaN(start)) {
    return 0;
  }
  return Math.max(0, Math.floor((nowMs - start) / 1000));
}

export type LiveColumn = "weight" | "reps" | "duration" | "distance";

export function columnsFor(type: ExerciseTrackingType): LiveColumn[] {
  switch (type) {
    case "weight_reps":
    case "bodyweight_assisted_reps":
      return ["weight", "reps"];
    case "reps_only":
    case "bodyweight_reps":
      return ["reps"];
    case "duration":
      return ["duration"];
    case "weight_duration":
      return ["weight", "duration"];
    case "distance_duration":
      return ["distance", "duration"];
    case "short_distance_weight":
      return ["weight", "distance"];
  }
}

export function formatLastLabel(
  last: PreviousSet | null,
  trackingType: ExerciseTrackingType,
  units: { weight: WeightUnit; distance: DistanceUnit }
): string {
  if (!last) {
    return "—";
  }
  const parts: string[] = [];
  for (const column of columnsFor(trackingType)) {
    const shown = formatField(last, column, trackingType, units);
    if (shown) {
      parts.push(shown);
    }
  }
  if (parts.length === 0) {
    return "—";
  }
  if (parts.length === 2 && columnsFor(trackingType).includes("reps")) {
    return `${parts[0]} × ${parts[1]}`;
  }
  return parts.join(" × ");
}

function formatField(
  source: LivePlan | PreviousSet,
  column: LiveColumn,
  trackingType: ExerciseTrackingType,
  units: { weight: WeightUnit; distance: DistanceUnit }
): string {
  if (column === "weight") {
    if (source.weightKg == null) {
      return "";
    }
    return displayWeightFromKg(source.weightKg, units.weight);
  }
  if (column === "reps") {
    return source.reps == null ? "" : String(source.reps);
  }
  if (column === "duration") {
    return source.durationSec == null
      ? ""
      : formatDurationInput(source.durationSec);
  }
  if (source.distanceM == null) {
    return "";
  }
  if (trackingType === "short_distance_weight") {
    return displayCarryDistance(source.distanceM, units.distance);
  }
  return displayDistanceFromMeters(source.distanceM, units.distance);
}

export function formatRecordKg(valueKg: number, unit: WeightUnit): string {
  const raw = unit === "lbs" ? (kgToLbs(valueKg) ?? valueKg) : valueKg;
  const rounded = Math.round(raw * 10) / 10;
  const text = Number.isInteger(rounded) ? String(rounded) : rounded.toFixed(1);
  return `${text} ${unit}`;
}

export function fieldPlaceholder(
  set: LiveSet,
  last: PreviousSet | null,
  column: LiveColumn,
  trackingType: ExerciseTrackingType,
  units: { weight: WeightUnit; distance: DistanceUnit }
): string {
  return formatField(placeholderFor(set, last), column, trackingType, units);
}

export function fieldValue(
  set: LiveSet,
  column: LiveColumn,
  trackingType: ExerciseTrackingType,
  units: { weight: WeightUnit; distance: DistanceUnit }
): string {
  return formatField(set, column, trackingType, units);
}

export function formatSetDistanceLabel(
  meters: number | null,
  trackingType: ExerciseTrackingType,
  unit: DistanceUnit
): string {
  return formatLoggedSetDistance(meters, trackingType, unit);
}

/** Where every account's copy was kept until each workout got its own. */
const OLD_LOCAL_KEY = "kamille.live-workout.v1";

export type StoredLive = {
  id: string;
  /** Whose workout it is. Copies from before this was kept don't say. */
  userId?: string;
  activityId: string;
  version: number;
  revision: number;
  title: string;
  notes: string | null;
  startedAt: string;
  routineId: string | null;
  document: LiveDocument;
  dirty: boolean;
  /** The ticked sets the server had when it last answered (`tickedMarks`). */
  sent?: string[];
  /** The same of a finish sent from here whose answer was lost. */
  finishSent?: string[];
};

/**
 * A workout has one owner, so its id keeps two accounts' copies apart, also
 * while a page does not know yet that someone else signed in.
 */
function localKey(workoutId: string): string {
  return `${OLD_LOCAL_KEY}:${workoutId}`;
}

/**
 * This browser's copy of a workout. One in the old place moves to its own when
 * it is of this workout. Any other stays there for the account it belongs to.
 * A tab opened before copies moved still writes the old place, so the old one
 * can be the newer of the two.
 */
export function readLocalLive(
  storage: Storage,
  workoutId: string
): StoredLive | null {
  const own = readStoredLive(storage.getItem(localKey(workoutId)));
  const old = readStoredLive(storage.getItem(OLD_LOCAL_KEY));
  if (old?.id !== workoutId) {
    return own;
  }
  const kept = own && !isNewerCopy(old, own) ? own : old;
  try {
    writeLocalLive(storage, kept);
    storage.removeItem(OLD_LOCAL_KEY);
  } catch {
    // Storage is full: the copies stay where they are.
  }
  return kept;
}

/** Sets never sent count more than a later copy the server has already. */
function isNewerCopy(a: StoredLive, b: StoredLive): boolean {
  if (a.dirty !== b.dirty) {
    return a.dirty;
  }
  return a.version === b.version
    ? a.revision > b.revision
    : a.version > b.version;
}

const KEEP_COPY_MS = 30 * 24 * 60 * 60 * 1000;

/**
 * Forgets copies of workouts begun over 30 days ago, except the open one and
 * any with sets that were never sent.
 */
export function sweepLocalLive(
  storage: Storage,
  openId: string,
  nowMs: number
): void {
  for (const key of Object.keys(storage)) {
    if (!key.startsWith(OLD_LOCAL_KEY) || key === localKey(openId)) {
      continue;
    }
    const copy = readStoredLive(storage.getItem(key));
    if (
      copy &&
      copy.id !== openId &&
      !copy.dirty &&
      nowMs - Date.parse(copy.startedAt) > KEEP_COPY_MS
    ) {
      storage.removeItem(key);
    }
  }
}

/** The copy as it is stored, to see whether another tab wrote it since. */
export function localLiveText(
  storage: Storage,
  workoutId: string
): string | null {
  return storage.getItem(localKey(workoutId));
}

export function writeLocalLive(storage: Storage, value: StoredLive): void {
  storage.setItem(localKey(value.id), JSON.stringify(value));
}

export function forgetLocalLive(storage: Storage, workoutId: string): void {
  storage.removeItem(localKey(workoutId));
}

/** The copy that a finished workout came from, if this browser has one. */
export function localLiveOf(
  storage: Storage,
  activityId: string
): StoredLive | null {
  for (const key of Object.keys(storage)) {
    if (key.startsWith(OLD_LOCAL_KEY)) {
      const copy = readStoredLive(storage.getItem(key));
      if (copy?.activityId === activityId) {
        return readLocalLive(storage, copy.id);
      }
    }
  }
  return null;
}

export type SetAmounts = {
  setType: string | null;
  weightKg: string | number | null;
  reps: number | null;
  durationSec: number | null;
  distanceM: number | null;
};

const amountsMark = (exerciseId: string | null, set: SetAmounts) =>
  [
    exerciseId,
    set.setType === "normal" ? null : set.setType,
    set.weightKg == null ? null : Number(set.weightKg),
    set.reps,
    set.durationSec,
    set.distanceM,
  ].join("|");

/** A ticked set as it is logged: an empty amount is the planned one. */
const logged = (set: LiveSet): LiveSet => ({
  ...set,
  weightKg: set.weightKg ?? set.plan.weightKg,
  reps: set.reps ?? set.plan.reps,
  durationSec: set.durationSec ?? set.plan.durationSec,
  distanceM: set.distanceM ?? set.plan.distanceM,
});

function tickedSets(document: LiveDocument) {
  return document.exercises.flatMap((exercise) =>
    exercise.sets
      .filter(({ completed }) => completed)
      .map((set) => ({ exercise, set: logged(set) }))
      .filter(({ set }) => setHasNumbers(set))
  );
}

const setMark = (exerciseId: string, set: LiveSet) =>
  `${amountsMark(exerciseId, set)}|${set.key}`;

const amountsOfMark = (mark: string) => mark.split("|").slice(0, 6).join("|");
const keyOfMark = (mark: string) => mark.split("|").slice(6).join("|");

/** Says of each ticked set which one it is and what is in it. */
export function tickedMarks(document: LiveDocument): string[] {
  return tickedSets(document).map(({ exercise, set }) =>
    setMark(exercise.exerciseId, set)
  );
}

export type UnsentSet = LiveSet & {
  /** The finished workout has a set with the same amounts. */
  isThere: boolean;
  /** What the finished workout has of this set, from before it was corrected. */
  was: SetAmounts | null;
};
export type UnsentExercise = Pick<
  LiveExercise,
  "exerciseId" | "name" | "trackingType"
> & { sets: UnsentSet[] };

type FinishedSet = SetAmounts & { exerciseId: string | null };

/**
 * The ticked sets of a copy that the server never answered for. `finished` has
 * the sets of the workout as it was finished. When those are the ones that a
 * finish from here sent, that finish arrived and its sets did too. Otherwise a
 * set can still be there, from a save whose answer was lost, or because the
 * other device did the same: `isThere` says so. A copy from before it said
 * what was sent has only those that are not there.
 */
export function unsentSets(
  copy: Pick<StoredLive, "document" | "sent" | "finishSent">,
  finished: ReadonlyArray<FinishedSet> = []
): UnsentExercise[] {
  const left = finished.map((set) => ({
    set,
    mark: amountsMark(set.exerciseId, set),
  }));
  const arrived =
    copy.finishSent != null &&
    copy.finishSent.map(amountsOfMark).sort().join() ===
      left
        .map(({ mark }) => mark)
        .sort()
        .join();
  const sent = new Set([
    ...(copy.sent ?? []),
    ...((arrived && copy.finishSent) || []),
  ]);
  /** Each finished set counts for one of these only. */
  const take = (mark: string | undefined) => {
    const at = left.findIndex((entry) => entry.mark === mark);
    return at === -1 ? null : left.splice(at, 1)[0]!.set;
  };
  const sentAmounts = new Map(
    [...sent].map((mark) => [keyOfMark(mark), amountsOfMark(mark)])
  );
  const unsent: { exercise: LiveExercise; set: LiveSet }[] = [];
  for (const entry of tickedSets(copy.document)) {
    const mark = setMark(entry.exercise.exerciseId, entry.set);
    if (sent.has(mark)) {
      take(amountsOfMark(mark));
    } else {
      unsent.push(entry);
    }
  }
  const compared = unsent
    .map(({ exercise, set }) => ({
      exercise,
      set,
      isThere: take(amountsMark(exercise.exerciseId, set)) != null,
    }))
    .filter(({ isThere }) => copy.sent || !isThere);
  const byExercise = new Map<LiveExercise, UnsentExercise>();
  for (const { exercise, set, isThere } of compared) {
    const { exerciseId, name, trackingType } = exercise;
    const found = byExercise.get(exercise) ?? {
      exerciseId,
      name,
      trackingType,
      sets: [],
    };
    const was = isThere ? null : take(sentAmounts.get(set.key));
    found.sets.push({ ...set, isThere, was });
    byExercise.set(exercise, found);
  }
  return [...byExercise.values()];
}

/** The finished sets, with those that were corrected here as they are now. */
export function withCorrections<T extends FinishedSet>(
  finished: readonly T[],
  unsent: readonly UnsentExercise[]
): T[] {
  const sets = [...finished];
  for (const { exerciseId, sets: entries } of unsent) {
    for (const {
      was,
      setType,
      weightKg,
      reps,
      durationSec,
      distanceM,
    } of entries) {
      const at = was
        ? sets.findIndex(
            (set) =>
              amountsMark(set.exerciseId, set) === amountsMark(exerciseId, was)
          )
        : -1;
      if (at !== -1) {
        sets[at] = {
          ...sets[at]!,
          setType,
          weightKg,
          reps,
          durationSec,
          distanceM,
        };
      }
    }
  }
  return sets;
}

/**
 * This document with the ticked sets of another copy that were never sent, or
 * null when it has them all. For two tabs with the same workout: they write
 * the same place, and one of them may be closed. A set that was not touched
 * here gets the correction made there.
 */
export function withUnsentOf(
  mine: Pick<StoredLive, "document" | "sent">,
  other: Pick<StoredLive, "document" | "sent">
): LiveDocument | null {
  const have = tickedMarks(mine.document);
  const known = new Set([...have, ...(mine.sent ?? []), ...(other.sent ?? [])]);
  const lacking = new Map(
    tickedSets(other.document)
      .filter(
        ({ exercise, set }) => !known.has(setMark(exercise.exerciseId, set))
      )
      .map(({ set }) => [set.key, set])
  );
  if (lacking.size === 0) {
    return null;
  }
  const merged = mergeLiveDocuments(mine.document, {
    ...other.document,
    exercises: other.document.exercises.map((exercise) => ({
      ...exercise,
      sets: exercise.sets.filter(({ key }) => lacking.has(key)),
    })),
  });
  const untouched = new Set(mine.sent);
  const document = {
    ...merged,
    exercises: merged.exercises.map((exercise) => ({
      ...exercise,
      sets: exercise.sets.map((set) => {
        const theirs = lacking.get(set.key);
        return theirs &&
          untouched.has(setMark(exercise.exerciseId, logged(set)))
          ? theirs
          : set;
      }),
    })),
  };
  const now = tickedMarks(document);
  return now.every((mark) => have.includes(mark)) ? null : document;
}

export type LiveFieldResult =
  | {
      ok: true;
      patch: Partial<
        Pick<LiveSet, "weightKg" | "reps" | "durationSec" | "distanceM">
      >;
    }
  | { ok: false };

/**
 * Read one live field. Plain digits in a time field are seconds. A value
 * that cannot be read, or that is over the workout limits, does not produce
 * a patch, so it never enters the document.
 */
export function readLiveField(
  column: LiveColumn,
  text: string,
  trackingType: ExerciseTrackingType,
  units: { weight: WeightUnit; distance: DistanceUnit }
): LiveFieldResult {
  const trimmed = text.trim();
  if (!trimmed) {
    if (column === "weight") {
      return { ok: true, patch: { weightKg: null } };
    }
    if (column === "reps") {
      return { ok: true, patch: { reps: null } };
    }
    if (column === "duration") {
      return { ok: true, patch: { durationSec: null } };
    }
    return { ok: true, patch: { distanceM: null } };
  }
  if (column === "weight") {
    const weightKg = kgStringForEnteredWeight(trimmed, units.weight);
    if (weightKg == null || Number(weightKg) > WORKOUT_LIMITS.weightKg) {
      return { ok: false };
    }
    return { ok: true, patch: { weightKg } };
  }
  if (column === "reps") {
    if (!/^\d+$/.test(trimmed)) {
      return { ok: false };
    }
    const reps = Number(trimmed);
    if (reps > WORKOUT_LIMITS.reps) {
      return { ok: false };
    }
    return { ok: true, patch: { reps } };
  }
  if (column === "duration") {
    const parsed = parseDurationInput(trimmed);
    if (parsed.ok) {
      if (
        parsed.seconds != null &&
        parsed.seconds > WORKOUT_LIMITS.setDurationSec
      ) {
        return { ok: false };
      }
      return { ok: true, patch: { durationSec: parsed.seconds } };
    }
    if (!/^\d+$/.test(trimmed)) {
      return { ok: false };
    }
    const seconds = Number(trimmed);
    if (seconds > WORKOUT_LIMITS.setDurationSec) {
      return { ok: false };
    }
    return { ok: true, patch: { durationSec: seconds } };
  }
  const meters =
    trackingType === "short_distance_weight"
      ? metersForCarryDistance(trimmed, units.distance)
      : metersForEnteredDistance(trimmed, units.distance);
  if (meters == null || meters > WORKOUT_LIMITS.setDistanceM) {
    return { ok: false };
  }
  return { ok: true, patch: { distanceM: meters } };
}

/** Why a typed value is not kept, in words, or null when it is. */
export function liveFieldProblem(
  column: LiveColumn,
  text: string,
  trackingType: ExerciseTrackingType,
  units: { weight: WeightUnit; distance: DistanceUnit }
): string | null {
  if (readLiveField(column, text, trackingType, units).ok) {
    return null;
  }
  if (column === "reps") {
    return "Enter reps as a whole number, like 8";
  }
  if (column === "duration") {
    return "Enter a time as mm:ss";
  }
  if (readTypedNumber(text) !== undefined) {
    return `That ${column} is too high`;
  }
  return column === "weight"
    ? plainNumberMessage("the weight", "100 or 22.5")
    : plainNumberMessage("the distance", "1500 or 5.2");
}

/** The first column whose draft cannot be stored. */
export function invalidLiveColumn(
  setKey: string,
  trackingType: ExerciseTrackingType,
  drafts: Readonly<Record<string, string | undefined>>,
  units: { weight: WeightUnit; distance: DistanceUnit }
): LiveColumn | null {
  for (const column of columnsFor(trackingType)) {
    const text = drafts[`${setKey}:${column}`];
    if (text == null) {
      continue;
    }
    if (!readLiveField(column, text, trackingType, units).ok) {
      return column;
    }
  }
  return null;
}

/** Keep the field the person is still editing. Drop every other draft. */
export function draftsAfterServerCopy(
  drafts: Readonly<Record<string, string>>,
  focusedKey: string | null
): Record<string, string> {
  if (focusedKey != null && Object.hasOwn(drafts, focusedKey)) {
    return { [focusedKey]: drafts[focusedKey] ?? "" };
  }
  return {};
}

export function liveSetCount(document: LiveDocument): number {
  return document.exercises.reduce(
    (count, exercise) => count + exercise.sets.length,
    0
  );
}

export function canAddLiveSet(
  document: LiveDocument,
  exerciseKey: string
): boolean {
  const exercise = document.exercises.find((item) => item.key === exerciseKey);
  if (!exercise) {
    return false;
  }
  return (
    exercise.sets.length < WORKOUT_LIMITS.setsPerExercise &&
    liveSetCount(document) < WORKOUT_LIMITS.setsTotal
  );
}

export function canAddLiveExercise(document: LiveDocument): boolean {
  return (
    document.exercises.length < WORKOUT_LIMITS.exercises &&
    liveSetCount(document) < WORKOUT_LIMITS.setsTotal
  );
}

const readMarks = (value: unknown): string[] | undefined =>
  Array.isArray(value) && value.every((mark) => typeof mark === "string")
    ? value
    : undefined;

export function readStoredLive(raw: string | null): StoredLive | null {
  if (!raw) {
    return null;
  }
  try {
    const parsed = JSON.parse(raw) as StoredLive;
    if (
      !parsed ||
      typeof parsed !== "object" ||
      typeof parsed.id !== "string"
    ) {
      return null;
    }
    return {
      ...parsed,
      sent: readMarks(parsed.sent),
      finishSent: readMarks(parsed.finishSent),
      // One that is too long is kept: the sets in it may be nowhere else.
      document: readDocument(softenStoredDocument(parsed.document), NO_LIMITS),
    };
  } catch {
    return null;
  }
}

/** One unreadable number becomes empty. The rest of the workout stays. */
function softenStoredDocument(data: unknown): unknown {
  if (!data || typeof data !== "object" || Array.isArray(data)) {
    return data;
  }
  const body = data as Record<string, unknown>;
  if (!Array.isArray(body.exercises)) {
    return data;
  }
  return {
    ...body,
    defaultRestSec: softenDefaultRest(body.defaultRestSec),
    rest: softenStoredRest(body.rest),
    exercises: body.exercises.map((entry) => {
      if (!entry || typeof entry !== "object" || Array.isArray(entry)) {
        return entry;
      }
      const exercise = entry as Record<string, unknown>;
      if (!Array.isArray(exercise.sets)) {
        return exercise;
      }
      return {
        ...exercise,
        sets: exercise.sets.map((set) => softenStoredSet(set)),
      };
    }),
  };
}

function softenDefaultRest(value: unknown): number | null {
  if (value == null || value === "") {
    return null;
  }
  if (
    typeof value === "number" &&
    Number.isInteger(value) &&
    value >= MIN_REST_SEC &&
    value <= MAX_REST_SEC
  ) {
    return value;
  }
  return null;
}

function softenStoredRest(data: unknown): unknown {
  if (!data || typeof data !== "object" || Array.isArray(data)) {
    return data;
  }
  const rest = { ...(data as Record<string, unknown>) };
  const key = rest.exerciseKey;
  if (typeof key !== "string" || key.length === 0 || key.length > KEY_LIMIT) {
    delete rest.exerciseKey;
  }
  if (rest.startedAt != null && rest.startedAt !== "") {
    try {
      readInstant(rest.startedAt);
    } catch {
      delete rest.startedAt;
    }
  }
  return rest;
}

function softenStoredSet(data: unknown): unknown {
  if (!data || typeof data !== "object" || Array.isArray(data)) {
    return data;
  }
  const set = data as Record<string, unknown>;
  return {
    ...set,
    weightKg: softenWeight(set.weightKg),
    reps: softenInt(set.reps, WORKOUT_LIMITS.reps),
    durationSec: softenInt(set.durationSec, WORKOUT_LIMITS.setDurationSec),
    distanceM: softenInt(set.distanceM, WORKOUT_LIMITS.setDistanceM),
    plan: softenStoredPlan(set.plan),
  };
}

function softenStoredPlan(data: unknown): unknown {
  if (!data || typeof data !== "object" || Array.isArray(data)) {
    return data;
  }
  const plan = data as Record<string, unknown>;
  return {
    ...plan,
    weightKg: softenWeight(plan.weightKg),
    reps: softenInt(plan.reps, WORKOUT_LIMITS.reps),
    durationSec: softenInt(plan.durationSec, WORKOUT_LIMITS.setDurationSec),
    distanceM: softenInt(plan.distanceM, WORKOUT_LIMITS.setDistanceM),
  };
}

function softenWeight(value: unknown): string | null {
  try {
    return readWeight(value);
  } catch {
    return null;
  }
}

function softenInt(value: unknown, max: number): number | null {
  try {
    return readOptionalInt(value, max);
  } catch {
    return null;
  }
}
