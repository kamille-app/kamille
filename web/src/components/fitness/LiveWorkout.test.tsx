import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { forwardRef } from "react";
import { Toaster, toast } from "sonner";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { LiveWorkout } from "@/components/fitness/LiveWorkout";
import {
  type LiveDocument,
  type LiveWorkoutView,
  type LiveSet,
  readLiveDocument,
  tickedMarks,
  unsentSets,
} from "@/lib/fitness/live-workout";

const calls = vi.hoisted(() => [] as string[]);

const RILEY = { id: "user-1", name: "Riley", email: "riley@example.com" };
const viewer = vi.hoisted(() => ({
  user: null as { id: string } | null,
  isLoading: false,
}));
vi.mock("@/lib/auth/use-auth", () => ({ useAuth: () => viewer }));
beforeEach(() => {
  viewer.user = RILEY;
});

vi.mock("@tanstack/react-router", () => ({
  Link: forwardRef<
    HTMLAnchorElement,
    { children?: React.ReactNode; to?: string }
  >(function Link({ children, to, ...props }, ref) {
    return (
      <a href={typeof to === "string" ? to : "#"} ref={ref} {...props}>
        {children}
      </a>
    );
  }),
  useNavigate: () => async () => {
    calls.push("navigate");
  },
  useMatch: () => undefined,
  useRouter: () => ({
    invalidate: async () => {
      calls.push("invalidate");
    },
  }),
}));

const resumed: LiveWorkoutView = {
  id: "11111111-1111-4111-8111-111111111111",
  activityId: "22222222-2222-4222-8222-222222222222",
  version: 3,
  title: "Push",
  notes: null,
  startedAt: new Date().toISOString(),
  routineId: null,
  document: {
    exercises: [
      {
        key: "ex",
        exerciseId: "33333333-3333-4333-8333-333333333333",
        name: "Bench Press",
        trackingType: "weight_reps",
        restSeconds: null,
        sets: [
          {
            key: "set",
            setType: null,
            weightKg: "60.00",
            reps: 8,
            durationSec: null,
            distanceM: null,
            completed: true,
            completedAt: new Date().toISOString(),
            plan: {
              weightKg: null,
              reps: null,
              durationSec: null,
              distanceM: null,
            },
          },
        ],
      },
    ],
    rest: null,
    notice: null,
  },
  previous: {},
  bests: {},
};

describe("LiveWorkout finish from a resumed workout", () => {
  afterEach(() => {
    calls.length = 0;
    vi.unstubAllGlobals();
  });

  it("leaves the page before the loader is refreshed", async () => {
    window.matchMedia = (query: string) =>
      ({
        matches: false,
        media: query,
        addEventListener: () => {},
        removeEventListener: () => {},
        addListener: () => {},
        removeListener: () => {},
        dispatchEvent: () => false,
      }) as unknown as MediaQueryList;
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    vi.spyOn(queryClient, "invalidateQueries").mockImplementation(async () => {
      calls.push("queries");
    });
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo, init?: RequestInit) => {
        const url = String(input);
        if (url.includes("/finish") && init?.method === "POST") {
          return Response.json({ id: "activity-finished" });
        }
        return Response.json({
          fitnessWeightUnit: "kg",
          fitnessDistanceUnit: "km",
          fitnessElevationUnit: "m",
          saved: {
            fitnessWeightUnit: true,
            fitnessDistanceUnit: true,
            fitnessElevationUnit: true,
          },
        });
      })
    );

    render(
      <QueryClientProvider client={queryClient}>
        <LiveWorkout initial={resumed} />
      </QueryClientProvider>
    );

    fireEvent.click(screen.getByRole("button", { name: "Finish" }));
    fireEvent.click(
      await screen.findByRole("button", { name: "Save workout" })
    );

    await waitFor(() => {
      expect(calls).toContain("invalidate");
    });
    expect(calls[0]).toBe("navigate");
    expect(calls.indexOf("navigate")).toBeLessThan(calls.indexOf("queries"));
    expect(calls.indexOf("queries")).toBeLessThan(calls.indexOf("invalidate"));
    expect(
      screen.getByRole("heading", { name: "Push", hidden: true })
    ).toBeTruthy();
    expect(screen.queryByText("No workout in progress")).toBeNull();
  });
});

function liveSet(key: string, completed = false) {
  return {
    key,
    setType: null,
    weightKg: "20.00",
    reps: 8,
    durationSec: null,
    distanceM: null,
    completed,
    completedAt: completed ? new Date().toISOString() : null,
    plan: {
      weightKg: null,
      reps: null,
      durationSec: null,
      distanceM: null,
    },
  };
}

function workoutView(
  exercises: LiveWorkoutView["document"]["exercises"],
  rest: LiveWorkoutView["document"]["rest"]
): LiveWorkoutView {
  return {
    ...resumed,
    document: { exercises, rest, notice: null },
  };
}

