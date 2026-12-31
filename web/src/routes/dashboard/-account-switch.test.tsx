/**
 * Ann left a page of the Dashboard open in this tab, half filled in. In
 * another tab she signs out and Ben signs in. What the page itself held must
 * not be there for Ben, nor go away for Ann when nobody else signed in.
 */
import {
  focusManager,
  QueryClient,
  QueryClientProvider,
  useQuery,
} from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
} from "@tanstack/react-router";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { type ReactNode, useEffect, useState } from "react";
import { Toaster } from "sonner";
import { afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";
import type { LiveWorkoutView } from "@/lib/fitness/live-workout";

type Account = { id: string; name: string; email: string };
const ANN = { id: "ann", name: "Ann", email: "ann@example.com" };
const BEN = { id: "ben", name: "Ben", email: "ben@example.com" };
const server = vi.hoisted(() => ({
  account: null as Account | null,
  /** A failed check is distinct from a confirmed sign-out. */
  lookupFails: false,
  /** Whose workout is running, by account. */
  running: {} as Record<string, unknown>,
  /** Holds back what a page's loader asks for. */
  slow: Promise.resolve(),
}));

// The frame around the page, and what it asks for.
vi.mock("@/components/layout/AppShell", () => ({
  AppShell: ({ children }: { children: ReactNode }) => <>{children}</>,
}));
vi.mock("@/components/settings/DownloadDataCard", () => ({
  DownloadDataCard: () => null,
}));
vi.mock("@/components/settings/StorageUsageCard", () => ({
  StorageUsageCard: () => null,
}));
vi.mock("@/components/layout/TimeZoneSync", () => ({
  TimeZoneSync: () => null,
  timeZoneCheckedThisLoad: () => true,
}));

import { ProgressLog } from "@/components/fitness/ProgressLog";
import { FeedPage } from "@/components/feed/FeedPage";
import { AuthProvider } from "@/lib/auth/use-auth";
import { useTellUnsaved } from "@/lib/unsaved-changes";
import { Route as DashboardRoute } from "@/routes/dashboard";
import { Route as LiveRoute } from "@/routes/dashboard/fitness/live";
import { Route as AccountRoute } from "@/routes/dashboard/settings/account";
import { Route as SocialRoute } from "@/routes/dashboard/settings/social";

const nameHere = () => server.account?.name ?? "nobody";

/** A form that starts from what was loaded, as the editors do. */
function Form() {
  const loaded = form.useLoaderData();
  const { data } = useQuery({
    queryKey: ["starts-from"],
    queryFn: async () => `kept of ${nameHere()}`,
    staleTime: 60_000,
  });
  const [title, setTitle] = useState(loaded);
  return (
    <>
      <input
        aria-label="Title"
        onChange={(event) => setTitle(event.target.value)}
        value={title}
      />
      {data ? <Started from={data} /> : null}
    </>
  );
}
function Started({ from }: { from: string }) {
  return <p>Started from {useState(from)[0]}</p>;
}

const root = createRootRoute({
  component: () => (
    <AuthProvider>
      <Outlet />
      <Toaster />
    </AuthProvider>
  ),
});
const dashboard = DashboardRoute.update({
  id: "/dashboard",
  path: "/dashboard",
  getParentRoute: () => root,
} as never);
const form = createRoute({
  getParentRoute: () => dashboard as never,
  path: "/form",
  loader: async () => {
    const title = `loaded for ${nameHere()}`;
    await server.slow;
    return title;
  },
  component: Form,
} as never) as unknown as { useLoaderData: () => string };
/** Like the panel of a book: what it could not save, it says once closed. */
function Panel() {
  const tell = useTellUnsaved();
  useEffect(
    () => () => {
      tell("Closed at the switch", "Not a number.");
      setTimeout(() => tell("Refused after it", "Not found."), 10);
    },
    [tell]
  );
  return (
    <button
      onClick={() => tell("Said before", "No connection.", () => {})}
      type="button"
    >
      Fail
    </button>
  );
}
const panel = createRoute({
  getParentRoute: () => dashboard as never,
  path: "/panel",
  component: Panel,
} as never);
const progress = createRoute({
  getParentRoute: () => dashboard as never,
  path: "/progress",
  component: ProgressLog,
} as never);
const live = LiveRoute.update({
  id: "/fitness/live",
  path: "/fitness/live",
  getParentRoute: () => dashboard,
} as never);

const feed = createRoute({
  getParentRoute: () => dashboard as never,
  path: "/feed",
  component: FeedPage,
} as never);
const accountSettings = AccountRoute.update({
  id: "/settings/account",
  path: "/settings/account",
  getParentRoute: () => dashboard,
} as never);
const socialSettings = SocialRoute.update({
  id: "/settings/social",
  path: "/settings/social",
  getParentRoute: () => dashboard,
} as never);

// The build splits the pages off; load them before the tests.
beforeAll(async () => {
  for (const route of [DashboardRoute, LiveRoute, AccountRoute, SocialRoute]) {
    const page = (route as { options: { component?: unknown } }).options
      .component as { preload?: () => Promise<unknown> };
    await page.preload?.();
  }
}, 30_000);

const sent: string[] = [];
beforeEach(() => {
  server.account = ANN;
  server.lookupFails = false;
  server.running = {};
  server.slow = Promise.resolve();
  sent.length = 0;
  window.matchMedia = () =>
    ({
      matches: false,
      addEventListener: () => {},
      removeEventListener: () => {},
    }) as unknown as MediaQueryList;
  // jsdom has neither, and the Feed and the switches use them.
  class Observer {
    observe() {}
    unobserve() {}
    disconnect() {}
  }
  vi.stubGlobal("IntersectionObserver", Observer);
  vi.stubGlobal("ResizeObserver", Observer);
  URL.createObjectURL = () => "blob:photo";
  URL.revokeObjectURL = () => {};
  vi.stubGlobal("fetch", async (input: string, init?: RequestInit) => {
    const { pathname } = new URL(String(input), "http://localhost");
    if (init?.method && init.method !== "GET") {
      sent.push(`${init.method} ${pathname}`);
    }
    if (pathname === "/api/dashboard/bootstrap") {
      if (server.lookupFails) return new Response(null, { status: 503 });
      return server.account
        ? Response.json({ user: server.account })
        : Response.json({}, { status: 401 });
    }
    if (pathname === "/api/fitness/preferences") {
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
    }
    if (pathname === "/api/fitness/progress") {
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
    if (pathname === "/api/settings/social") {
      return Response.json({
        settings: {
          profile_visibility: "private",
          bio: "I row",
          location: null,
          website: null,
        },
      });
    }
    if (pathname === "/api/feed") {
      return Response.json({
        items: [RUN],
        updates: [],
        hasMore: false,
        nextCursor: null,
      });
    }
    if (pathname === "/api/activities/run/comments") {
      return Response.json({ comments: [] });
    }
    if (pathname === "/api/fitness/live" && init?.method === "POST") {
      const id = server.account?.id ?? "";
      server.running[id] ??= workoutOf(nameHere());
      return Response.json({ workout: server.running[id] });
    }
    if (pathname === "/api/fitness/live") {
      const workout = server.running[server.account?.id ?? ""];
      return workout
        ? Response.json(workout)
        : Response.json({ error: "Workout not found" }, { status: 404 });
    }
    return Response.json({ error: "Not found" }, { status: 404 });
  });
});
afterEach(() => {
  cleanup();
  focusManager.setFocused(undefined);
  localStorage.clear();
  vi.unstubAllGlobals();
});

const RUN = {
  id: "run",
  userId: "max",
  providerSlug: null,
  sport: "run",
  title: "Lunch run",
  startTime: "2026-12-20T08:00:00.000Z",
  distanceM: 5000,
  durationSec: 1500,
  elevationGainM: null,
  likesCount: 0,
  commentsCount: 0,
  visibility: "followers",
  routePolyline: null,
  authorName: "Max",
  authorUsername: "max",
  authorImage: null,
  authorAvatarUrl: null,
  didUserLike: false,
};

function workoutOf(name: string): LiveWorkoutView {
  return {
    id:
      name === "Ann"
        ? "11111111-1111-4111-8111-111111111111"
        : "22222222-2222-4222-8222-222222222222",
    activityId: "33333333-3333-4333-8333-333333333333",
    version: 1,
    title: `Push of ${name}`,
    notes: null,
    startedAt: new Date().toISOString(),
    routineId: null,
    document: { exercises: [], rest: null, notice: null },
    previous: {},
    bests: {},
  };
}

async function openTab(address: string) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const router = createRouter({
    routeTree: root.addChildren([
      (dashboard as unknown as typeof root).addChildren([
        form as never,
        panel as never,
        progress as never,
        live as never,
        feed as never,
        accountSettings as never,
        socialSettings as never,
      ]) as never,
    ]),
    context: { queryClient: client },
    history: createMemoryHistory({ initialEntries: [address] }),
  });
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>
  );
  return { client, router };
}

