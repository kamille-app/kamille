/**
 * A number someone types is saved in the unit they saw when they typed it,
 * whatever happens to the units while the page is open.
 */
import {
  focusManager,
  QueryClient,
  QueryClientProvider,
} from "@tanstack/react-query";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { forwardRef, type ReactNode } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const LBS = "lbs";
const viewer = vi.hoisted(() => ({
  user: { id: "sam" } as { id: string } | null,
  /** Whose dashboard the server sent, as the page's loader says. */
  page: undefined as string | undefined,
}));
vi.mock("@/lib/auth/use-auth", () => ({ useAuth: () => viewer }));
vi.mock("@tanstack/react-router", () => ({
  Link: forwardRef<HTMLAnchorElement, { children?: ReactNode }>(function Link(
    { children },
    ref
  ) {
    return (
      <a href="#top" ref={ref}>
        {children}
      </a>
    );
  }),
  useNavigate: () => async () => {},
  useMatch: () => viewer.page,
  useRouter: () => ({ invalidate: async () => {} }),
  useBlocker: () => ({ status: "idle" }),
}));
vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));

import { toast } from "sonner";
import { FitnessSettings } from "@/components/fitness/FitnessSettings";
import { LiveWorkout } from "@/components/fitness/LiveWorkout";
import {
  LogWorkoutForm,
  type WorkoutPayload,
} from "@/components/fitness/LogWorkoutForm";
import { ProgressLog } from "@/components/fitness/ProgressLog";
import { EditRoutineForm } from "@/components/fitness/RoutineForm";
import { CustomFoodsManager } from "@/components/nutrition/CustomFoodsManager";
import type { LiveWorkoutView } from "@/lib/fitness/live-workout";

