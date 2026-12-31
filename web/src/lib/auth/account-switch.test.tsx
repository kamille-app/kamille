/**
 * Another tab signs out and in as someone else. This tab must not go on
 * showing, or keeping, what it loaded for the first account.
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
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import { memo, type ReactNode } from "react";
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";

type Account = { id: string; name: string } | null;
const SAM = { id: "sam", name: "Sam" };
const ALEX = { id: "alex", name: "Alex" };
const server = vi.hoisted(() => ({
  account: null as Account,
  checking: null as Promise<Account> | null,
  unavailable: false,
  asked: [] as string[],
}));

vi.mock("./queries", () => ({
  authQueryOptions: () => ({
    queryKey: ["user"],
    queryFn: async () => {
      if (server.unavailable) throw new Error("Session unavailable");
      return server.checking ?? server.account;
    },
  }),
}));

// The real profile page, without the frame around it.
vi.mock("@/components/layout/AppShell", () => ({
  AppShell: ({ children }: { children: ReactNode }) => <>{children}</>,
}));

import { BlockedPeople } from "@/components/social/BlockedPeople";
import { BLOCKED_PEOPLE_KEY } from "@/lib/social/safety-client";
import { Route as ProfileRoute } from "@/routes/u/$username";
import { AuthProvider, useAuth } from "./use-auth";

const answer = (what: string) => {
  server.asked.push(what);
  return `${what} of ${server.account?.name ?? "nobody"}`;
};

// Kept for minutes, under a name without the account. It does not read who is
// signed in and is not drawn again with the page, so nothing but the cache can
// tell it.
const Picture = memo(function Picture() {
  const { data } = useQuery({
    queryKey: ["profilePicture"],
    queryFn: async () => answer("picture"),
    staleTime: 5 * 60_000,
  });
  return <p>{data ?? "no picture"}</p>;
});

function Home() {
  const { user } = useAuth();
  return (
    <>
      <p>Hello {user?.name ?? "nobody"}</p>
      <p>{home.useLoaderData()}</p>
      <Picture />
    </>
  );
}

const Viewer = () => <p>Viewer: {useAuth().user?.name ?? "nobody"}</p>;

const root = createRootRoute({
  component: () => (
    <AuthProvider>
      <Viewer />
      <Outlet />
    </AuthProvider>
  ),
});
const home = createRoute({
  getParentRoute: () => root,
  path: "/",
  loader: async () => answer("page"),
  component: Home,
});
const other = createRoute({
  getParentRoute: () => root,
  path: "/other",
  loader: async () => answer("other page"),
  component: () => <p>{other.useLoaderData()}</p>,
});

const profile = ProfileRoute.update({
  id: "/u/$username",
  path: "/u/$username",
  getParentRoute: () => root,
} as never);

// The build splits the page off; load it before the tests.
beforeAll(async () => {
  const page = ProfileRoute.options.component as {
    preload?: () => Promise<unknown>;
  };
  await page.preload?.();
}, 30_000);

/** Robin's profile. Sam is a friend; for Alex it depends. */
const robin = {
  shownToAlex: true,
  beforeLoad: null as (() => Promise<void>) | null,
};
async function robinAsSeen() {
  const viewer = server.account?.name;
  server.asked.push(`robin for ${viewer}`);
  await new Promise((resolve) => setTimeout(resolve, 10));
  if (viewer === "Alex" && !robin.shownToAlex) {
    return { status: 404, kind: "json", body: { error: "Not found" } };
  }
  const body = {
    user: {
      id: "robin",
      username: "robin",
      displayName: `Robin for ${viewer}`,
      avatarUrl: null,
    },
    settings: { visibility: "private", bio: `Bio for ${viewer}` },
    counts: { friends: 1 },
    viewerState: {
      isOwner: false,
      relationship: viewer === "Sam" ? "friends" : "none",
      canViewActivities: false,
    },
  };
  return { status: 200, kind: "json", body };
}

beforeEach(() => {
  robin.shownToAlex = true;
  server.account = SAM;
  server.asked = [];
  server.unavailable = false;
});
afterEach(() => {
  cleanup();
  focusManager.setFocused(undefined);
});

/** Opens a window at an address. */
async function openPage(address: string) {
  const client = new QueryClient();
  const router = createRouter({
    routeTree: root.addChildren([home, other, profile as never]),
    history: createMemoryHistory({ initialEntries: [address] }),
    defaultNotFoundComponent: () => <p>No such page</p>,
  });
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>
  );
  return { client, router };
}

async function openTab(beside: ReactNode = null) {
  const client = new QueryClient();
  // Left behind by a page visited before, and still fresh.
  client.setQueryData(["fitness-plans"], "plans of Sam");
  const router = createRouter({
    routeTree: root.addChildren([home, other]),
    history: createMemoryHistory({ initialEntries: ["/other"] }),
  });
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router as never} />
      {beside}
    </QueryClientProvider>
  );
  await screen.findByText("other page of Sam");
  await act(() => router.navigate({ to: "/" } as never));
  await screen.findByText("picture of Sam");
  await screen.findByText("Hello Sam");
  return { client, router };
}

