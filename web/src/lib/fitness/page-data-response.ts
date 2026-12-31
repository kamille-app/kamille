import {
  fields,
  flag,
  instant,
  listOf,
  number,
  oneOf,
  orNull,
  text,
  uuid,
} from "@/lib/http/shape";
import { EXERCISE_TRACKING_TYPES } from "./exercise-vocabulary";

const record = orNull(
  fields({
    valueKg: number,
    weightKg: number,
    reps: orNull(number),
    activityId: uuid,
    performedAt: orNull(instant),
  })
);

const session = {
  title: orNull(text),
  performedAt: orNull(instant),
  volumeKg: number,
};

export const isExercise = fields({
  name: text,
  estimatedOneRepMax: record,
  heaviestWeight: record,
  bestSetVolume: record,
  volumeSeries: listOf(
    fields({
      ...session,
      activityId: uuid,
      heaviestWeightKg: orNull(number),
      estimatedOneRepMaxKg: orNull(number),
    })
  ),
  workouts: listOf(fields({ ...session, id: uuid, setCount: number })),
});

const trackingType = orNull(oneOf(...EXERCISE_TRACKING_TYPES));
const setFields = {
  setType: orNull(text),
  weightKg: (value: unknown): value is string | number | null =>
    value === null || text(value) || number(value),
  reps: orNull(number),
  durationSec: orNull(number),
  distanceM: orNull(number),
};

export const isRoutine = fields({
  id: uuid,
  name: orNull(text),
  notes: orNull(text),
  providerSlug: orNull(text),
  readOnly: flag,
  exercises: listOf(
    fields({
      exerciseId: orNull(text),
      name: text,
      trackingType,
      restSeconds: orNull(number),
      notes: orNull(text),
      supersetId: orNull(number),
      sets: listOf(
        fields({
          ...setFields,
          repRangeStart: orNull(number),
          repRangeEnd: orNull(number),
        })
      ),
    })
  ),
});

const strava = fields({
  providerActivityId: text,
  photos: listOf(
    fields({
      id: text,
      url: text,
      width: orNull(number),
      height: orNull(number),
      isPrimary: flag,
      orderIndex: number,
    })
  ),
  comments: listOf(
    fields({
      id: text,
      text,
      authorId: orNull(text),
      authorName: orNull(text),
      createdAt: orNull(instant),
    })
  ),
  kudos: listOf(
    fields({ id: text, athleteId: orNull(text), athleteName: orNull(text) })
  ),
});

export const WORKOUT_WORDS = {
  source: ["manual", "integration"],
  sport: ["run", "ride", "walk", "hike", "strength", "other"],
  visibility: ["public", "followers", "private"],
} as const;

export const isWorkout = fields({
  activity: fields({
    id: uuid,
    source: oneOf(...WORKOUT_WORDS.source),
    providerSlug: orNull(text),
    sport: oneOf(...WORKOUT_WORDS.sport),
    title: orNull(text),
    notes: orNull(text),
    visibility: oneOf(...WORKOUT_WORDS.visibility),
    startTime: orNull(instant),
    startTimeUtc: orNull(instant),
    endTime: orNull(instant),
    createdAt: instant,
    durationSec: orNull(number),
    distanceM: orNull(number),
    elevationGainM: orNull(number),
    caloriesKcal: orNull(number),
    avgHr: orNull(number),
    maxHr: orNull(number),
    routePolyline: orNull(text),
    routeMapPolyline: orNull(text),
    elevationProfile: orNull(
      fields({
        hasDistance: flag,
        samples: listOf(fields({ distanceM: number, elevationM: number })),
      })
    ),
  }),
  sets: listOf(
    fields({
      ...setFields,
      exerciseId: orNull(text),
      exerciseName: text,
      trackingType,
      notes: orNull(text),
      orderIndex: number,
    })
  ),
  setsCount: number,
  volumeKg: number,
  strava: orNull(strava),
  whoop: orNull(
    fields({ recoveryScore: orNull(number), strain: orNull(number) })
  ),
  hevy: orNull(
    fields({
      state: text,
      headline: text,
      reason: orNull(text),
      hevyCopy: flag,
      retry: flag,
    })
  ),
});

export type PageRequest =
  | { page: "exercise"; name: string }
  | { page: "routine" | "workout"; id: string };

// Editors save to the route ID. Never populate a draft from a different record.
export function matchesPage(body: unknown, request: PageRequest): boolean {
  switch (request.page) {
    case "exercise":
      return isExercise(body) && body.name === request.name;
    case "routine":
      return (
        isRoutine(body) && body.id.toLowerCase() === request.id.toLowerCase()
      );
    case "workout":
      return (
        isWorkout(body) &&
        body.activity.id.toLowerCase() === request.id.toLowerCase()
      );
  }
}