/** This tab asks again who is signed in. */
async function comeBackAs(account: Account | null, client: QueryClient) {
  if (account) server.account = account;
  server.lookupFails = !account;
  await act(async () => {
    focusManager.setFocused(false);
    focusManager.setFocused(true);
    await new Promise((resolve) => setTimeout(resolve, 30));
  });
  await waitFor(() => {
    if (account) expect(client.getQueryData(["user"])).toMatchObject(account);
    else expect(client.getQueryState(["user"])?.status).toBe("error");
    expect(client.isFetching()).toBe(0);
  });
}

async function fillInProgress() {
  const { client } = await openTab("/dashboard/progress");
  const notes = await screen.findByLabelText(/notes/i);
  fireEvent.change(notes, { target: { value: "Ann's waist" } });
  const file = document.querySelector<HTMLInputElement>("input[type=file]")!;
  fireEvent.change(file, {
    target: { files: [new File(["x"], "ann.png", { type: "image/png" })] },
  });
  await waitFor(() =>
    expect(document.querySelector('img[src="blob:photo"]')).toBeTruthy()
  );
  await waitFor(() => expect(client.isFetching()).toBe(0));
  return client;
}

it("gives the next account an empty measurements form, without the photo", async () => {
  const client = await fillInProgress();
  await comeBackAs(BEN, client);
  expect(await screen.findByLabelText(/notes/i)).toHaveValue("");
  expect(document.querySelector('img[src="blob:photo"]')).toBeNull();
  expect(sent).toEqual([]);
});

