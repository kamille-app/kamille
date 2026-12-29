import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { Suspense, type ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { Route } from "@/routes/dashboard/analytics/index";

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-router")>()),
  Link: ({ children, to }: { children: ReactNode; to: string }) => (
    <a href={to}>{children}</a>
  ),
}));

afterEach(() => vi.unstubAllGlobals());

type Overview = { total_workouts: number; total_sets?: number };

function stubApi(
  overviewFor: (view: string) => Overview,
  areaFor: (area: string) => unknown = (area) => ({
    area,
    hasData: false,
    kpis: {},
    series: [],
  })
) {
  const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
    const url = new URL(String(input), "http://localhost");
    const view = url.searchParams.get("view") ?? "";
    let body: unknown = {};
    if (url.pathname.endsWith("/areas")) {
      body = areaFor(url.searchParams.get("area") ?? "");
    } else if (url.pathname.endsWith("/overview")) {
      body = {
        avg_workout_duration_min: null,
        last_workout_at: null,
        ...overviewFor(view),
      };
    } else if (url.pathname.endsWith("/timeseries")) {
      body = [];
    } else if (url.pathname.endsWith("/tops")) {
      body = {
        top_exercises_by_volume: [],
        top_exercises_by_sets: [],
        sets_per_workout: [
          { bucket: "0-5", count: 0 },
          { bucket: "6-10", count: 0 },
        ],
      };
    }
    return new Response(JSON.stringify(body), { status: 200 });
  });
  vi.stubGlobal("fetch", fetchMock);
  return fetchMock;
}

async function renderAnalytics() {
  const Page = Route.options.component!;
  await act(async () => {
    render(
      <QueryClientProvider
        client={
          new QueryClient({ defaultOptions: { queries: { retry: false } } })
        }
      >
        {/* The router may code-split the page into a lazy component. */}
        <Suspense fallback={null}>
          <Page />
        </Suspense>
      </QueryClientProvider>
    );
  });
}

function requestedViews(fetchMock: ReturnType<typeof stubApi>) {
  return fetchMock.mock.calls
    .map(([input]) => new URL(String(input), "http://localhost"))
    .filter((url) => url.pathname.includes("/api/analytics/"))
    .map((url) => url.searchParams.get("view"));
}

it("shows one empty state instead of zero KPIs and an empty chart", async () => {
  const fetchMock = stubApi(() => ({ total_workouts: 0, total_sets: 0 }));
  await renderAnalytics();

  expect(
    // The first render also loads the page module, which can take a moment.
    await screen.findByText(
      "No strength workouts in the last 30 days",
      {},
      { timeout: 5000 }
    )
  ).toBeInTheDocument();
  expect(screen.queryByText("Total Workouts")).not.toBeInTheDocument();
  expect(
    screen.queryByText("Sets Per Workout Distribution")
  ).not.toBeInTheDocument();
  expect(requestedViews(fetchMock)).not.toContain("hevy");
  expect(new Set(requestedViews(fetchMock))).toEqual(new Set(["strength"]));
});