/** The person comes back to this tab. */
async function comeBack(client: QueryClient) {
  await act(async () => {
    focusManager.setFocused(false);
    focusManager.setFocused(true);
    await new Promise((resolve) => setTimeout(resolve, 30));
  });
  await waitFor(() => expect(client.isFetching()).toBe(0));
}

it("forgets the first account when another one is signed in", async () => {
  const { client, router } = await openTab();
  server.account = ALEX;
  await comeBack(client);

  expect(await screen.findByText("Hello Alex")).toBeInTheDocument();
  expect(await screen.findByText("picture of Alex")).toBeInTheDocument();
  expect(await screen.findByText("page of Alex")).toBeInTheDocument();
  expect(document.body.textContent).not.toContain("Sam");
  expect(client.getQueryData(["fitness-plans"])).toBeUndefined();
  const kept = JSON.stringify(
    client
      .getQueryCache()
      .getAll()
      .map((query) => query.state.data)
  );
  expect(kept).not.toContain("Sam");

  // Nor from the router's own copy of a page.
  const seen: string[] = [];
  const watch = new MutationObserver(() =>
    seen.push(document.body.textContent ?? "")
  );
  watch.observe(document.body, { childList: true, subtree: true });
  await act(() => router.navigate({ to: "/other" } as never));
  await screen.findByText("other page of Alex");
  watch.disconnect();
  expect(seen.filter((text) => text.includes("Sam"))).toEqual([]);
});

it("forgets the first account's copies in this browser, except unsent sets", async () => {
  const LIVE = "kamille.live-workout.v1";
  localStorage.clear();
  const { client } = await openTab();
  const copy = (id: string, dirty: boolean) =>
    localStorage.setItem(
      `${LIVE}:${id}`,
      JSON.stringify({ userId: "sam", dirty })
    );
  copy("saved", false);
  copy("unsent", true);
  localStorage.setItem("theme", "dark");
  await comeBack(client);
  expect(localStorage).toHaveLength(3);

  server.account = ALEX;
  await comeBack(client);
  await screen.findByText("Hello Alex");
  expect(Object.keys(localStorage).sort()).toEqual([`${LIVE}:unsent`, "theme"]);
  localStorage.clear();
});

it("forgets blocked people, friends, reports and music, on screen or not", async () => {
  // Each account blocked someone else.
  vi.stubGlobal("fetch", async (input: string) => {
    expect(String(input)).toMatch(/^\/api\/social\/blocks/);
    const account = server.account?.name;
    return Response.json({
      people: [
        {
          userId: `blocked-by-${account}`,
          username: null,
          displayName: `Blocked by ${account}`,
          avatarUrl: null,
          blockedAt: "2026-12-20T09:00:00.000Z",
        },
      ],
      nextCursor: null,
    });
  });
  try {
    const { client } = await openTab(<BlockedPeople />);
    await screen.findByText("Blocked by Sam");
    const left = [
      ["social", "friends", "list", 1],
      ["social", "friends"],
      ["social", "friend-requests"],
      ["profile", "robin", "activities"],
      ["feed", "UTC"],
      ["admin", "reports", "open"],
      ["spotify", "sam", "insights"],
    ];
    for (const key of left) {
      client.setQueryData(key, `${key.join(" ")} of Sam`);
    }

    server.account = ALEX;
    await comeBack(client);
    expect(await screen.findByText("Blocked by Alex")).toBeInTheDocument();
    expect(screen.queryByText("Blocked by Sam")).not.toBeInTheDocument();
    expect(
      JSON.stringify(client.getQueryData(BLOCKED_PEOPLE_KEY))
    ).not.toContain("Sam");
    for (const key of left) {
      expect(client.getQueryState(key)).toBeUndefined();
    }
  } finally {
    vi.unstubAllGlobals();
  }
});

it("also when this tab heard of the sign-out first", async () => {
  const { client } = await openTab();
  server.account = null;
  await comeBack(client);
  server.account = ALEX;
  await comeBack(client);
  expect(await screen.findByText("picture of Alex")).toBeInTheDocument();
  expect(client.getQueryData(["fitness-plans"])).toBeUndefined();
});

it("keeps everything for the same account, also with a new name", async () => {
  const { client } = await openTab();
  // Opening the tab asked once for each: the first answer is no switch.
  expect(server.asked).toEqual(["other page", "page", "picture"]);
  server.asked = [];

  server.account = { ...SAM, name: "Samuel" };
  await comeBack(client);
  await screen.findByText("Hello Samuel");
  // An unavailable session endpoint leaves the last verified account in place.
  server.unavailable = true;
  await comeBack(client);
  server.unavailable = false;
  expect(client.getQueryState(["user"])?.status).toBe("error");
  server.account = SAM;
  await comeBack(client);
  await screen.findByText("Hello Sam");

  expect(server.asked).toEqual([]);
  expect(client.getQueryData(["fitness-plans"])).toBe("plans of Sam");
  expect(screen.getByText("picture of Sam")).toBeInTheDocument();
});