const EXERCISE = {
  exerciseId: "33333333-3333-4333-8333-333333333333",
  trackingType: "weight_reps" as const,
};
const workout: WorkoutPayload = {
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
  sets: [
    {
      ...EXERCISE,
      exerciseName: "Bench Press",
      setType: null,
      reps: 5,
      weightKg: "100.00",
      durationSec: null,
      distanceM: null,
    },
  ],
};
const routine = {
  id: "44444444-4444-4444-8444-444444444444",
  name: "Push",
  notes: null,
  providerSlug: null,
  readOnly: false,
  exercises: [
    {
      ...EXERCISE,
      name: "Bench Press",
      restSeconds: 90,
      notes: null,
      supersetId: null,
      sets: [
        {
          setType: null,
          reps: 5,
          repRangeStart: null,
          repRangeEnd: null,
          weightKg: "100.00",
          durationSec: null,
          distanceM: null,
        },
      ],
    },
  ],
};
const live: LiveWorkoutView = {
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
        ...EXERCISE,
        key: "ex",
        name: "Bench Press",
        restSeconds: null,
        sets: [
          {
            key: "set",
            setType: null,
            weightKg: "100.00",
            reps: 5,
            durationSec: null,
            distanceM: null,
            completed: false,
            completedAt: null,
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

const server = {
  /** What it answers about units, or null while it is down. */
  weight: LBS as string | null,
  /** A signal so weak that no answer comes. */
  hangs: false,
  sent: [] as { url: string; body: string }[],
};

beforeEach(() => {
  localStorage.clear();
  viewer.user = { id: "sam" };
  viewer.page = undefined;
  server.weight = LBS;
  server.hangs = false;
  server.sent = [];
  window.matchMedia = (query: string) =>
    ({
      matches: false,
      media: query,
      addEventListener: () => {},
      removeEventListener: () => {},
    }) as unknown as MediaQueryList;
  vi.stubGlobal("fetch", async (input: string, init?: RequestInit) => {
    const url = String(input);
    if (init?.method && init.body) {
      server.sent.push({ url, body: String(init.body) });
    }
    if (server.hangs) {
      return new Promise<Response>(() => {});
    }
    if (url === "/api/fitness/preferences" && server.weight) {
      const pounds = server.weight === LBS;
      return Response.json({
        fitnessWeightUnit: server.weight,
        fitnessDistanceUnit: pounds ? "mi" : "km",
        fitnessElevationUnit: pounds ? "ft" : "m",
        saved: {
          fitnessWeightUnit: true,
          fitnessDistanceUnit: true,
          fitnessElevationUnit: true,
        },
      });
    }
    if (url.startsWith("/api/fitness/progress") && !init?.method) {
      return Response.json({
        items: [],
        pagination: {
          page: 1,
          limit: 10,
          totalCount: 0,
          totalPages: 0,
          hasMore: false,
        },
      });
    }
    if (url === "/api/nutrition/foods/custom") {
      return Response.json({ foods: [] });
    }
    return Response.json({ error: "down" }, { status: 503 });
  });
});
afterEach(() => {
  cleanup();
  focusManager.setFocused(undefined);
  vi.unstubAllGlobals();
});

/** What this browser keeps from an earlier visit. */
const keptUnits = (userId: string) =>
  localStorage.setItem(
    "kamille.fitness-units",
    JSON.stringify({
      userId,
      fitnessWeightUnit: LBS,
      fitnessDistanceUnit: "mi",
      fitnessElevationUnit: "ft",
    })
  );

const unitsIn = (weight: string) => ({
  fitnessWeightUnit: weight,
  fitnessDistanceUnit: weight === LBS ? "mi" : "km",
  fitnessElevationUnit: weight === LBS ? "ft" : "m",
});

function open(page: ReactNode, client = new QueryClient()) {
  if (client.getQueryState(["user"]) === undefined) {
    client.setQueryData(["user"], viewer.user);
  }
  render(<QueryClientProvider client={client}>{page}</QueryClientProvider>);
  return client;
}

/** The window gets the focus again, so the units are asked for again. */
async function comeBack(client: QueryClient) {
  await act(async () => {
    focusManager.setFocused(false);
    focusManager.setFocused(true);
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
  await waitFor(() => expect(client.isFetching()).toBe(0));
}

const pages = [
  {
    name: "a workout being edited",
    page: <LogWorkoutForm initial={workout} workoutId="w" />,
    field: /^Bench Press set 1 lbs$/i,
    save: "Save",
    url: "/api/fitness/workouts/w",
  },
  {
    name: "a routine being edited",
    page: <EditRoutineForm id={routine.id} routine={routine} />,
    field: /^Bench Press set 1 lbs$/i,
    save: "Save",
    url: `/api/fitness/routines/${routine.id}`,
  },
];

describe.each(pages)("$name", ({ page, field, save, url }) => {
  const sentKg = () => {
    const sent = server.sent.find((request) => request.url === url);
    return Number(/"weightKg":"?([\d.]+)/.exec(sent?.body ?? "")?.[1]);
  };

  it("is saved in pounds when the units and the sign-in lookup both fail", async () => {
    const client = open(page);
    fireEvent.change(await screen.findByLabelText(field), {
      target: { value: "225" },
    });
    // What a failed lookup answers.
    client.setQueryData(["user"], null);
    server.weight = null;
    await comeBack(client);
    expect(screen.getByLabelText(field)).toHaveValue("225");
    fireEvent.click(screen.getByRole("button", { name: save }));
    await waitFor(() => expect(sentKg()).toBeCloseTo(102.06, 1));
  });

  it("is saved in pounds when the units change on another device", async () => {
    const client = open(page);
    fireEvent.change(await screen.findByLabelText(field), {
      target: { value: "225" },
    });
    server.weight = "kg";
    await comeBack(client);
    expect(screen.getByLabelText(field)).toHaveValue("225");
    fireEvent.click(screen.getByRole("button", { name: save }));
    await waitFor(() => expect(sentKg()).toBeCloseTo(102.06, 1));
  });

  it("follows new units until something is typed", async () => {
    // Loaded a moment before the units were changed on a phone.
    const client = new QueryClient({
      defaultOptions: { queries: { staleTime: 5 * 60_000 } },
    });
    client.setQueryData(["fitness-preferences"], unitsIn("kg"));
    open(page, client);
    expect(await screen.findByLabelText(field)).toHaveValue("220.46");
    fireEvent.change(screen.getByLabelText(field), {
      target: { value: "225" },
    });
    fireEvent.click(screen.getByRole("button", { name: save }));
    await waitFor(() => expect(sentKg()).toBeCloseTo(102.06, 1));
  });

  it("opens in the stored units while the server does not answer", async () => {
    server.hangs = true;
    keptUnits("sam");
    open(page);
    expect(await screen.findByLabelText(field)).toBeInTheDocument();
  });

  it("does not open for typing until the units are known", async () => {
    server.weight = null;
    const client = open(page);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Couldn't load your units"
    );
    expect(screen.queryByLabelText(/Bench Press set 1/)).toBeNull();
    server.weight = LBS;
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByLabelText(field)).toBeInTheDocument();
    expect(client.isFetching()).toBe(0);
  });
});

describe("a live workout", () => {
  const inLbs = /^Bench Press set 1 lbs$/i;
  const inKg = /^Bench Press set 1 kg$/i;
  const type = (field: RegExp, value: string) =>
    fireEvent.change(screen.getByLabelText(field), { target: { value } });
  /** The weight in the last save the server got. */
  const sentKg = () => {
    const sent = server.sent.filter(({ url }) =>
      url.startsWith("/api/fitness/live/")
    );
    return Number(/"weightKg":"?([\d.]+)/.exec(sent.at(-1)?.body ?? "")?.[1]);
  };
  const sends = (kg: number) =>
    waitFor(() => expect(sentKg()).toBeCloseTo(kg, 1), { timeout: 2000 });

  it("still sends pounds when the units and the sign-in lookup both fail", async () => {
    const client = open(<LiveWorkout initial={live} />);
    await screen.findByLabelText(inLbs);
    client.setQueryData(["user"], null);
    server.weight = null;
    await comeBack(client);
    type(inLbs, "225");
    await sends(102.06);
  });

  it("follows units changed elsewhere until a weight is typed, then not", async () => {
    const client = open(<LiveWorkout initial={live} />);
    await screen.findByLabelText(inLbs);
    server.weight = "kg";
    await comeBack(client);
    expect(screen.getByLabelText(inKg)).toHaveValue("100");
    type(inKg, "105");
    await sends(105);

    server.weight = LBS;
    await comeBack(client);
    expect(screen.getByLabelText(inKg)).toHaveValue("105");
    type(inKg, "110");
    await sends(110);
  });

  it("keeps one account's units on its workout, and gives the next one its own", async () => {
    const page = (client: QueryClient, workoutOpen: LiveWorkoutView) => (
      <QueryClientProvider client={client}>
        <LiveWorkout initial={workoutOpen} key={workoutOpen.id} />
      </QueryClientProvider>
    );
    const client = new QueryClient();
    client.setQueryData(["user"], viewer.user);
    const { rerender } = render(page(client, live));
    await screen.findByLabelText(inLbs);
    type(inLbs, "225");
    await sends(102.06);

    // Alex signs in, and uses kilograms.
    viewer.user = { id: "alex" };
    client.setQueryData(["user"], viewer.user);
    server.weight = "kg";
    await comeBack(client);
    rerender(page(client, live));
    expect(screen.getByLabelText(inLbs)).toHaveValue("225");

    const alexs = { ...live, id: "55555555-5555-4555-8555-555555555555" };
    rerender(page(client, alexs));
    expect(screen.getByLabelText(inKg)).toHaveValue("100");
    type(inKg, "105");
    await sends(105);
    expect(server.sent.at(-1)?.url).toContain(alexs.id);
  });

  it("uses the stored units while the server does not answer", async () => {
    server.hangs = true;
    keptUnits("sam");
    open(<LiveWorkout initial={live} />);
    await waitFor(() => expect(screen.getByLabelText(inLbs)).toBeEnabled());
  });

  it("also when it does not say who is signed in, but the page did", async () => {
    server.hangs = true;
    keptUnits("sam");
    viewer.page = "sam";
    const client = new QueryClient();
    void client.prefetchQuery({
      queryKey: ["user"],
      queryFn: () => new Promise<null>(() => {}),
    });
    open(<LiveWorkout initial={live} />, client);
    await waitFor(() => expect(screen.getByLabelText(inLbs)).toBeEnabled());
  });

  it("does not use another account's stored units", async () => {
    server.hangs = true;
    keptUnits("alex");
    open(<LiveWorkout initial={live} />);
    await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
    expect(screen.getByLabelText(inKg)).toBeDisabled();
  });

  it("says why no weight can be typed, and a new try does not wait for the old one", async () => {
    server.hangs = true;
    open(<LiveWorkout initial={live} />);
    expect(screen.getByLabelText(inKg)).toBeDisabled();
    expect(screen.getByLabelText(/^Bench Press set 1 reps$/i)).toBeEnabled();
    expect(
      await screen.findByText(/Your units are still loading/, undefined, {
        timeout: 3000,
      })
    ).toBeInTheDocument();
    server.hangs = false;
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(screen.getByLabelText(inLbs)).toBeEnabled());
    expect(screen.queryByText(/still loading/)).toBeNull();
  });

  it("says why a set cannot be ticked", async () => {
    server.weight = null;
    const [exercise] = live.document.exercises;
    const empty: LiveWorkoutView = {
      ...live,
      document: {
        ...live.document,
        exercises: [
          {
            ...exercise!,
            sets: [{ ...exercise!.sets[0]!, weightKg: null }],
          },
        ],
      },
    };
    open(<LiveWorkout initial={empty} />);
    await screen.findByRole("alert");
    const tick = screen.getByRole("button", { name: "Mark set complete" });
    fireEvent.click(tick);
    expect(toast.error).toHaveBeenCalledWith(
      expect.stringContaining("your units haven't loaded")
    );
    expect(tick).toHaveAttribute("aria-pressed", "false");
  });
});

describe("a body weight", () => {
  it("is saved in the unit it was typed in", async () => {
    const client = open(<ProgressLog />);
    await waitFor(() => expect(client.isFetching()).toBe(0));
    fireEvent.click(screen.getByRole("button", { name: "Weight" }));
    fireEvent.change(screen.getByLabelText("Weight value"), {
      target: { value: "180" },
    });
    server.weight = "kg";
    await comeBack(client);
    fireEvent.click(screen.getByRole("button", { name: "Save progress" }));
    await waitFor(() => expect(server.sent).toHaveLength(1));
    expect(JSON.parse(server.sent[0]!.body).measurements).toEqual([
      { name: "Weight", kind: "weight", value: 180, unit: "lbs" },
    ]);
  });

  it("cannot be added until the units are known", async () => {
    server.weight = null;
    const client = open(<ProgressLog />);
    await waitFor(() => expect(client.isFetching()).toBe(0));
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Couldn't load your units"
    );
    expect(screen.getByRole("button", { name: "Weight" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Waist" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Body fat" })).toBeEnabled();
    server.weight = LBS;
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "Weight" })).toBeEnabled()
    );
  });

  it("follows new units until something is typed", async () => {
    const client = open(<ProgressLog />);
    await waitFor(() => expect(client.isFetching()).toBe(0));
    fireEvent.click(screen.getByRole("button", { name: "Weight" }));
    server.weight = "kg";
    await comeBack(client);
    fireEvent.change(screen.getByLabelText("Weight value"), {
      target: { value: "80" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save progress" }));
    await waitFor(() => expect(server.sent).toHaveLength(1));
    expect(JSON.parse(server.sent[0]!.body).measurements[0].unit).toBe("kg");
  });
});

describe("a body length", () => {
  const typeWaist = (value: string) => {
    fireEvent.click(screen.getByRole("button", { name: "Waist" }));
    fireEvent.change(screen.getByLabelText("Waist value"), {
      target: { value },
    });
  };
  const saved = async () => {
    fireEvent.click(screen.getByRole("button", { name: "Save progress" }));
    await waitFor(() => expect(server.sent).toHaveLength(1));
    return JSON.parse(server.sent[0]!.body).measurements;
  };

  it("needs a unit the person chose while theirs did not load", async () => {
    server.weight = null;
    const client = open(<ProgressLog />);
    await waitFor(() => expect(client.isFetching()).toBe(0));
    expect(screen.getByRole("alert")).toHaveTextContent(/choose cm or in/);
    fireEvent.click(screen.getByRole("button", { name: "Waist" }));
    expect(screen.queryByLabelText("Waist value")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "in" }));
    typeWaist("34,5");
    expect(await saved()).toEqual([
      { name: "Waist", kind: "length", value: 34.5, unit: "in" },
    ]);
  });

  it("follows new units until something is typed, and then keeps its own", async () => {
    server.weight = "kg";
    const client = open(<ProgressLog />);
    await waitFor(() => expect(client.isFetching()).toBe(0));
    fireEvent.click(screen.getByRole("button", { name: "Waist" }));
    server.weight = LBS;
    await comeBack(client);
    fireEvent.change(screen.getByLabelText("Waist value"), {
      target: { value: "34" },
    });
    server.weight = "kg";
    await comeBack(client);
    expect(await saved()).toEqual([
      { name: "Waist", kind: "length", value: 34, unit: "in" },
    ]);
  });
});