describe("numbers that did not load", () => {
  let down: string[];
  const stub = (total: number) => {
    const answer = stubApi(() => ({ total_workouts: total }));
    vi.stubGlobal("fetch", (input: RequestInfo | URL) =>
      down.some((path) => String(input).split("?")[0]!.endsWith(path))
        ? Promise.resolve(new Response("{}", { status: 503 }))
        : answer(input)
    );
  };
  const tryAgain = () => {
    down = [];
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  };

  it("are not called no workouts", async () => {
    down = ["/overview"];
    stub(3);
    await renderAnalytics();
    expect(
      await screen.findByText("Couldn't load your workout totals.")
    ).toBeInTheDocument();
    expect(screen.queryByTestId("analytics-empty-state")).toBeNull();
    tryAgain();
    expect(await screen.findByText("Total Workouts")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("are named when charts are missing", async () => {
    down = ["/timeseries", "/tops"];
    stub(3);
    await renderAnalytics();
    expect(
      await screen.findByText("Couldn't load the charts.")
    ).toBeInTheDocument();
    expect(screen.getByText("Total Workouts")).toBeInTheDocument();
    tryAgain();
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  });

  it("do not load forever in another area", async () => {
    down = ["/areas"];
    stub(3);
    await renderAnalytics();
    fireEvent.mouseDown(screen.getByRole("tab", { name: "Nutrition" }));
    expect(
      await screen.findByText("Couldn't load these numbers.")
    ).toBeInTheDocument();
    tryAgain();
    expect(
      await screen.findByTestId("analytics-empty-state")
    ).toBeInTheDocument();
  });
});

it("lets the empty state switch to cardio", async () => {
  const fetchMock = stubApi((view) => ({
    total_workouts: view === "cardio" ? 3 : 0,
  }));
  await renderAnalytics();

  fireEvent.click(await screen.findByRole("button", { name: "Show cardio" }));

  await waitFor(() =>
    expect(screen.getByText("Total Distance")).toBeInTheDocument()
  );
  expect(requestedViews(fetchMock)).toContain("cardio");
  expect(screen.queryByTestId("analytics-empty-state")).not.toBeInTheDocument();
});

it("offers all time from a shorter range", async () => {
  stubApi(() => ({ total_workouts: 0 }));
  await renderAnalytics();

  fireEvent.click(await screen.findByRole("button", { name: "Show all time" }));

  expect(
    await screen.findByText("No strength workouts yet")
  ).toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Show all time" })
  ).not.toBeInTheDocument();
});

it("shows the KPIs once there are workouts", async () => {
  stubApi(() => ({ total_workouts: 4, total_sets: 20 }));
  await renderAnalytics();

  expect(await screen.findByText("Total Workouts")).toBeInTheDocument();
  expect(screen.getByText("4")).toBeInTheDocument();
  expect(screen.queryByTestId("analytics-empty-state")).not.toBeInTheDocument();
});

async function choose(name: string) {
  const tab = await screen.findByRole("tab", { name }, { timeout: 5000 });
  // Radix tabs switch on mouse down, not click.
  fireEvent.mouseDown(tab, { button: 0 });
}

function requestedAreas(fetchMock: ReturnType<typeof stubApi>) {
  return fetchMock.mock.calls
    .map(([input]) => new URL(String(input), "http://localhost"))
    .filter((url) => url.pathname === "/api/analytics/areas")
    .map((url) => url.searchParams.get("area"));
}

it("shows nutrition KPIs from the areas endpoint", async () => {
  const fetchMock = stubApi(
    () => ({ total_workouts: 4 }),
    (area) => ({
      area,
      hasData: true,
      kpis: {
        days_logged: 12,
        avg_calories: 2210.4,
        avg_protein_g: 151.2,
        avg_carbs_g: null,
        avg_fat_g: 70,
      },
      series: [
        {
          ts: "2026-12-07 00:00:00",
          values: { calories: 2210, protein_g: 151, days_logged: 5 },
        },
      ],
    })
  );
  await renderAnalytics();
  await choose("Nutrition");

  expect(await screen.findByText("Days Logged")).toBeInTheDocument();
  expect(screen.getByText("2,210 kcal")).toBeInTheDocument();
  expect(screen.getByText("151 g")).toBeInTheDocument();
  expect(screen.getByText("-")).toBeInTheDocument();
  expect(requestedAreas(fetchMock)).toEqual(["nutrition"]);
  // Workout-only filters step aside.
  expect(
    screen.queryByPlaceholderText("Filter by exercise...")
  ).not.toBeInTheDocument();
  expect(screen.queryByText("Total Workouts")).not.toBeInTheDocument();
});

it("shows an empty state for an area with nothing logged", async () => {
  stubApi(() => ({ total_workouts: 4 }));
  await renderAnalytics();
  await choose("Movies & TV");

  expect(
    await screen.findByText("Nothing watched in the last 30 days")
  ).toBeInTheDocument();
  expect(
    screen.getByRole("link", { name: "Open Movies & TV" })
  ).toHaveAttribute("href", "/dashboard/movies");

  fireEvent.click(screen.getByRole("button", { name: "Show all time" }));
  expect(await screen.findByText("Nothing watched yet")).toBeInTheDocument();
});

it("picks the view and grouping from tabs", async () => {
  const fetchMock = stubApi(() => ({ total_workouts: 4 }));
  await renderAnalytics();

  const views = await screen.findByRole("tablist", { name: "Show" });
  expect(
    Array.from(views.querySelectorAll('[role="tab"]')).map(
      (tab) => tab.textContent
    )
  ).toEqual([
    "Strength",
    "Cardio",
    "Nutrition",
    "Recovery",
    "Reading",
    "Movies & TV",
    "Tasks",
  ]);
  expect(screen.getByRole("tab", { name: "Strength" })).toHaveAttribute(
    "aria-selected",
    "true"
  );

  fireEvent.mouseDown(screen.getByRole("tab", { name: "Week" }), {
    button: 0,
  });
  await waitFor(() =>
    expect(
      fetchMock.mock.calls.some(([input]) => {
        const url = new URL(String(input), "http://localhost");
        return (
          url.pathname.endsWith("/timeseries") &&
          url.searchParams.get("granularity") === "week" &&
          url.searchParams.get("view") === "strength"
        );
      })
    ).toBe(true)
  );
  expect(screen.getByRole("tab", { name: "Week" })).toHaveAttribute(
    "aria-selected",
    "true"
  );
});

it("asks once per series, and only for the new range's own step", async () => {
  const fetchMock = stubApi(() => ({ total_workouts: 4 }));
  const steps = () =>
    fetchMock.mock.calls
      .splice(0)
      .map(([input]) => new URL(String(input), "http://localhost"))
      .filter((url) => url.pathname.endsWith("/timeseries"))
      .map((url) => url.searchParams.get("granularity"));
  await renderAnalytics();
  await screen.findByText("Total Workouts");
  // The chart by day, and the weekly workout count.
  expect(steps().sort()).toEqual(["day", "week"]);

  // Twelve weeks go by week, which the weekly count shares.
  fireEvent.click(screen.getByRole("button", { name: "Last 12 weeks" }));
  await waitFor(() =>
    expect(screen.getByRole("tab", { name: "Week" })).toHaveAttribute(
      "aria-selected",
      "true"
    )
  );
  await screen.findByText("Total Workouts");
  expect(steps()).toEqual(["week"]);
});