it("also when the previous session check was unavailable", async () => {
  const client = await fillInProgress();
  await comeBackAs(null, client);
  expect(screen.getByLabelText(/notes/i)).toHaveValue("Ann's waist");
  await comeBackAs(BEN, client);
  expect(await screen.findByLabelText(/notes/i)).toHaveValue("");
});

it("keeps the form for the same account, also after a failed lookup", async () => {
  const client = await fillInProgress();
  const notes = screen.getByLabelText(/notes/i);
  await comeBackAs(ANN, client);
  await comeBackAs({ ...ANN, name: "Anna" }, client);
  await comeBackAs(null, client);
  await comeBackAs(ANN, client);
  // The very same field: nothing was drawn anew.
  expect(screen.getByLabelText(/notes/i)).toBe(notes);
  expect(notes).toHaveValue("Ann's waist");
  expect(document.querySelector('img[src="blob:photo"]')).toBeTruthy();
});

/** Pages that ask who is signed in, and a field of each. */
const FORMS = [
  {
    path: "/dashboard/feed",
    field: async () => {
      fireEvent.click(await screen.findByRole("button", { name: /comments/ }));
      return screen.findByPlaceholderText("Add a comment...");
    },
  },
  {
    path: "/dashboard/settings/account",
    field: () => screen.findByLabelText("Username"),
  },
  {
    path: "/dashboard/settings/account",
    field: () => screen.findByLabelText("First Name"),
  },
  {
    path: "/dashboard/settings/social",
    field: () => screen.findByLabelText("Bio"),
  },
];

