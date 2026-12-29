/**
 * What the Dashboard asks the server for, by address: on the first load, on
 * coming back to it, and when the window gets the focus again.
 */
import {
  focusManager,
  QueryClient,
  QueryClientProvider,
} from "@tanstack/react-query";
import { act, cleanup, render, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";
import { streak } from "@/components/streak/streak-fixture";
import { mixedTrainingWeek } from "@/components/dashboard/week-fixture";
import { weeklyGoals } from "@/components/goals/goals-fixture";

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<object>()),
  createFileRoute: () => (options: object) => ({
    options,
    useSearch: () => ({}),
  }),
  useNavigate: () => () => {},
  Link: ({ children }: { children: ReactNode }) => <a href="/">{children}</a>,
}));
const user = { id: "sam", name: "Sam", email: "sam@example.com", image: null };
vi.mock("@/lib/auth/use-auth", () => ({
  useAuth: () => ({ user, isLoading: false, signOut: async () => {} }),
}));

import { UserMenu } from "@/components/auth/user-menu";
import { Route } from "@/routes/dashboard/index";

type SplitPage = (() => ReactNode) & { preload?: () => Promise<unknown> };
const Page = (Route as unknown as { options: { component: SplitPage } }).options
  .component;
// The router's build plugin splits the page off; load it before the tests.
beforeAll(async () => {
  await Page.preload?.();
});

const ANSWERS: Record<string, unknown> = {
  "/api/streak": streak(3, 0),
  "/api/training-week": mixedTrainingWeek(),
  "/api/weather": { location: null, temperatureUnit: "c", days: [] },
  "/api/integrations/accounts": {
    accounts: [{ id: "a", providerSlug: "hevy", status: "connected" }],
  },
  "/api/dashboard/media": {
    syncedAt: null,
    hardcover: false,
    music: null,
    books: null,
    watching: null,
  },
  "/api/fitness/preferences": {
    fitnessWeightUnit: "lbs",
    fitnessDistanceUnit: "mi",
    fitnessElevationUnit: "ft",
    fitnessRestSeconds: null,
  },
  "/api/profile/get-picture": { picture: null },
  "/api/nutrition/water": { fluid: null },
  "/api/weekly-goals": weeklyGoals(),
};

let asked: string[] = [];
let down = new Set<string>();

beforeEach(() => {
  asked = [];
  down = new Set();
  vi.stubGlobal("fetch", async (input: string) => {
    const { pathname } = new URL(input, "http://localhost");
    asked.push(pathname);
    if (down.has(pathname)) {
      return new Response("no", { status: 500 });
    }
    return pathname in ANSWERS
      ? Response.json(ANSWERS[pathname])
      : new Response("no", { status: 404 });
  });
});

afterEach(() => {
  cleanup();
  focusManager.setFocused(undefined);
  vi.unstubAllGlobals();
  window.localStorage.clear();
});

/** What was asked for since the last call, once nothing is on its way. */
async function requests(client: QueryClient): Promise<string[]> {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
  await waitFor(() => expect(client.isFetching()).toBe(0));
  return asked.splice(0).sort();
}

const show = (client: QueryClient) =>
  render(
    <QueryClientProvider client={client}>
      <UserMenu />
      <Page />
    </QueryClientProvider>
  );

const refocus = () =>
  act(async () => {
    focusManager.setFocused(false);
    focusManager.setFocused(true);
  });

it("keeps what rarely changes when you come back to the Dashboard", async () => {
  const client = new QueryClient();
  const page = show(client);
  const first = await requests(client);
  expect(first).toEqual(Object.keys(ANSWERS).sort());
  page.unmount();
  await requests(client);

  show(client);
  const back = await requests(client);
  await refocus();
  const focus = await requests(client);
  // What someone may have just changed on another page.
  const changes = [
    "/api/dashboard/media",
    "/api/nutrition/water",
    "/api/streak",
    "/api/training-week",
    "/api/weekly-goals",
  ];
  expect(back).toEqual(changes);
  expect(focus).toEqual(changes);
});

it("asks again when the units could not be read, instead of keeping the defaults", async () => {
  down.add("/api/fitness/preferences");
  const client = new QueryClient();
  show(client);
  await requests(client);
  down.clear();
  await refocus();
  expect(await requests(client)).toContain("/api/fitness/preferences");
  expect(client.getQueryData(["fitness-preferences"])).toMatchObject({
    fitnessWeightUnit: "lbs",
  });
  await refocus();
  expect(await requests(client)).not.toContain("/api/fitness/preferences");
});

it("does not keep a failed list of connections as an empty one", async () => {
  down.add("/api/integrations/accounts");
  const client = new QueryClient();
  show(client);
  await requests(client);
  expect(client.getQueryData(["integrations", "accounts"])).toBeUndefined();
});

it("asks again while nothing is connected yet", async () => {
  const path = "/api/integrations/accounts";
  const known = ANSWERS[path];
  ANSWERS[path] = { accounts: [] };
  try {
    const client = new QueryClient();
    show(client);
    await requests(client);
    // Connected on another device since.
    ANSWERS[path] = known;
    await refocus();
    expect(await requests(client)).toContain(path);
    await refocus();
    expect(await requests(client)).not.toContain(path);
  } finally {
    ANSWERS[path] = known;
  }
});

it("shows the new forecast soon after an answer that did not wait for it", async () => {
  const older = { location: { name: "Home" }, temperatureUnit: "c", days: [] };
  vi.useFakeTimers({ shouldAdvanceTime: true });
  const known = ANSWERS["/api/weather"];
  ANSWERS["/api/weather"] = { ...older, refreshing: true };
  try {
    const client = new QueryClient();
    show(client);
    expect(await requests(client)).toContain("/api/weather");
    ANSWERS["/api/weather"] = older;
    await act(() => vi.advanceTimersByTimeAsync(15_000));
    expect(await requests(client)).toContain("/api/weather");
    // The new one is in, so it is kept.
    await act(() => vi.advanceTimersByTimeAsync(60_000));
    await refocus();
    expect(await requests(client)).not.toContain("/api/weather");
  } finally {
    ANSWERS["/api/weather"] = known;
    vi.useRealTimers();
  }
});

it("stops asking for a forecast that never arrives", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  const known = ANSWERS["/api/weather"];
  ANSWERS["/api/weather"] = {
    location: { name: "Home" },
    temperatureUnit: "c",
    days: [],
    refreshing: true,
  };
  try {
    const client = new QueryClient();
    show(client);
    await requests(client);
    let again = 0;
    for (let minute = 0; minute < 10; minute += 0.25) {
      await act(() => vi.advanceTimersByTimeAsync(15_000));
      again += asked.splice(0).filter((path) => path === "/api/weather").length;
    }
    expect(again).toBe(4);
  } finally {
    ANSWERS["/api/weather"] = known;
    vi.useRealTimers();
  }
});
