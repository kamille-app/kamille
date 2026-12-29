import { readLiveDocument, type LiveWorkoutView } from "./live-workout";
import { isoDateTime, type, uuid } from "@/lib/validation";

// A ready page with no workout can POST immediately for ?start or ?routine.
// A generic 404 from a router or proxy must never authorize that transition.
export const noLiveWorkout = type({
  "+": "reject",
  error: "'Workout not found'",
});

const previousSet = type({
  setType: "string | null",
  weightKg: "string | null",
  reps: "number | null",
  durationSec: "number | null",
  distanceM: "number | null",
});

const liveWorkout = type({
  "+": "reject",
  id: uuid,
  activityId: uuid,
  version: "number.integer >= 1",
  title: "1 <= string <= 200",
  notes: "string | null",
  startedAt: isoDateTime,
  routineId: uuid.or("null"),
  document: {
    exercises: "unknown[]",
    rest: "object | null",
    notice: "string | null",
  },
  previous: { "[string]": previousSet.array() },
  bests: {
    "[string]": {
      estimatedOneRepMaxKg: "number | null",
      heaviestWeightKg: "number | null",
    },
  },
});

export function readLiveWorkoutResponse(body: unknown): LiveWorkoutView | null {
  if (
    !liveWorkout.allows(body) ||
    Array.isArray(body.previous) ||
    Array.isArray(body.bests)
  ) {
    return null;
  }
  try {
    // Apply the same exercise, set and rest validation as the website service.
    return { ...body, document: readLiveDocument(body.document) };
  } catch {
    return null;
  }
}