describe("a weight that cannot be read", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    // What was typed is kept here for this workout.
    window.localStorage.clear();
  });

  it("is not kept, and the page says how to write it", async () => {
    window.matchMedia = () =>
      ({
        matches: false,
        addEventListener: () => {},
        removeEventListener: () => {},
      }) as unknown as MediaQueryList;
    vi.stubGlobal("fetch", async () =>
      Response.json({
        fitnessWeightUnit: "kg",
        fitnessDistanceUnit: "km",
        fitnessElevationUnit: "m",
        saved: {
          fitnessWeightUnit: true,
          fitnessDistanceUnit: true,
          fitnessElevationUnit: true,
        },
      })
    );
    render(
      <QueryClientProvider client={new QueryClient()}>
        <LiveWorkout initial={resumed} />
      </QueryClientProvider>
    );
    const weight = screen.getByLabelText(/^Bench Press set 1 kg$/i);
    await waitFor(() => expect(weight).toBeEnabled());
    const type = (value: string) =>
      fireEvent.change(weight, { target: { value } });
    type("1,500");
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Set 1 isn't saved. Enter the weight as a plain number, like 100 or 22.5."
    );
    type("99999");
    expect(screen.getByRole("alert")).toHaveTextContent(
      "That weight is too high"
    );
    type("62,5");
    expect(screen.queryByRole("alert")).toBeNull();
  });
});

describe("LiveWorkout rest timer", () => {
  const posts: unknown[] = [];

  afterEach(() => {
    posts.length = 0;
    localStorage.clear();
    vi.unstubAllGlobals();
  });

  function renderWorkout(view: LiveWorkoutView) {
    Element.prototype.hasPointerCapture ??= () => false;
    Element.prototype.setPointerCapture ??= () => undefined;
    Element.prototype.releasePointerCapture ??= () => undefined;
    Element.prototype.scrollIntoView ??= () => undefined;
    window.matchMedia = (query: string) =>
      ({
        matches: false,
        media: query,
        addEventListener: () => {},
        removeEventListener: () => {},
        addListener: () => {},
        removeListener: () => {},
        dispatchEvent: () => false,
      }) as unknown as MediaQueryList;
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        if (init?.method === "POST" && String(input).includes("/preferences")) {
          posts.push(JSON.parse(String(init.body)));
        }
        return Response.json({
          fitnessWeightUnit: "kg",
          fitnessDistanceUnit: "km",
          fitnessElevationUnit: "m",
          fitnessRestSeconds: null,
          saved: {
            fitnessWeightUnit: true,
            fitnessDistanceUnit: true,
            fitnessElevationUnit: true,
          },
          workout: { version: 4, previous: {}, bests: {} },
        });
      })
    );
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    render(
      <QueryClientProvider client={queryClient}>
        <LiveWorkout initial={view} />
      </QueryClientProvider>
    );
  }

  it("opens from the clock, saves a new length, and cancel leaves it", async () => {
    const started = Date.now() - 70_000;
    renderWorkout(
      workoutView(
        [
          {
            key: "ex",
            exerciseId: "33333333-3333-4333-8333-333333333333",
            name: "Bench Press",
            trackingType: "weight_reps",
            restSeconds: null,
            sets: [liveSet("set", true)],
          },
        ],
        {
          endsAt: new Date(started + 120_000).toISOString(),
          durationSec: 120,
          exerciseKey: "ex",
          startedAt: new Date(started).toISOString(),
        }
      )
    );

    fireEvent.click(screen.getByRole("button", { name: "-15s" }));
    expect(screen.queryByRole("heading", { name: "Rest timer" })).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Rest timer" }));
    expect(await screen.findByText("Used for all your rests")).toBeTruthy();
    fireEvent.change(screen.getByRole("textbox", { name: "Minutes" }), {
      target: { value: "0" },
    });
    fireEvent.change(screen.getByRole("textbox", { name: "Seconds" }), {
      target: { value: "05" },
    });
    expect(screen.getByRole("alert").textContent).toMatch(/0:15/);
    expect(
      (screen.getByRole("button", { name: "Save" }) as HTMLButtonElement)
        .disabled
    ).toBe(true);

    fireEvent.click(screen.getByRole("button", { name: "5:00" }));
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("heading", { name: "Rest timer" })).toBeNull();
    expect(screen.getByText(/\/\s*2:00/)).toBeTruthy();
    expect(posts).toEqual([]);

    fireEvent.click(screen.getByRole("button", { name: "Rest timer" }));
    fireEvent.click(await screen.findByRole("button", { name: "3:00" }));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => {
      expect(screen.getByText(/\/\s*3:00/)).toBeTruthy();
    });
    expect(posts).toEqual([{ fitnessRestSeconds: 180 }]);
  });

  it("keeps a routine rest on that exercise for this workout", async () => {
    renderWorkout(
      workoutView(
        [
          {
            key: "fly",
            exerciseId: "33333333-3333-4333-8333-333333333333",
            name: "Cable Fly",
            trackingType: "weight_reps",
            restSeconds: 90,
            sets: [liveSet("fly-set")],
          },
          {
            key: "squat",
            exerciseId: "44444444-4444-4444-8444-444444444444",
            name: "Squat",
            trackingType: "weight_reps",
            restSeconds: null,
            sets: [liveSet("squat-set")],
          },
        ],
        null
      )
    );

    const menu = await openExerciseMenu("Cable Fly");
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Rest timer" }));
    expect(
      await screen.findByText("Used for this exercise in this workout")
    ).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "3:00" }));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    const checks = screen.getAllByRole("button", { name: "Mark set complete" });
    fireEvent.click(checks[0]!);
    await waitFor(() => {
      expect(screen.getByText(/\/\s*3:00/)).toBeTruthy();
    });
    expect(posts).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "Skip" }));
    fireEvent.click(
      screen.getAllByRole("button", { name: "Mark set complete" })[0]!
    );
    await waitFor(() => {
      expect(screen.getByText(/\/\s*2:00/)).toBeTruthy();
    });
    expect(posts).toEqual([]);
  });
});

