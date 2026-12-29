/**
 * Sets of a live workout that another device finished first: the finished
 * workout offers them, and its edit form adds them.
 */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@/lib/auth/use-auth", () => ({
  useAuth: () => ({ user: { id: "sam" }, isLoading: false }),
}));
vi.mock("@tanstack/react-router", () => ({
  Link: ({
    children,
    search,
  }: {
    children: React.ReactNode;
    search?: object;
  }) => <a href={`?${JSON.stringify(search)}`}>{children}</a>,
  useNavigate: () => async () => {},
  useMatch: () => undefined,
  useRouter: () => ({ invalidate: async () => {} }),
  useBlocker: () => ({ status: "idle" }),
}));

import {
  LogWorkoutForm,
  type WorkoutPayload,
} from "@/components/fitness/LogWorkoutForm";
import { UnsentSets } from "@/components/fitness/UnsentSets";
import {
  emptyLiveSet,
  type LiveSet,
  tickedMarks,
} from "@/lib/fitness/live-workout";

const ACTIVITY = "22222222-2222-4222-8222-222222222222";
const LIVE = "11111111-1111-4111-8111-111111111111";
const KEY = `kamille.live-workout.v1:${LIVE}`;
const EXERCISE = {
  exerciseId: "33333333-3333-4333-8333-333333333333",
  trackingType: "weight_reps" as const,
};

const ticked = (key: string, weightKg: string): LiveSet => ({
  ...emptyLiveSet(key),
  weightKg,
  reps: 5,
  completed: true,
  completedAt: "2026-12-20T15:10:00.000Z",
});
const documentOf = (...sets: LiveSet[]) => ({
  exercises: [
    { ...EXERCISE, key: "ex", name: "Bench Press", restSeconds: null, sets },
  ],
  rest: null,
  notice: null,
});
/** What this browser kept. Without `sent` it is a copy from before. */
function keep(sets: LiveSet[], sent?: LiveSet[], values: object = {}) {
  localStorage.setItem(
    KEY,
    JSON.stringify({
      id: LIVE,
      activityId: ACTIVITY,
      version: 3,
      revision: 4,
      title: "Push",
      notes: null,
      startedAt: "2026-12-20T15:00:00.000Z",
      routineId: null,
      dirty: true,
      document: documentOf(...sets),
      sent: sent && tickedMarks(documentOf(...sent)),
      ...values,
    })
  );
}

const finished = (...weights: string[]): WorkoutPayload["sets"] =>
  weights.map((weightKg) => ({
    ...EXERCISE,
    exerciseName: "Bench Press",
    setType: null,
    reps: 5,
    weightKg,
    durationSec: null,
    distanceM: null,
  }));
const workout = (...weights: string[]): WorkoutPayload => ({
  activity: {
    source: "manual",
    providerSlug: null,
    sport: "strength",
    title: "Push",
    notes: null,
    durationSec: 3600,
    distanceM: null,
    avgHr: null,
    visibility: "followers",
    startTimeUtc: "2026-12-20T15:00:00.000Z",
  },
  sets: finished(...weights),
});

