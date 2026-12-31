import { expect, it } from "vitest";
import { activitySport, isoDateTime, type, uuid } from "@/lib/validation";
import { expectSameAnswers, wordsIn } from "@/test/altered-answers";
import { EXERCISE_TRACKING_TYPES } from "./exercise-vocabulary";
import { isLiveWorkout, isNoLiveWorkout } from "./live-workout-response";
import {
  isExercise,
  isRoutine,
  isWorkout,
  WORKOUT_WORDS,
} from "./page-data-response";

// The rules that the checks in the two files stand in for, as they were
// written for the validation library.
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

const noLiveWorkout = type({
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

const id = "11111111-1111-4111-8111-111111111111";
const at = "2026-05-01T09:30:00.000Z";
const best = {
  valueKg: 80,
  weightKg: 60,
  reps: 10,
  activityId: id,
  performedAt: at,
};
const set = {
  setType: "normal",
  weightKg: "60.00",
  reps: 10,
  durationSec: 30,
  distanceM: 20,
};

it("tries every word that the rules name", () => {
  expect(wordsIn(workout.json)).toEqual(
    expect.arrayContaining([
      ...["manual", "integration", "run", "ride", "walk", "hike", "strength"],
      ...["other", "public", "followers", "private"],
      ...EXERCISE_TRACKING_TYPES,
    ])
  );
  expect(wordsIn(routine.json)).toEqual(
    expect.arrayContaining([...EXERCISE_TRACKING_TYPES])
  );
  expect(wordsIn(noLiveWorkout.json)).toEqual(["Workout not found"]);
});

it("reads an exercise as the validation library would", () => {
  expectSameAnswers(isExercise, exercise, {
    name: "Bench press",
    estimatedOneRepMax: best,
    heaviestWeight: best,
    bestSetVolume: best,
    volumeSeries: [
      {
        title: "Morning",
        performedAt: at,
        volumeKg: 600,
        activityId: id,
        heaviestWeightKg: 60,
        estimatedOneRepMaxKg: 80,
      },
    ],
    workouts: [
      { title: "Morning", performedAt: at, volumeKg: 600, id, setCount: 1 },
    ],
  });
});

it("reads a routine as the validation library would", () => {
  expectSameAnswers(isRoutine, routine, {
    id,
    name: "Push",
    notes: "Slowly",
    providerSlug: "hevy",
    readOnly: false,
    exercises: [
      {
        exerciseId: id,
        name: "Bench press",
        trackingType: "weight_reps",
        restSeconds: 90,
        notes: "Slowly",
        supersetId: 1,
        sets: [{ ...set, repRangeStart: 8, repRangeEnd: 12 }],
      },
    ],
  });
});

it("reads a workout as the validation library would", () => {
  expectSameAnswers(
    isWorkout,
    workout,
    {
      activity: {
        id,
        source: "manual",
        providerSlug: "strava",
        sport: "run",
        title: "Morning run",
        notes: "Warm",
        visibility: "private",
        startTime: at,
        startTimeUtc: at,
        endTime: at,
        createdAt: at,
        durationSec: 1800,
        distanceM: 5000,
        elevationGainM: 40,
        caloriesKcal: 300,
        avgHr: 140,
        maxHr: 165,
        routePolyline: "abc",
        routeMapPolyline: "abc",
        elevationProfile: {
          hasDistance: true,
          samples: [{ distanceM: 0, elevationM: 12 }],
        },
      },
      sets: [
        {
          ...set,
          exerciseId: id,
          exerciseName: "Bench press",
          trackingType: "weight_reps",
          notes: "Slowly",
          orderIndex: 0,
        },
      ],
      setsCount: 1,
      volumeKg: 600,
      strava: {
        providerActivityId: "1",
        photos: [
          {
            id: "1",
            url: "https://example.com/photo.jpg",
            width: 800,
            height: 600,
            isPrimary: true,
            orderIndex: 0,
          },
        ],
        comments: [
          {
            id: "1",
            text: "Nice",
            authorId: "2",
            authorName: "Ada",
            createdAt: at,
          },
        ],
        kudos: [{ id: "1", athleteId: "2", athleteName: "Ada" }],
      },
      whoop: { recoveryScore: 70, strain: 12.5 },
      hevy: {
        state: "sent",
        headline: "Sent to Hevy",
        reason: "Done",
        hevyCopy: false,
        retry: false,
      },
    },
    { words: Object.values(WORKOUT_WORDS).flat() }
  );
});

it("reads a live workout as the validation library would", () => {
  const rules = {
    json: liveWorkout.json,
    // The page refused lists for these two on top of the rules.
    allows: (body: unknown) =>
      liveWorkout.allows(body) &&
      !Array.isArray(body.previous) &&
      !Array.isArray(body.bests),
  };
  expectSameAnswers(
    isLiveWorkout,
    rules,
    {
      id,
      activityId: id,
      version: 1,
      title: "Morning",
      notes: "Warm",
      startedAt: at,
      routineId: id,
      document: {
        exercises: [{ key: "press" }],
        rest: { endsAt: at },
        notice: "Changed",
      },
      previous: { press: [set] },
      bests: { press: { estimatedOneRepMaxKg: 80, heaviestWeightKg: 60 } },
    },
    { free: ["document.exercises.", "document.rest."] }
  );
});

it("starts a workout only after the exact answer that there is none", () => {
  const none = { error: "Workout not found" };
  expectSameAnswers(isNoLiveWorkout, noLiveWorkout, none);
  expect(isNoLiveWorkout({ ...none, more: 1 })).toBe(false);
});
