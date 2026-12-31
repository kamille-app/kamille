// @vitest-environment node
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { exerciseDetail } from "./exercise-records";
import { loadExercisePage } from "./exercise-page";
import { emptyLiveSet, EMPTY_BEST, type LiveWorkoutView } from "./live-workout";
import { loadLiveWorkoutPage } from "./live-workout-page";
import { loadWorkoutPage } from "./workout-page";
import { Route as Edit } from "@/routes/dashboard/fitness/log/$id";
import { Route as Routine } from "@/routes/dashboard/fitness/routines/$id";

vi.mock("@/lib/training-week/assemble", () => ({
  readBrowserTimeZone: () => "Etc/GMT+5",
}));
vi.mock("@/components/fitness/LogWorkoutForm", () => ({
  LogWorkoutForm: vi.fn(),
}));
vi.mock("@/components/fitness/RoutineForm", () => ({
  EditRoutineForm: vi.fn(),
}));

const id = "11111111-1111-4111-8111-111111111111";
const name = "Press + row / 50% & #2";
const started = "2026-05-01T09:30:00.000Z";
const set = {
  setType: null,
  reps: 5,
  weightKg: "25.00",
  distanceM: null,
  durationSec: null,
};
const exercise = exerciseDetail(
  [
    {
      ...set,
      exerciseName: name,
      activityId: id,
      activityTitle: null,
      performedAt: started,
    },
  ],
  name
)!;
const routine = {
  id,
  name: "Push",
  providerSlug: null,
  notes: null,
  readOnly: false,
  exercises: [
    {
      exerciseId: null,
      name,
      trackingType: null,
      restSeconds: 90,
      notes: null,
      supersetId: null,
      sets: [{ ...set, repRangeStart: null, repRangeEnd: null }],
    },
  ],
};
const workout = {
  activity: {
    id,
    source: "manual",
    providerSlug: null,
    sport: "strength",
    title: null,
    notes: null,
    visibility: "private",
    startTime: started,
    startTimeUtc: "2026-05-01T09:30:00Z",
    endTime: null,
    createdAt: started,
    durationSec: 600,
    distanceM: null,
    elevationGainM: null,
    caloriesKcal: null,
    avgHr: null,
    maxHr: null,
    routePolyline: null,
    routeMapPolyline: null,
    elevationProfile: null,
  },
  sets: [
    {
      ...set,
      exerciseId: null,
      exerciseName: name,
      trackingType: "weight_reps",
      notes: null,
      orderIndex: 0,
    },
  ],
  setsCount: 1,
  volumeKg: 125,
  strava: null,
  whoop: null,
  hevy: null,
};
const running: LiveWorkoutView = {
  id,
  activityId: "22222222-2222-4222-8222-222222222222",
  version: 1,
  title: "Morning session",
  notes: null,
  startedAt: "2026-05-01T09:30:00.000Z",
  routineId: null,
  document: {
    defaultRestSec: null,
    rest: null,
    notice: null,
    exercises: [
      {
        key: "press",
        exerciseId: "33333333-3333-4333-8333-333333333333",
        name: "Bench press",
        trackingType: "weight_reps",
        restSeconds: 90,
        sets: [emptyLiveSet("first")],
      },
    ],
  },
  previous: { press: [] },
  bests: { press: EMPTY_BEST },
};
const get = vi.fn<typeof fetch>();
const options = {
  mode: "same-origin",
  credentials: "same-origin",
  cache: "no-store",
  redirect: "error",
};
function edit(route: typeof Edit | typeof Routine) {
  const loader = route.options.loader as {
    handler: (ctx: { params: { id: string } }) => Promise<unknown>;
  };
  return loader.handler({ params: { id } });
}

beforeEach(() => {
  vi.stubGlobal("fetch", get);
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.resetAllMocks();
});

it("loads all five SPA pages over same-origin HTTP", async () => {
  get
    .mockResolvedValueOnce(Response.json(exercise))
    .mockResolvedValueOnce(Response.json(running))
    .mockResolvedValueOnce(Response.json(routine))
    .mockResolvedValueOnce(Response.json(workout))
    .mockResolvedValueOnce(Response.json(workout));
  expect(await loadExercisePage({ name })).toEqual(exercise);
  expect(await loadLiveWorkoutPage()).toEqual({
    state: "ready",
    workout: running,
  });
  expect(await edit(Routine)).toEqual({ state: "ready", routine });
  expect(await loadWorkoutPage({ id })).toEqual(workout);
  expect(await edit(Edit)).toEqual({ state: "ready", workout });
  expect(get.mock.calls).toEqual([
    [
      "/api/fitness/page-data/exercise?name=Press+%2B+row+%2F+50%25+%26+%232",
      options,
    ],
    ["/api/fitness/live", options],
    [`/api/fitness/page-data/routine?id=${id}`, options],
    [`/api/fitness/workouts/${id}?tz=Etc%2FGMT%2B5`, options],
    [`/api/fitness/workouts/${id}?tz=Etc%2FGMT%2B5`, options],
  ]);
});

it.each([
  { id },
  { ...routine, id: running.activityId },
  { ...routine, exercises: [null] },
  { ...routine, exercises: [{ ...routine.exercises[0], sets: null }] },
  { ...routine, exercises: [{ ...routine.exercises[0], sets: [{}] }] },
])(
  "keeps malformed or mismatched routines out of the editor %#",
  async (body) => {
    get.mockResolvedValueOnce(Response.json(body));
    expect(await edit(Routine)).toEqual({ state: "unavailable" });
  }
);

