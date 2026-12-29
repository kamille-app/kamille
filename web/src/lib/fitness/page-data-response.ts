import { activitySport, isoDateTime, type, uuid } from "@/lib/validation";
import { EXERCISE_TRACKING_TYPES } from "./exercise-vocabulary";

const instant = isoDateTime.or("null");
const record = type({
  valueKg: "number",
  weightKg: "number",
  reps: "number | null",
  activityId: uuid,
  performedAt: instant,
}).or("null");

const session = {
  title: "string | null",
  performedAt: instant,
  volumeKg: "number",
} as const;

const exercise = type({
  name: "string",
  estimatedOneRepMax: record,
  heaviestWeight: record,
  bestSetVolume: record,
  volumeSeries: type({
    ...session,
    activityId: uuid,
    heaviestWeightKg: "number | null",
    estimatedOneRepMaxKg: "number | null",
  }).array(),
  workouts: type({ ...session, id: uuid, setCount: "number" }).array(),
});

const trackingType = type.enumerated(...EXERCISE_TRACKING_TYPES).or("null");
const setFields = {
  setType: "string | null",
  weightKg: "string | number | null",
  reps: "number | null",
  durationSec: "number | null",
  distanceM: "number | null",
} as const;

const routine = type({
  id: uuid,
  name: "string | null",
  notes: "string | null",
  providerSlug: "string | null",
  readOnly: "boolean",
  exercises: type({
    exerciseId: "string | null",
    name: "string",
    trackingType,
    restSeconds: "number | null",
    notes: "string | null",
    supersetId: "number | null",
    sets: type({
      ...setFields,
      repRangeStart: "number | null",
      repRangeEnd: "number | null",
    }).array(),
  }).array(),
});

const strava = type({
  providerActivityId: "string",
  photos: type({
    id: "string",
    url: "string",
    width: "number | null",
    height: "number | null",
    isPrimary: "boolean",
    orderIndex: "number",
  }).array(),
  comments: type({
    id: "string",
    text: "string",
    authorId: "string | null",
    authorName: "string | null",
    createdAt: instant,
  }).array(),
  kudos: type({
    id: "string",
    athleteId: "string | null",
    athleteName: "string | null",
  }).array(),
});

const workout = type({
  activity: {
    id: uuid,
    source: "'manual' | 'integration'",
    providerSlug: "string | null",
    sport: activitySport,
    title: "string | null",
    notes: "string | null",
    visibility: "'public' | 'followers' | 'private'",
    startTime: instant,
    startTimeUtc: instant,
    endTime: instant,
    createdAt: isoDateTime,
    durationSec: "number | null",
    distanceM: "number | null",
    elevationGainM: "number | null",
    caloriesKcal: "number | null",
    avgHr: "number | null",
    maxHr: "number | null",
    routePolyline: "string | null",
    routeMapPolyline: "string | null",
    elevationProfile: type({
      hasDistance: "boolean",
      samples: type({ distanceM: "number", elevationM: "number" }).array(),
    }).or("null"),
  },
  sets: type({
    ...setFields,
    exerciseId: "string | null",
    exerciseName: "string",
    trackingType,
    notes: "string | null",
    orderIndex: "number",
  }).array(),
  setsCount: "number",
  volumeKg: "number",
  strava: strava.or("null"),
  whoop: type({ recoveryScore: "number | null", strain: "number | null" }).or(
    "null"
  ),
  hevy: type({
    state: "string",
    headline: "string",
    reason: "string | null",
    hevyCopy: "boolean",
    retry: "boolean",
  }).or("null"),
});

export type PageRequest =
  | { page: "exercise"; name: string }
  | { page: "routine" | "workout"; id: string };

// Editors save to the route ID. Never populate a draft from a different record.
export function matchesPage(body: unknown, request: PageRequest): boolean {
  switch (request.page) {
    case "exercise":
      return exercise.allows(body) && body.name === request.name;
    case "routine":
      return (
        routine.allows(body) &&
        body.id.toLowerCase() === request.id.toLowerCase()
      );
    case "workout":
      return (
        workout.allows(body) &&
        body.activity.id.toLowerCase() === request.id.toLowerCase()
      );
  }
}