it.each(FORMS)(
  "keeps what is typed on $path through a failed lookup",
  async ({ path, field }) => {
    const { client } = await openTab(path);
    const input = await field();
    await waitFor(() => expect(client.isFetching()).toBe(0));
    fireEvent.change(input, { target: { value: "half-typed" } });
    await comeBackAs(null, client);
    expect(input).toBeInTheDocument();
    expect(input).toHaveValue("half-typed");
    await comeBackAs({ ...ANN }, client);
    expect(input).toBeInTheDocument();
    expect(input).toHaveValue("half-typed");
  }
);

it.each([ANN, BEN])(
  "waits for a verified account before mounting a form for $name",
  async (account) => {
    server.lookupFails = true;
    const { client, router } = await openTab("/dashboard/form");
    await screen.findByText(/Could not check your session/);
    expect(client.getQueryData(["user"])).toBeUndefined();
    expect(screen.queryByLabelText("Title")).toBeNull();
    server.lookupFails = false;
    server.account = account;
    await act(() => router.invalidate());
    expect(await screen.findByLabelText("Title")).toHaveValue(
      `loaded for ${account.name}`
    );
  }
);

it("draws nothing of the page before it is loaded for the next account", async () => {
  const { client } = await openTab("/dashboard/form");
  expect(await screen.findByLabelText("Title")).toHaveValue("loaded for Ann");
  await screen.findByText("Started from kept of Ann");
  let release = () => {};
  server.slow = new Promise((resolve) => {
    release = resolve;
  });
  await comeBackAs(BEN, client);
  expect(screen.queryByLabelText("Title")).toBeNull();
  expect(screen.getByRole("status")).toHaveTextContent("Loading");
  await act(async () => release());
  // A form copies what it finds once, so Ann's would stay in it.
  expect(await screen.findByLabelText("Title")).toHaveValue("loaded for Ben");
  await screen.findByText("Started from kept of Ben");
  expect(screen.queryByRole("status")).toBeNull();
});

it("does not keep a workout that was started here for the next account", async () => {
  const { client } = await openTab("/dashboard/fitness/live");
  fireEvent.click(await screen.findByRole("button", { name: "Start workout" }));
  await screen.findByRole("heading", { name: "Push of Ann" });
  await waitFor(() => expect(client.isFetching()).toBe(0));

  await comeBackAs(BEN, client);
  await screen.findByRole("heading", { name: "No workout in progress" });
  expect(screen.queryByText("Push of Ann")).toBeNull();
});

it("shows the workout the server has instead of the one started here", async () => {
  const { router } = await openTab("/dashboard/fitness/live");
  fireEvent.click(await screen.findByRole("button", { name: "Start workout" }));
  await screen.findByRole("heading", { name: "Push of Ann" });
  // Finished on another device, where a new one runs now.
  server.running.ann = workoutOf("Ann, later");
  await act(() => router.invalidate());
  await screen.findByRole("heading", { name: "Push of Ann, later" });
  // And that one was finished too.
  server.running = {};
  await act(() => router.invalidate());
  await screen.findByRole("heading", { name: "No workout in progress" });
});

it("shows the next account no title of a change that was not saved", async () => {
  const { client } = await openTab("/dashboard/panel");
  fireEvent.click(await screen.findByRole("button", { name: "Fail" }));
  await screen.findByText("Your changes to Said before weren't saved");
  // Still there for Ann.
  await comeBackAs(null, client);
  await comeBackAs(ANN, client);
  screen.getByText("Your changes to Said before weren't saved");

  const seen: string[] = [];
  const watch = new MutationObserver(() =>
    seen.push(document.body.textContent ?? "")
  );
  watch.observe(document.body, { childList: true, subtree: true });
  await comeBackAs(BEN, client);
  await waitFor(() => expect(screen.queryByText(/Your changes to/)).toBeNull());
  await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
  watch.disconnect();
  expect(screen.queryByText(/Your changes to/)).toBeNull();
  expect(seen.join()).not.toMatch(/Closed at the switch|Refused after it/);

  // What Ben's own panel says is for Ben.
  fireEvent.click(await screen.findByRole("button", { name: "Fail" }));
  await screen.findByText("Your changes to Said before weren't saved");
});