it("keeps imported workout details and optional data intact", async () => {
  const imported = {
    ...workout,
    activity: {
      ...workout.activity,
      source: "integration",
      providerSlug: "strava",
      sport: "run",
      elevationProfile: {
        hasDistance: true,
        samples: [{ distanceM: 0, elevationM: 12 }],
      },
    },
    sets: [],
    setsCount: 0,
    volumeKg: 0,
    strava: { providerActivityId: "123", photos: [], comments: [], kudos: [] },
    whoop: { strain: 9.1, recoveryScore: null },
  };
  get.mockResolvedValueOnce(Response.json(imported));
  expect(await loadWorkoutPage({ id })).toEqual(imported);
});

it.each([
  null,
  [],
  { error: "Upstream error" },
  { ...workout, activity: { id } },
  { ...workout, activity: { ...workout.activity, id: running.activityId } },
  { ...workout, sets: null },
  { ...workout, sets: [null] },
  { ...workout, sets: [{ ...workout.sets[0], exerciseName: {} }] },
])(
  "rejects malformed or mismatched workouts on both pages %#",
  async (body) => {
    get.mockImplementation(async () => Response.json(body));
    expect(await edit(Edit)).toEqual({ state: "unavailable" });
    await expect(loadWorkoutPage({ id })).rejects.toThrow(
      "Failed to fetch workout: 502"
    );
  }
);

it.each([
  { name },
  { ...exercise, name: "Squat" },
  { ...exercise, volumeSeries: [null] },
  { ...exercise, workouts: [{}] },
])("rejects malformed or mismatched exercise history %#", async (body) => {
  get.mockResolvedValueOnce(Response.json(body));
  await expect(loadExercisePage({ name })).rejects.toThrow(
    "Failed to fetch exercise: 502"
  );
});

it("keeps the original sign-in destinations for text 401 responses", async () => {
  get.mockImplementation(
    async () => new Response("Unauthorized", { status: 401 })
  );
  const signIn = (path: string) => ({
    options: { to: "/", search: { redirect: `/dashboard/fitness/${path}` } },
  });
  await expect(loadExercisePage({ name: "A/B" })).rejects.toMatchObject(
    signIn("exercises/A%2FB")
  );
  await expect(loadLiveWorkoutPage()).rejects.toMatchObject(signIn("live"));
  await expect(edit(Routine)).rejects.toMatchObject(signIn(`routines/${id}`));
  await expect(loadWorkoutPage({ id })).rejects.toMatchObject(
    signIn(`workouts/${id}`)
  );
  await expect(edit(Edit)).rejects.toMatchObject(signIn(`log/${id}`));
});

it("distinguishes a missing record, an empty live workout and forbidden access", async () => {
  get
    .mockResolvedValueOnce(
      Response.json({ error: "Workout not found" }, { status: 404 })
    )
    .mockImplementation(async () => Response.json({}, { status: 404 }));
  expect(await loadLiveWorkoutPage()).toEqual({
    state: "ready",
    workout: null,
  });
  expect(await edit(Edit)).toEqual({ state: "unavailable" });
  await expect(edit(Routine)).rejects.toMatchObject({ isNotFound: true });
  await expect(loadExercisePage({ name: "search" })).rejects.toMatchObject({
    isNotFound: true,
  });
  await expect(loadWorkoutPage({ id })).rejects.toMatchObject({
    isNotFound: true,
  });
  get.mockImplementation(async () => new Response(null, { status: 403 }));
  await expect(loadWorkoutPage({ id })).rejects.toMatchObject({
    options: { to: "/dashboard/fitness" },
  });
  await expect(loadExercisePage({ name: "press" })).rejects.toThrow(
    "Failed to fetch exercise: 403"
  );
});

it("does not start an empty workout on a failed fetch or malformed page response", async () => {
  get
    .mockRejectedValueOnce(new Error("offline"))
    .mockResolvedValueOnce(new Response("<html>"))
    .mockResolvedValueOnce(Response.json(null))
    .mockResolvedValueOnce(
      new Response("{", { headers: { "Content-Type": "application/json" } })
    )
    .mockResolvedValueOnce(Response.json({}, { status: 500 }));
  for (let i = 0; i < 4; i++) {
    expect(await loadLiveWorkoutPage()).toEqual({ state: "unavailable" });
  }
  expect(await edit(Routine)).toEqual({ state: "unavailable" });
});

it("leaves a missing file of the website to the error page", async () => {
  const missing = new TypeError(
    "Failed to fetch dynamically imported module: https://app.example.com/assets/a-abcd1234.js"
  );
  get.mockRejectedValue(missing);
  await expect(edit(Routine)).rejects.toBe(missing);
  await expect(loadLiveWorkoutPage()).rejects.toBe(missing);
});

it.each([
  { id },
  { ...running, id: "invalid" },
  { ...running, version: 0 },
  { ...running, startedAt: "yesterday" },
  { ...running, document: { ...running.document, exercises: [{}] } },
  { ...running, previous: { press: [null] } },
  { ...running, bests: [] },
  { ...running, error: "Bad gateway" },
])("rejects malformed live workout data %#", async (body) => {
  get.mockResolvedValueOnce(Response.json(body));
  expect(await loadLiveWorkoutPage()).toEqual({ state: "unavailable" });
});