async function openExerciseMenu(name: string) {
  const trigger = screen.getByRole("button", { name: `Options for ${name}` });
  fireEvent.pointerDown(trigger, {
    button: 0,
    ctrlKey: false,
    pointerType: "mouse",
  });
  fireEvent.click(trigger);
  return screen.findByRole("menu");
}

/** The units answer; nothing else gets through. */
const onlyUnits = async (input: string) =>
  input === "/api/fitness/preferences"
    ? Response.json({ fitnessWeightUnit: "kg", fitnessDistanceUnit: "km" })
    : new Response("{}", { status: 503 });

describe("LiveWorkout sets not saved yet", () => {
  const OLD_KEY = "kamille.live-workout.v1";
  const sams = resumed;
  const alexs: LiveWorkoutView = {
    ...resumed,
    id: "44444444-4444-4444-8444-444444444444",
    activityId: "55555555-5555-4555-8555-555555555555",
  };
  const copyOf = (workout: LiveWorkoutView, weightKg: string) =>
    JSON.stringify({
      ...workout,
      revision: 2,
      dirty: true,
      document: {
        ...workout.document,
        exercises: workout.document.exercises.map((exercise) => ({
          ...exercise,
          sets: exercise.sets.map((set) => ({ ...set, weightKg })),
        })),
      },
    });

  beforeEach(() => {
    localStorage.clear();
    window.matchMedia = (query: string) =>
      ({
        matches: false,
        media: query,
        addEventListener: () => {},
        removeEventListener: () => {},
      }) as unknown as MediaQueryList;
    vi.stubGlobal("fetch", onlyUnits);
  });
  afterEach(() => {
    cleanup();
    localStorage.clear();
    vi.unstubAllGlobals();
  });

  /** Opens a workout as the server has it. */
  async function open(workout: LiveWorkoutView) {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <LiveWorkout initial={workout} />
      </QueryClientProvider>
    );
    const weight = () =>
      document.querySelector<HTMLInputElement>(
        '[data-draft-key="set:weight"]'
      )!;
    await waitFor(() => expect(weight()).toBeEnabled());
    return weight;
  }

  it("survive the next account's workout in the same browser", async () => {
    let weight = await open(sams);
    fireEvent.change(weight(), { target: { value: "72.5" } });
    cleanup();

    weight = await open(alexs);
    expect(weight().value).toBe("60");
    fireEvent.change(weight(), { target: { value: "40" } });
    cleanup();

    weight = await open(sams);
    await waitFor(() => expect(weight().value).toBe("72.5"));
    cleanup();
    weight = await open(alexs);
    await waitFor(() => expect(weight().value).toBe("40"));
  });

  it("are taken over from the old place only by their own workout", async () => {
    localStorage.setItem(OLD_KEY, copyOf(sams, "72.50"));
    let weight = await open(alexs);
    fireEvent.change(weight(), { target: { value: "40" } });
    cleanup();
    expect(localStorage.getItem(OLD_KEY)).toBe(copyOf(sams, "72.50"));

    weight = await open(sams);
    await waitFor(() => expect(weight().value).toBe("72.5"));
    expect(localStorage.getItem(OLD_KEY)).toBeNull();
    cleanup();
    weight = await open(sams);
    await waitFor(() => expect(weight().value).toBe("72.5"));
  });

  it("prefer the newer copy when an old tab still writes the old place", async () => {
    await open(sams);
    fireEvent.change(document.querySelector('[data-draft-key="set:weight"]')!, {
      target: { value: "70" },
    });
    cleanup();
    localStorage.setItem(
      OLD_KEY,
      JSON.stringify({ ...JSON.parse(copyOf(sams, "80.00")), revision: 9 })
    );
    let weight = await open(sams);
    await waitFor(() => expect(weight().value).toBe("80"));
    cleanup();
    // An older one there does not win.
    localStorage.setItem(
      OLD_KEY,
      JSON.stringify({ ...JSON.parse(copyOf(sams, "50.00")), revision: 1 })
    );
    weight = await open(sams);
    await waitFor(() => expect(weight().value).toBe("80"));
    expect(localStorage.getItem(OLD_KEY)).toBeNull();
  });

  it("stay when the server knows no such workout for who is signed in", async () => {
    // Alex signed in elsewhere; this tab still has Sam's workout open.
    vi.stubGlobal("fetch", async (input: string) =>
      input.startsWith("/api/fitness/live/")
        ? Response.json({ error: "Workout not found" }, { status: 404 })
        : onlyUnits(input)
    );
    let weight = await open(sams);
    fireEvent.change(weight(), { target: { value: "72.5" } });
    await screen.findByText(/finished or discarded on another device/);
    // Coming back to the tab asks again, with nothing left to send.
    fireEvent(document, new Event("visibilitychange"));
    await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
    cleanup();
    weight = await open(sams);
    await waitFor(() => expect(weight().value).toBe("72.5"));
  });

  it("stay when another account presses Discard", async () => {
    vi.stubGlobal("fetch", async (input: string) =>
      input.startsWith("/api/fitness/live/")
        ? Response.json({ error: "Workout not found" }, { status: 404 })
        : onlyUnits(input)
    );
    let weight = await open(sams);
    fireEvent.change(weight(), { target: { value: "72.5" } });
    fireEvent.click(screen.getByRole("button", { name: /^Discard/ }));
    fireEvent.click(
      within(await screen.findByRole("dialog")).getByRole("button", {
        name: "Discard",
      })
    );
    await waitFor(() => expect(calls).toContain("navigate"));
    cleanup();
    weight = await open(sams);
    await waitFor(() => expect(weight().value).toBe("72.5"));
  });

  it("stay when both devices have more sets of an exercise than fit", async () => {
    const [exercise] = resumed.document.exercises;
    const withSets = (keys: string[]): LiveDocument => ({
      ...resumed.document,
      exercises: [
        {
          ...exercise!,
          sets: keys.map((key) => ({ ...exercise!.sets[0]!, key })),
        },
      ],
    });
    const names = (name: string, count: number) =>
      Array.from({ length: count }, (_, index) => `${name}-${index}`);
    const here = ["set", ...names("here", 14)];
    const server = { ...sams, document: withSets(names("there", 16)) };
    localStorage.setItem(
      `${OLD_KEY}:${sams.id}`,
      JSON.stringify({
        ...sams,
        version: sams.version - 1,
        revision: 2,
        dirty: true,
        document: withSets(here),
      })
    );
    const sent: LiveDocument[] = [];
    vi.stubGlobal("fetch", async (input: string, init?: RequestInit) => {
      if (init?.method === "PATCH") {
        sent.push(JSON.parse(String(init.body)).document);
      }
      return onlyUnits(input);
    });
    const rows = () => document.querySelectorAll("[data-set-row]").length;

    render(
      <QueryClientProvider client={new QueryClient()}>
        <LiveWorkout initial={server} />
      </QueryClientProvider>
    );
    await waitFor(() => expect(rows()).toBe(31));
    const weight = () =>
      document.querySelector<HTMLInputElement>(
        '[data-draft-key="set:weight"]'
      )!;
    await waitFor(() => expect(weight()).toBeEnabled());
    fireEvent.change(weight(), { target: { value: "72.5" } });
    await waitFor(() => expect(sent.length).toBeGreaterThan(0));
    cleanup();

    // The page is loaded again before anything could be saved.
    render(
      <QueryClientProvider client={new QueryClient()}>
        <LiveWorkout initial={server} />
      </QueryClientProvider>
    );
    await waitFor(() => expect(weight()?.value).toBe("72.5"));
    expect(rows()).toBe(31);
    // What it sends is a workout that can be saved.
    const last = readLiveDocument(sent.at(-1));
    expect(last.exercises.map(({ sets }) => sets.length)).toEqual([30, 1]);
  });

  it("a copy with nothing unsent goes 30 days after the workout began", async () => {
    const begun = (days: number) =>
      new Date(Date.now() - days * 86_400_000).toISOString();
    const copy = (id: string, days: number, dirty = false) =>
      localStorage.setItem(
        `${OLD_KEY}:${id}`,
        JSON.stringify({
          ...JSON.parse(copyOf(alexs, "40.00")),
          id,
          dirty,
          startedAt: begun(days),
        })
      );
    copy("old", 31);
    copy("recent", 29);
    copy("unsent", 400, true);
    localStorage.setItem("kamille.other", "kept");
    await open(sams);
    expect(Object.keys(localStorage).sort()).toEqual([
      `${OLD_KEY}:recent`,
      `${OLD_KEY}:unsent`,
      "kamille.other",
    ]);
  });

  it("notes whose workout the copy in this browser is", async () => {
    await open(sams);
    fireEvent.change(document.querySelector('[data-draft-key="set:weight"]')!, {
      target: { value: "70" },
    });
    expect(
      JSON.parse(localStorage.getItem(`${OLD_KEY}:${sams.id}`) ?? "null")
    ).toMatchObject({ userId: RILEY.id, dirty: true });
  });
});