const patches: any[] = [];
let answer: () => Response;
beforeEach(() => {
  localStorage.clear();
  patches.length = 0;
  answer = () => Response.json({ id: ACTIVITY });
  vi.stubGlobal("fetch", async (input: string, init?: RequestInit) => {
    if (init?.method === "PATCH") {
      patches.push(JSON.parse(String(init.body)));
      return answer();
    }
    return input === "/api/fitness/preferences"
      ? Response.json({ fitnessWeightUnit: "kg", fitnessDistanceUnit: "km" })
      : new Response("{}", { status: 503 });
  });
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (page: React.ReactNode) =>
  render(
    <QueryClientProvider client={new QueryClient()}>{page}</QueryClientProvider>
  );
const banner = () =>
  screen.queryByRole("region", { name: "Sets that were not saved" });

describe("sets that were never sent, on the finished workout", () => {
  const first = ticked("a", "60.00");
  const second = ticked("b", "80.00");

  it("are listed, with a way to add them", () => {
    keep([first, second], [first]);
    show(<UnsentSets activityId={ACTIVITY} sets={finished("60.00")} />);
    expect(banner()).toHaveTextContent("1 set from this device may not be in");
    expect(banner()).toHaveTextContent(/Bench Press:.*80/);
    expect(banner()).not.toHaveTextContent("60");
    expect(screen.getByRole("link")).toHaveAttribute(
      "href",
      '?{"unsent":true}'
    );
    expect(localStorage.getItem(KEY)).not.toBeNull();
  });

  it("are deleted only when the person says so", () => {
    keep([first, second], [first]);
    show(<UnsentSets activityId={ACTIVITY} sets={finished("60.00")} />);
    fireEvent.click(screen.getByRole("button", { name: "Delete this set" }));
    expect(banner()).toBeNull();
    expect(localStorage.getItem(KEY)).toBeNull();
  });

  it("say when the same amounts are in it, from a lost answer or another device", () => {
    keep([first, ticked("b", "60.00")], [first]);
    show(
      <UnsentSets activityId={ACTIVITY} sets={finished("60.00", "60.00")} />
    );
    expect(banner()).toHaveTextContent("1 set");
    expect(banner()).toHaveTextContent(/60.*\(the same is in it already\)/);
  });

  it("do not take the set that was sent for one of the same", () => {
    keep([first, ticked("b", "60.00")], [first]);
    show(<UnsentSets activityId={ACTIVITY} sets={finished("60.00")} />);
    expect(banner()).toHaveTextContent("1 set");
    expect(banner()).not.toHaveTextContent("already");
  });

  it("say what is there of a set that was corrected", () => {
    keep([ticked("a", "62.50")], [first]);
    show(<UnsentSets activityId={ACTIVITY} sets={finished("60.00")} />);
    expect(banner()).toHaveTextContent(/62\.5.*\(in it as 60.*\)/);
  });

  it("are not deleted when another tab added to them meanwhile", () => {
    keep([first, second], [first]);
    show(<UnsentSets activityId={ACTIVITY} sets={finished("60.00")} />);
    keep([first, second, ticked("c", "90.00")], [first]);
    fireEvent.click(screen.getByRole("button", { name: "Delete this set" }));
    expect(localStorage.getItem(KEY)).not.toBeNull();
    expect(banner()).toHaveTextContent(/90/);
    fireEvent.click(screen.getByRole("button", { name: "Delete these sets" }));
    expect(localStorage.getItem(KEY)).toBeNull();
  });

  it("are not there after a finish from here that did arrive", () => {
    const all = [first, second];
    keep(all, [first], { finishSent: tickedMarks(documentOf(...all)) });
    show(
      <UnsentSets activityId={ACTIVITY} sets={finished("60.00", "80.00")} />
    );
    expect(banner()).toBeNull();
    expect(localStorage.getItem(KEY)).toBeNull();
  });

  it("are compared by amount in a copy from before", () => {
    keep([first, second]);
    show(<UnsentSets activityId={ACTIVITY} sets={finished("60.00")} />);
    expect(banner()).toHaveTextContent("1 set");
    expect(banner()).toHaveTextContent(/80/);
  });

  it("belong to their own workout only", () => {
    keep([first, second], [first]);
    show(<UnsentSets activityId={LIVE} sets={finished("60.00")} />);
    expect(banner()).toBeNull();
    expect(localStorage.getItem(KEY)).not.toBeNull();
  });
});

describe("sets that were never sent, in the edit form", () => {
  const save = () =>
    fireEvent.click(screen.getByRole("button", { name: "Save" }));

  it("are added to their exercise, and forgotten once saved", async () => {
    keep([ticked("a", "60.00"), ticked("b", "80.00")], [ticked("a", "60.00")]);
    show(
      <LogWorkoutForm
        addUnsent
        initial={workout("60.00")}
        workoutId={ACTIVITY}
      />
    );
    expect(await screen.findByRole("status")).toHaveTextContent(
      "1 set from this device is added or corrected below"
    );
    answer = () => Response.json({ error: "Try again." }, { status: 503 });
    save();
    await screen.findByText("Try again.");
    expect(localStorage.getItem(KEY)).not.toBeNull();

    answer = () => Response.json({ id: ACTIVITY });
    save();
    await waitFor(() => expect(localStorage.getItem(KEY)).toBeNull());
    expect(patches).toHaveLength(2);
    expect(patches[1].exercises).toMatchObject([
      {
        exerciseId: EXERCISE.exerciseId,
        sets: [
          { weightKg: "60.00", reps: 5 },
          { weightKg: "80.00", reps: 5 },
        ],
      },
    ]);
  });

  it("correct the set they were, and leave out what is there already", async () => {
    keep([ticked("a", "62.50"), ticked("b", "80.00")], [ticked("a", "60.00")]);
    show(
      <LogWorkoutForm
        addUnsent
        initial={workout("60.00", "80.00")}
        workoutId={ACTIVITY}
      />
    );
    const status = await screen.findByRole("status");
    expect(status).toHaveTextContent("1 set from this device was left out");
    save();
    await waitFor(() => expect(patches).toHaveLength(1));
    const weights = (patch: any) =>
      patch.exercises.flatMap(({ sets }: any) =>
        sets.map(({ weightKg }: any) => weightKg)
      );
    expect(weights(patches[0])).toEqual(["62.50", "80.00"]);
  });

  it("are added twice only when the person says so", async () => {
    keep([ticked("b", "80.00")], []);
    show(
      <LogWorkoutForm
        addUnsent
        initial={workout("80.00")}
        workoutId={ACTIVITY}
      />
    );
    fireEvent.click(await screen.findByRole("button", { name: "Add it too" }));
    save();
    await waitFor(() => expect(patches).toHaveLength(1));
    expect(patches[0].exercises[0].sets).toHaveLength(2);
  });

  it("leave an edit alone: a field keeps the focus when the page renders", async () => {
    const client = new QueryClient();
    const same = workout("60.00");
    const tree = () => (
      <QueryClientProvider client={client}>
        <LogWorkoutForm initial={same} workoutId={ACTIVITY} />
      </QueryClientProvider>
    );
    const page = render(tree());
    await screen.findByDisplayValue("Push");
    const fields = [...document.querySelectorAll("input")];
    expect(fields.some(({ value }) => value === "60")).toBe(true);
    for (const field of fields) {
      field.focus();
      page.rerender(tree());
      expect(document.activeElement).toBe(field);
    }
  });

  it("stay where they are when the workout is edited without them", async () => {
    keep([ticked("b", "80.00")], []);
    show(<LogWorkoutForm initial={workout("60.00")} workoutId={ACTIVITY} />);
    await screen.findByDisplayValue("Push");
    save();
    await waitFor(() => expect(patches).toHaveLength(1));
    expect(patches[0].exercises[0].sets).toHaveLength(1);
    expect(localStorage.getItem(KEY)).not.toBeNull();
  });

  it("can be sent with an exercise that has more than 30 sets", async () => {
    const thirtyOne = Array.from({ length: 31 }, () => "60.00");
    show(
      <LogWorkoutForm initial={workout(...thirtyOne)} workoutId={ACTIVITY} />
    );
    fireEvent.change(await screen.findByDisplayValue("Push"), {
      target: { value: "Renamed" },
    });
    save();
    await waitFor(() => expect(patches).toHaveLength(1));
    expect(patches[0].title).toBe("Renamed");
    expect(
      patches[0].exercises.map(({ sets }: { sets: unknown[] }) => sets.length)
    ).toEqual([30, 1]);
  });
});
