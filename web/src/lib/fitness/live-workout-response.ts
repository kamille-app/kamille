import {
  anything,
  type Check,
  fields,
  instant,
  listOf,
  mapOf,
  number,
  object,
  oneOf,
  onlyFields,
  orNull,
  text,
  uuid,
} from "@/lib/http/shape";
import { readLiveDocument, type LiveWorkoutView } from "./live-workout";

// A ready page with no workout can POST immediately for ?start or ?routine.
// A generic 404 from a router or proxy must never authorize that transition.
export const isNoLiveWorkout = onlyFields({
  error: oneOf("Workout not found"),
});

const version: Check<number> = (value): value is number =>
  number(value) && Number.isInteger(value) && value >= 1;
const title: Check<string> = (value): value is string =>
  text(value) && value.length >= 1 && value.length <= 200;

const previousSet = fields({
  setType: orNull(text),
  weightKg: orNull(text),
  reps: orNull(number),
  durationSec: orNull(number),
  distanceM: orNull(number),
});

export const isLiveWorkout = onlyFields({
  id: uuid,
  activityId: uuid,
  version,
  title,
  notes: orNull(text),
  startedAt: instant,
  routineId: orNull(uuid),
  document: fields({
    exercises: listOf(anything),
    rest: orNull(object),
    notice: orNull(text),
  }),
  previous: mapOf(listOf(previousSet)),
  bests: mapOf(
    fields({
      estimatedOneRepMaxKg: orNull(number),
      heaviestWeightKg: orNull(number),
    })
  ),
});

export function readLiveWorkoutResponse(body: unknown): LiveWorkoutView | null {
  if (!isLiveWorkout(body)) {
    return null;
  }
  try {
    // Apply the same exercise, set and rest validation as the website service.
    return { ...body, document: readLiveDocument(body.document) };
  } catch {
    return null;
  }
}