it("takes no drink volume until the units are known", async () => {
  server.weight = null;
  const client = open(<CustomFoodsManager />);
  await waitFor(() => expect(client.isFetching()).toBe(0));
  const volume = () => screen.getByLabelText(/^Drink volume per serving/);
  expect(volume()).toBeDisabled();
  server.weight = LBS;
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  await waitFor(() => expect(volume()).toBeEnabled());
  fireEvent.change(volume(), { target: { value: "12" } });
  server.weight = "kg";
  await comeBack(client);
  expect(screen.getByLabelText(/\(fl oz\)/)).toHaveValue("12");
});

it("shows a routine from Hevy without units, in kilograms, and then in its own", async () => {
  server.weight = null;
  open(
    <EditRoutineForm id="h" routine={{ ...routine, id: "h", readOnly: true }} />
  );
  expect(await screen.findByLabelText(/set 1 kg$/i)).toHaveValue("100");
  expect(
    screen.getByRole("button", { name: "Duplicate to edit" })
  ).toBeEnabled();
  server.weight = LBS;
  await act(async () => {
    focusManager.setFocused(false);
    focusManager.setFocused(true);
  });
  expect(await screen.findByLabelText(/set 1 lbs$/i)).toHaveValue("220.46");
});

it("shows no unit as chosen in Settings before it is known", async () => {
  server.weight = null;
  open(<FitnessSettings />);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Couldn't load your units."
  );
  expect(screen.queryByText("Kilograms (kg)")).toBeNull();
  expect(screen.getAllByText("Not loaded")).toHaveLength(3);
  server.weight = LBS;
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByText("Pounds (lbs)")).toBeInTheDocument();
  expect(screen.queryByRole("alert")).toBeNull();
});