it("hears of the switch from a second window, with no focus or click", async () => {
  const { client } = await openTab();
  const lookups = () =>
    client.getQueryCache().find({ queryKey: ["user"] })?.state.dataUpdateCount;
  expect(lookups()).toBe(1);

  // A second window with the same account is no reason to ask again.
  const same = await openPage("/other");
  await waitFor(() => expect(same.client.getQueryData(["user"])).toEqual(SAM));
  await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
  expect(lookups()).toBe(1);

  server.account = ALEX;
  const second = await openPage("/other");
  await waitFor(() =>
    expect(second.client.getQueryData(["user"])).toEqual(ALEX)
  );
  expect(await screen.findByText("Hello Alex")).toBeInTheDocument();
  expect(await screen.findByText("picture of Alex")).toBeInTheDocument();
  expect(client.getQueryData(["fitness-plans"])).toBeUndefined();
  // They agree now, so nobody keeps asking.
  await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
  expect(lookups()).toBe(2);
});

describe("an open profile", () => {
  beforeEach(() => {
    vi.stubGlobal("fetch", async (input: string) => {
      expect(String(input)).toBe("/api/social/profile/robin");
      if (robin.beforeLoad) await robin.beforeLoad();
      const { status, body } = await robinAsSeen();
      return Response.json(body, { status });
    });
  });
  afterEach(() => vi.unstubAllGlobals());

  /** What was on screen from the moment the tab knew of Alex. */
  async function switchToAlex() {
    const { client } = await openPage("/u/robin");
    await screen.findByRole("heading", { name: "Robin for Sam" });
    await screen.findByText("Viewer: Sam");
    await waitFor(() => expect(client.isFetching()).toBe(0));
    const seen: string[] = [];
    const watch = new MutationObserver(() => {
      const text = document.body.textContent ?? "";
      if (text.includes("Viewer: Alex")) {
        seen.push(text);
      }
    });
    watch.observe(document.body, {
      characterData: true,
      childList: true,
      subtree: true,
    });
    server.account = ALEX;
    act(() => {
      focusManager.setFocused(false);
      focusManager.setFocused(true);
    });
    await screen.findByText("Viewer: Alex");
    return { client, seen, stop: () => watch.disconnect() };
  }

  it("never shows the second account what the first one saw", async () => {
    const { client, seen, stop } = await switchToAlex();
    await screen.findByRole("heading", { name: "Robin for Alex" });
    await waitFor(() => expect(client.isFetching()).toBe(0));
    stop();
    expect(seen.length).toBeGreaterThan(0);
    expect(seen.filter((text) => text.includes("for Sam"))).toEqual([]);
    expect(screen.getByText("Bio for Alex")).toBeInTheDocument();
  });

  it("keeps a private profile hidden after a broadcast while the next account waits for a 404", async () => {
    const { client } = await openPage("/u/robin");
    await screen.findByText("Viewer: Sam");
    await screen.findByText("Bio for Sam");
    await waitFor(() => expect(client.isFetching()).toBe(0));

    const other = new BroadcastChannel("kamille.account");
    const session = Promise.withResolvers<Account>();
    const replacement = Promise.withResolvers<void>();
    const loading = vi.fn(() => replacement.promise);
    const seen: string[] = [];
    const watch = new MutationObserver(() => {
      seen.push(document.body.textContent ?? "");
    });
    try {
      server.account = ALEX;
      server.checking = session.promise;
      robin.shownToAlex = false;
      robin.beforeLoad = loading;
      other.postMessage(ALEX.id);
      await waitFor(() => expect(screen.queryByText("Bio for Sam")).toBeNull());

      // The account check and the new route loader are separate waits.
      // A remount in between must not claim Sam's loader data for Alex.
      watch.observe(document.body, {
        characterData: true,
        childList: true,
        subtree: true,
      });
      await act(async () => session.resolve(ALEX));
      await waitFor(() => expect(loading).toHaveBeenCalled());
      expect(client.getQueryData(["user"])).toEqual(ALEX);
      expect(document.body.textContent).not.toContain("for Sam");
      await act(async () => replacement.resolve());
      await screen.findByText("No such page");
      await screen.findByText("Viewer: Alex");
      expect(seen.length).toBeGreaterThan(0);
      expect(seen.filter((text) => text.includes("for Sam"))).toEqual([]);
    } finally {
      watch.disconnect();
      other.close();
      server.checking = null;
      robin.beforeLoad = null;
      session.resolve(ALEX);
      replacement.resolve();
    }
  });

  it("nor when the second one may not see the profile at all", async () => {
    robin.shownToAlex = false;
    const { seen, stop } = await switchToAlex();
    await screen.findByText("No such page");
    stop();
    expect(seen.length).toBeGreaterThan(0);
    expect(seen.filter((text) => text.includes("for Sam"))).toEqual([]);
  });
});