describe("LiveWorkout that another device changed or finished", () => {
  const KEY = `kamille.live-workout.v1:${resumed.id}`;
  const REVIEW = /changed on another device. Review it, then finish again/;
  type Sent = Record<string, any>;
  let saves: Sent[];
  let finishes: Sent[];
  /** Answers to a save, a finish, and a look at the finished workout. */
  let server: {
    save?: (body: Sent) => Response;
    finish?: (body: Sent) => Response;
    finished?: { title: string; notes: string | null; visibility: string };
  };
  const FINISHED = { title: "Push", notes: null, visibility: "followers" };

  const gone = () =>
    Response.json({ error: "Workout not found" }, { status: 404 });
  const alreadyFinished = () =>
    Response.json({ id: resumed.activityId, replayed: true });
  const kept = () => JSON.parse(localStorage.getItem(KEY) ?? "null");
  const withWeight = (weightKg: string, completed = true): LiveDocument => ({
    ...resumed.document,
    exercises: resumed.document.exercises.map((exercise) => ({
      ...exercise,
      sets: exercise.sets.map((set) => ({ ...set, weightKg, completed })),
    })),
  });
  /** The other device saved first: the server merges the next save. */
  const mergeOnce = (values: Partial<LiveWorkoutView>) => {
    server.save = () => {
      server.save = undefined;
      const workout = { ...resumed, ...values, version: 5 };
      return Response.json({ conflict: true, workout });
    };
  };

  beforeEach(() => {
    localStorage.clear();
    calls.length = 0;
    saves = [];
    finishes = [];
    server = {};
    window.matchMedia = () =>
      ({
        matches: false,
        addEventListener: () => {},
        removeEventListener: () => {},
      }) as unknown as MediaQueryList;
    vi.stubGlobal("fetch", async (input: string, init?: RequestInit) => {
      const body = init?.body ? JSON.parse(String(init.body)) : {};
      if (input.endsWith("/finish")) {
        finishes.push(body);
        return (
          server.finish?.(body) ?? Response.json({ id: resumed.activityId })
        );
      }
      if (init?.method === "PATCH") {
        saves.push(body);
        return (
          server.save?.(body) ??
          Response.json({
            conflict: false,
            workout: { ...resumed, ...body, version: body.version + 1 },
          })
        );
      }
      if (input === `/api/fitness/workouts/${resumed.activityId}`) {
        return server.finished
          ? Response.json({ activity: server.finished })
          : gone();
      }
      return onlyUnits(input);
    });
  });
  afterEach(() => {
    cleanup();
    toast.dismiss();
    vi.restoreAllMocks();
    localStorage.clear();
    vi.unstubAllGlobals();
  });

  async function open(workout = resumed) {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <LiveWorkout initial={workout} />
        <Toaster />
      </QueryClientProvider>
    );
    await waitFor(() => expect(weight()).toBeEnabled());
  }
  const weight = () =>
    document.querySelector<HTMLInputElement>('[data-draft-key="set:weight"]')!;
  const type = (value: string) =>
    fireEvent.change(weight(), { target: { value } });
  async function openFinish() {
    fireEvent.click(screen.getByRole("button", { name: "Finish" }));
    await screen.findByRole("dialog");
  }
  const pressSave = () =>
    fireEvent.click(screen.getByRole("button", { name: "Save workout" }));
  const left = () => waitFor(() => expect(calls).toContain("navigate"));

  it("keeps the sets it never sent when the workout was finished already", async () => {
    server = { save: gone, finish: alreadyFinished, finished: FINISHED };
    await open();
    type("72.5");
    await screen.findByText(/finished or discarded on another device/);
    expect(
      await screen.findByText(/Some sets here were not saved/)
    ).toBeVisible();
    expect(screen.getByText("Open the finished workout")).toHaveAttribute(
      "href",
      "/dashboard/fitness/workouts/$id"
    );
    await openFinish();
    pressSave();
    await left();
    expect(
      await screen.findByText(/already finished on another device/)
    ).toBeTruthy();
    expect(kept()).toMatchObject({ dirty: true });
    expect(unsentSets(kept())).toMatchObject([
      { name: "Bench Press", sets: [{ weightKg: "72.50", reps: 8 }] },
    ]);
  });

  it("keeps them when the finish is the first that gets through", async () => {
    server = {
      save: () => new Response("{}", { status: 503 }),
      finish: alreadyFinished,
    };
    await open();
    type("72.5");
    await openFinish();
    pressSave();
    await left();
    expect(unsentSets(kept())).toHaveLength(1);
  });

  it("keeps them for a workout that was discarded, too", async () => {
    server = { save: gone, finish: gone };
    await open();
    type("72.5");
    await screen.findByText(/finished or discarded on another device/);
    await openFinish();
    pressSave();
    await screen.findByText("Workout not found");
    expect(kept()).toMatchObject({ dirty: true });
  });

  it("says when this browser cannot keep them, and stays", async () => {
    server = { save: gone, finish: alreadyFinished };
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("Full");
    });
    await open();
    type("72.5");
    await screen.findByText(/finished or discarded on another device/);
    await openFinish();
    pressSave();
    await screen.findByText(/Write them down/);
    expect(calls).not.toContain("navigate");
  });

  it("keeps no copy when everything had been sent", async () => {
    server = { finish: alreadyFinished };
    await open();
    type("72.5");
    await waitFor(() => expect(kept()?.dirty).toBe(false));
    await openFinish();
    pressSave();
    await left();
    expect(
      await screen.findByText(/already finished on another device/)
    ).toBeTruthy();
    expect(kept()).toBeNull();
  });

  it("tells a finish of its own whose answer was lost from another's", async () => {
    server = {
      save: () => new Response("{}", { status: 503 }),
      finish: () => {
        throw new TypeError("Failed to fetch");
      },
    };
    await open();
    type("72.5");
    await openFinish();
    pressSave();
    await screen.findByText("Couldn't save this workout.");
    server.finish = alreadyFinished;
    server.finished = FINISHED;
    pressSave();
    await left();
    expect(screen.queryByText(/already finished/)).toBeNull();
    const { exerciseId } = resumed.document.exercises[0]!;
    const set = resumed.document.exercises[0]!.sets[0]!;
    const inIt = [{ ...set, exerciseId, weightKg: "72.50" }];
    expect(unsentSets(kept(), inIt)).toEqual([]);
    // The other device had finished it before, with something else.
    expect(
      unsentSets(kept(), [{ ...set, exerciseId, weightKg: "60.00" }])
    ).toHaveLength(1);
  });

  it("says so when the phone finished it after a finish from here failed", async () => {
    server.finish = () => {
      throw new TypeError("Failed to fetch");
    };
    await open();
    await openFinish();
    fireEvent.change(screen.getByLabelText("Notes"), {
      target: { value: "Typed here" },
    });
    pressSave();
    await screen.findByText("Couldn't save this workout.");
    server.finish = alreadyFinished;
    server.finished = { ...FINISHED, notes: "From the phone" };
    pressSave();
    await left();
    expect(
      await screen.findByText(
        /already finished.*name, notes and who can see it were not taken from here/
      )
    ).toBeTruthy();
  });

  describe("in two tabs", () => {
    const other = liveSet("other", true);
    /** What a tab that is closed since kept: a set, and a correction. */
    const otherTab = (weightKg = "60.00") => {
      const [exercise] = withWeight(weightKg).exercises;
      localStorage.setItem(
        KEY,
        JSON.stringify({
          ...resumed,
          revision: 2,
          dirty: true,
          sent: tickedMarks(resumed.document),
          document: {
            ...resumed.document,
            exercises: [{ ...exercise, sets: [...exercise!.sets, other] }],
          },
        })
      );
    };
    const unsentWeights = () =>
      unsentSets(kept()).flatMap(({ sets }) =>
        sets.map(({ weightKg }) => weightKg)
      );

    it("keeps the other tab's sets when the phone has finished", async () => {
      server = { save: gone, finish: alreadyFinished, finished: FINISHED };
      await open();
      await openFinish();
      otherTab("62.50");
      pressSave();
      // They are on this page now, to be seen first.
      expect(await screen.findByText(REVIEW)).toBeVisible();
      pressSave();
      await left();
      expect(kept()).toMatchObject({ dirty: true });
      expect(unsentWeights()).toEqual(["62.50", "20.00"]);
    });

    it("keeps those that come while the finish is under way", async () => {
      await open();
      await openFinish();
      server.finish = () => {
        otherTab();
        return Response.json({ id: resumed.activityId });
      };
      pressSave();
      await left();
      expect(unsentWeights()).toEqual(["20.00"]);
    });

    it("sends them when it gets a newer copy from the server", async () => {
      const newer = { ...resumed, version: 4, title: "Legs" };
      const answer = globalThis.fetch;
      vi.stubGlobal("fetch", async (input: string, init?: RequestInit) =>
        input === `/api/fitness/live/${resumed.id}` && !init?.method
          ? Response.json(newer)
          : answer(input, init)
      );
      await open();
      otherTab();
      fireEvent(document, new Event("visibilitychange"));
      await screen.findByRole("heading", { name: "Legs" });
      await waitFor(() => expect(saves).toHaveLength(1));
      expect(
        saves[0]!.document.exercises[0].sets.map(({ key }: LiveSet) => key)
      ).toEqual(["set", "other"]);
    });

    it("keeps them when something is changed here", async () => {
      server.save = () => new Response("{}", { status: 503 });
      await open();
      otherTab();
      type("72.5");
      expect(unsentWeights()).toEqual(["72.50", "20.00"]);
      // Unticked here, one of them does not come back.
      fireEvent.click(
        screen.getAllByRole("button", { name: /Mark set/ }).at(-1)!
      );
      expect(unsentWeights()).toEqual(["72.50"]);
    });
  });

  it("takes over the name and notes of the other device", async () => {
    mergeOnce({ title: "Legs", notes: "From the phone" });
    await open();
    type("72.5");
    await screen.findByRole("heading", { name: "Legs" });
    type("75");
    await waitFor(() => expect(saves.length).toBeGreaterThan(1));
    expect(saves.at(-1)).toMatchObject({
      version: 5,
      title: "Legs",
      notes: "From the phone",
    });
    await openFinish();
    expect(screen.getByLabelText("Notes")).toHaveValue("From the phone");
    pressSave();
    await left();
    expect(finishes).toMatchObject([
      { title: "Legs", notes: "From the phone" },
    ]);
  });

  it("does not bring back an old name with sets that were not sent", async () => {
    localStorage.setItem(
      KEY,
      JSON.stringify({
        ...resumed,
        version: resumed.version - 1,
        revision: 2,
        dirty: true,
        title: "Old",
        notes: "Old",
        document: withWeight("72.50"),
      })
    );
    await open({ ...resumed, title: "Legs", notes: "From the phone" });
    await waitFor(() => expect(saves.length).toBeGreaterThan(0));
    expect(saves[0]).toMatchObject({ title: "Legs", notes: "From the phone" });
  });

  it("shows both notes when they were typed on two devices", async () => {
    await open();
    await openFinish();
    fireEvent.change(screen.getByLabelText("Notes"), {
      target: { value: "Typed here" },
    });
    mergeOnce({ notes: "From the phone" });
    type("72.5");
    expect(
      await screen.findByText(/changed on another device to: From the phone/)
    ).toBeVisible();
    expect(screen.getByLabelText("Notes")).toHaveValue("Typed here");
    fireEvent.click(screen.getByRole("button", { name: "Use that instead" }));
    expect(screen.getByLabelText("Notes")).toHaveValue("From the phone");
  });

  it("asks for a review when the save before a finish merges", async () => {
    mergeOnce({ document: withWeight("60.00") });
    await open();
    await openFinish();
    type("72.5");
    pressSave();
    expect(await screen.findByText(REVIEW)).toBeVisible();
    expect(finishes).toEqual([]);
    pressSave();
    await left();
    expect(finishes).toMatchObject([{ document: withWeight("60.00") }]);
  });

  it("asks for it also when that came in behind the Finish dialog", async () => {
    mergeOnce({ title: "Legs" });
    await open();
    await openFinish();
    type("72.5");
    await waitFor(() =>
      expect(screen.getByLabelText("Name")).toHaveValue("Legs")
    );
    pressSave();
    expect(await screen.findByText(REVIEW)).toBeVisible();
    expect(finishes).toEqual([]);
  });

  it("does not ask for what was on the page before Finish", async () => {
    mergeOnce({ title: "Legs" });
    await open();
    type("72.5");
    await screen.findByRole("heading", { name: "Legs" });
    await openFinish();
    pressSave();
    await left();
    expect(finishes).toHaveLength(1);
  });
});

describe("LiveWorkout rest length and two accounts", () => {
  it("is not sent for the account that signs in next", async () => {
    const posts: { account?: string; body: unknown }[] = [];
    vi.stubGlobal("fetch", async (input: string, init?: RequestInit) => {
      if (String(init?.body).includes("fitnessRestSeconds")) {
        posts.push({
          account: viewer.user?.id,
          body: JSON.parse(String(init?.body)),
        });
        return Response.json({ fitnessRestSeconds: 90 });
      }
      return onlyUnits(input);
    });
    localStorage.clear();
    const client = new QueryClient();
    const resting: LiveWorkoutView = {
      ...resumed,
      document: {
        ...resumed.document,
        rest: {
          endsAt: new Date(Date.now() + 60_000).toISOString(),
          durationSec: 120,
          exerciseKey: "ex",
          startedAt: new Date(Date.now() - 60_000).toISOString(),
        },
      },
    };
    const tree = () => (
      <QueryClientProvider client={client}>
        <LiveWorkout initial={resting} />
      </QueryClientProvider>
    );
    const as = async (user: { id: string } | null) => {
      viewer.user = user;
      page.rerender(tree());
      await act(() => new Promise((resolve) => setTimeout(resolve, 20)));
    };
    const page = render(tree());
    // The lookup failed while Riley set a new length.
    await as(null);
    fireEvent.click(screen.getByRole("button", { name: "Rest timer" }));
    fireEvent.click(await screen.findByRole("button", { name: "3:00" }));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await as({ id: "alex" });
    expect(posts).toEqual([]);
    await as(RILEY);
    expect(posts[0]).toEqual({
      account: "user-1",
      body: { fitnessRestSeconds: 180 },
    });
    cleanup();
    vi.unstubAllGlobals();
  });
});

describe("a number that is refused once it is typed in full", () => {
  let finished: LiveDocument[] = [];
  afterEach(() => {
    finished = [];
    localStorage.clear();
    vi.unstubAllGlobals();
  });

  type Exercise = LiveDocument["exercises"][number];

  function open(
    exercise: Partial<Exercise>,
    set: Partial<Exercise["sets"][0]>
  ) {
    // The tests before this one use the same workout.
    localStorage.clear();
    window.matchMedia = () =>
      ({
        matches: false,
        addEventListener: () => {},
        removeEventListener: () => {},
      }) as unknown as MediaQueryList;
    vi.stubGlobal("fetch", async (input: string, init?: RequestInit) => {
      if (String(input).endsWith("/finish")) {
        finished.push(JSON.parse(String(init?.body)).document);
        return Response.json({ id: "activity" });
      }
      return Response.json({
        fitnessWeightUnit: "kg",
        fitnessDistanceUnit: "km",
        fitnessElevationUnit: "m",
        saved: {
          fitnessWeightUnit: true,
          fitnessDistanceUnit: true,
          fitnessElevationUnit: true,
        },
        workout: { version: 4, previous: {}, bests: {} },
      });
    });
    render(
      <QueryClientProvider client={new QueryClient()}>
        <LiveWorkout
          initial={workoutView(
            [
              {
                ...resumed.document.exercises[0]!,
                ...exercise,
                sets: [{ ...liveSet("set", true), ...set }],
              },
            ],
            null
          )}
        />
      </QueryClientProvider>
    );
  }

  const kept = () =>
    JSON.parse(
      localStorage.getItem(`kamille.live-workout.v1:${resumed.id}`) ?? "null"
    ).document.exercises[0].sets[0];

  /** Letter by letter, as a person does. */
  function type(field: HTMLElement, text: string) {
    for (let end = 1; end <= text.length; end += 1) {
      fireEvent.change(field, { target: { value: text.slice(0, end) } });
    }
  }

  it.each([
    ["distance_duration", "Run", "km", "1500", { distanceM: 5000 }],
    [
      "short_distance_weight",
      "Carry",
      "m",
      "1,500",
      { distanceM: 40, weightKg: "20.00" },
    ],
    ["weight_reps", "Bench", "Reps", "1010", { reps: 8, weightKg: "20.00" }],
  ] as const)(
    "leaves a %s set as it was before",
    async (trackingType, name, label, text, before) => {
      open(
        { trackingType, name },
        { weightKg: null, reps: null, durationSec: null, ...before }
      );
      const field = screen.getByLabelText(`${name} set 1 ${label}`);
      await waitFor(() => expect(field).toBeEnabled());
      type(field, text);
      expect(screen.getByRole("alert")).toHaveTextContent("Set 1 isn't saved.");
      expect(field).toHaveValue(text);
      expect(kept()).toMatchObject(before);
    }
  );

  it("cannot be finished until it is corrected", async () => {
    open(
      { trackingType: "distance_duration", name: "Run" },
      { weightKg: null, reps: null, distanceM: 5000 }
    );
    const field = screen.getByLabelText("Run set 1 km");
    await waitFor(() => expect(field).toBeEnabled());
    type(field, "1500");
    fireEvent.blur(field);
    fireEvent.click(screen.getByRole("button", { name: "Finish" }));
    fireEvent.click(
      await screen.findByRole("button", { name: "Save workout" })
    );
    expect(
      await screen.findByText(
        "Run set 1 isn't saved. Correct or clear its number, then finish."
      )
    ).toBeTruthy();
    expect(finished).toEqual([]);

    type(field, "1.5");
    fireEvent.click(screen.getByRole("button", { name: "Save workout" }));
    await waitFor(() => expect(finished).toHaveLength(1));
    expect(finished[0]!.exercises[0]!.sets[0]!.distanceM).toBe(1500);
  });

  /** Set 1's reps are 8. Typing 10 here is saved; then this copy arrives. */
  async function typeThenHear(arrives: "refresh" | "conflict", reps: number) {
    open({ name: "Bench" }, {});
    const field = screen.getByLabelText("Bench set 1 Reps");
    act(() => field.focus());
    type(field, "10");
    await waitFor(() => expect(kept().reps).toBe(10));
    await screen.findByText("Not saved yet");
    await waitFor(
      () => expect(screen.queryByText("Not saved yet")).toBeNull(),
      { timeout: 3000 }
    );
    const theirs = workoutView(
      [
        {
          ...resumed.document.exercises[0]!,
          name: "Bench",
          sets: [{ ...liveSet("set", true), reps }],
        },
      ],
      null
    );
    const workout = { ...theirs, version: 9 };
    vi.stubGlobal("fetch", async (_input: string, init?: RequestInit) =>
      init?.method === "PATCH"
        ? Response.json({ conflict: true, workout }, { status: 409 })
        : Response.json(workout)
    );
    if (arrives === "conflict") {
      type(field, "101");
    } else {
      fireEvent(document, new Event("visibilitychange"));
    }
    const version = () =>
      JSON.parse(
        localStorage.getItem(`kamille.live-workout.v1:${resumed.id}`) ?? "null"
      ).version;
    await waitFor(() => expect(version()).toBe(9), { timeout: 3000 });
    expect(field).toHaveFocus();
    // Refused: over 1000.
    type(field, "1010");
    expect(screen.getByRole("alert")).toHaveTextContent("Set 1 isn't saved.");
  }

  it.each(["refresh", "conflict"] as const)(
    "goes back to what another device wrote meanwhile: %s",
    async (arrives) => {
      await typeThenHear(arrives, 12);
      expect(kept().reps).toBe(12);
    }
  );

  it("does not take a number typed here for another device's", async () => {
    // Their copy, changed elsewhere, has the 10 that was saved from here.
    await typeThenHear("refresh", 10);
    expect(kept().reps).toBe(8);
  });
});
