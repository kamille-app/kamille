import {
  focusManager,
  QueryClient,
  QueryClientProvider,
} from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRouteWithContext,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
  useBlocker,
  useLoaderData,
} from "@tanstack/react-router";
import {
  act,
  cleanup,
  fireEvent,
  render,
  waitFor,
  within,
} from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  resetTimeZoneSync,
  timeZoneCheckedThisLoad,
} from "@/components/layout/TimeZoneSync";
import type authClient from "./auth-client";
import { AuthProvider, useAuth } from "./use-auth";
import { Route as dashboardRoute } from "@/routes/dashboard";

vi.mock("@/components/layout/AppShell", () => ({
  AppShell: ({ children }: { children: ReactNode }) => <>{children}</>,
}));
const sam = { id: "sam", name: "Sam", email: "sam@example.com" };
const ben = { id: "ben", name: "Ben", email: "ben@example.com" };
let cookie: typeof sam | null;
let unavailable: boolean;
let landingReady: Promise<void>;
let dirty: boolean;
const check = vi.fn(async () => {
  if (unavailable) return new Response(null, { status: 503 });
  return Response.json({ user: cookie }, { status: cookie ? 200 : 401 });
});
const loaded = vi.fn();
const block = vi.fn(() => dirty);
const client = {
  signOut: async () => {
    cookie = null;
  },
} as unknown as typeof authClient;

const shown = vi.fn();
function Form() {
  const { user } = useLoaderData({ from: "/dashboard" });
  shown(user.id);
  const { signOut } = useAuth();
  useBlocker({ shouldBlockFn: block });
  return (
    <>
      <label>
        {user.name}'s draft
        <input />
      </label>
      <button type="button" onClick={() => void signOut()}>
        Sign out
      </button>
    </>
  );
}

const root = createRootRouteWithContext<{ queryClient: QueryClient }>()({
  component: () => (
    <AuthProvider client={client}>
      <Outlet />
    </AuthProvider>
  ),
});
const home = createRoute({
  getParentRoute: () => root,
  path: "/",
  loader: () => landingReady,
  component: () => <p>Welcome</p>,
});
const dashboard = dashboardRoute.update({
  id: "/dashboard",
  path: "/dashboard",
  getParentRoute: () => root,
} as never);
const pages = ["books", "feed", "settings"].map((path) =>
  createRoute({
    getParentRoute: () => dashboard as never,
    path,
    loader: () => loaded(path, cookie?.id),
    component: Form,
  } as never)
);
const tree = root.addChildren([
  home,
  (dashboard as unknown as typeof root).addChildren(pages as never) as never,
]);

function startTab() {
  const queryClient = new QueryClient();
  const router = createRouter({
    routeTree: tree,
    context: { queryClient },
    history: createMemoryHistory({ initialEntries: ["/dashboard/books"] }),
    defaultPreload: "intent",
    defaultPendingMs: 30_000,
  });
  const { container } = render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>
  );
  return { router, queryClient, view: within(container) };
}

async function tab() {
  const { router, queryClient, view } = startTab();
  await view.findByLabelText("Sam's draft");
  queryClient.setQueryData(["private"], "Sam's data");
  return { router, queryClient, view };
}

beforeEach(() => {
  resetTimeZoneSync();
  cookie = sam;
  dirty = false;
  unavailable = false;
  landingReady = Promise.resolve();
  vi.stubGlobal("fetch", check);
});
afterEach(() => {
  cleanup();
  focusManager.setFocused(undefined);
  vi.clearAllMocks();
  vi.unstubAllGlobals();
});

it("checks on each child navigation, before allowing any child loader", async () => {
  const { router, view, queryClient } = await tab();
  await act(() => router.navigate({ to: "/dashboard/feed" } as never));
  expect(check).toHaveBeenCalledTimes(2);
  expect(loaded).toHaveBeenCalledWith("feed", "sam");
  cookie = null;
  await act(() => router.navigate({ to: "/dashboard/settings" } as never));
  await view.findByText("Welcome");
  expect(check).toHaveBeenCalledTimes(3);
  expect(loaded).toHaveBeenCalledTimes(2);
  expect(router.state.location.search).toMatchObject({
    redirect: "/dashboard/settings",
  });
  expect(queryClient.getQueryData(["private"])).toBeUndefined();
});

it("does not let an intent preload authorize the subsequent click", async () => {
  const { router, view } = await tab();
  await act(() => router.preloadRoute({ to: "/dashboard/feed" } as never));
  expect(loaded).toHaveBeenCalledTimes(1);
  cookie = null;
  await act(() => router.navigate({ to: "/dashboard/feed" } as never));
  await view.findByText("Welcome");
  expect(loaded).toHaveBeenCalledTimes(1);
  expect(router.state.location.search).toMatchObject({
    redirect: "/dashboard/feed",
  });
});

it("loads the account at click time when the cookie changed since hover", async () => {
  const { router, view, queryClient } = await tab();
  fireEvent.change(view.getByLabelText("Sam's draft"), {
    target: { value: "private" },
  });
  await act(() => router.preloadRoute({ to: "/dashboard/feed" } as never));
  cookie = ben;
  await act(() => router.navigate({ to: "/dashboard/feed" } as never));
  expect(await view.findByLabelText("Ben's draft")).toHaveValue("");
  expect(loaded).not.toHaveBeenCalledWith("feed", "sam");
  expect(loaded).toHaveBeenCalledWith("feed", "ben");
  expect(router.state.location.pathname).toBe("/dashboard/feed");
  expect(queryClient.getQueryData(["private"])).toBeUndefined();
});

it("hides the old dashboard while reading the new account's zone after a switch", async () => {
  const full = Promise.withResolvers<Response>();
  const requests: string[] = [];
  const saved: string[] = [];
  vi.stubGlobal("fetch", async (url: string, init: RequestInit) => {
    if (url === "/api/settings/timezone" && init.method === "PUT") {
      saved.push(cookie!.id);
      return Response.json({});
    }
    requests.push(url);
    if (url === "/api/dashboard/bootstrap?timeZone=0") {
      return Response.json({ user: cookie });
    }
    return cookie === sam
      ? Response.json({ user: sam, storedTimeZone: null })
      : full.promise;
  });
  const { queryClient, view } = await tab();
  expect(saved).toEqual(["sam"]);
  cookie = ben;
  await act(() => queryClient.invalidateQueries({ queryKey: ["user"] }));
  await waitFor(() =>
    expect(requests).toEqual([
      "/api/dashboard/bootstrap",
      "/api/dashboard/bootstrap?timeZone=0",
      "/api/dashboard/bootstrap",
    ])
  );
  expect(queryClient.getQueryData(["user"])).toMatchObject(ben);
  expect(view.queryByRole("textbox")).toBeNull();
  expect(queryClient.getQueryData(["private"])).toBeUndefined();
  full.resolve(Response.json({ user: ben, storedTimeZone: null }));
  await view.findByLabelText("Ben's draft");
  expect(saved).toEqual(["sam", "ben"]);
  expect(timeZoneCheckedThisLoad(ben.id)).toBe(true);
});

it("preserves drafts through an outage and clears them on account switch or 401 on focus", async () => {
  const { view, queryClient } = await tab();
  const draft = view.getByLabelText("Sam's draft");
  fireEvent.change(draft, { target: { value: "private" } });
  function focus() {
    act(() => {
      focusManager.setFocused(false);
      focusManager.setFocused(true);
    });
  }
  unavailable = true;
  focus();
  await waitFor(() =>
    expect(queryClient.getQueryState(["user"])?.status).toBe("error")
  );
  expect(view.getByLabelText("Sam's draft")).toHaveValue("private");
  unavailable = false;
  cookie = ben;
  focus();
  expect(await view.findByLabelText("Ben's draft")).toHaveValue("");
  expect(queryClient.getQueryData(["private"])).toBeUndefined();
  queryClient.setQueryData(["private"], "Ben's data");
  cookie = null;
  focus();
  await view.findByText("Welcome");
  expect(view.queryByRole("textbox")).toBeNull();
  expect(queryClient.getQueryData(["private"])).toBeUndefined();
});

it("clears both tabs despite dirty blockers and a slow landing page", async () => {
  const first = await tab();
  const second = await tab();
  dirty = true;
  // An ordinary navigation is blocked by this same dirty form.
  await act(async () => {
    first.router.history.push("/dashboard/feed");
  });
  expect(block).toHaveBeenCalled();
  expect(first.router.state.location.pathname).toBe("/dashboard/books");
  block.mockClear();
  let release = () => {};
  landingReady = new Promise<void>((resolve) => {
    release = resolve;
  });
  fireEvent.click(first.view.getByRole("button", { name: "Sign out" }));
  try {
    await waitFor(() => {
      for (const { view, queryClient } of [first, second]) {
        expect(view.queryByRole("textbox")).toBeNull();
        expect(queryClient.getQueryData(["user"])).toBeNull();
        expect(queryClient.getQueryData(["private"])).toBeUndefined();
      }
    });
    expect(block).not.toHaveBeenCalled();
  } finally {
    await act(async () => release());
  }
  for (const { router, view } of [first, second]) {
    await view.findByText("Welcome");
    expect(router.history.length).toBe(1);
  }
});

it.each(["switch", "sign-out", "outage"])(
  "rechecks a cross-tab %s between bootstrap and the provider without showing the previous dashboard",
  async (change) => {
    // Hold the child loader after beforeLoad has already accepted Sam.
    const child = Promise.withResolvers<void>();
    loaded.mockReturnValueOnce(child.promise);
    const other = new BroadcastChannel("kamille.account");
    const { queryClient, view, router } = startTab();
    try {
      await waitFor(() => expect(loaded).toHaveBeenCalledWith("books", sam.id));
      expect(queryClient.getQueryState(["user"])?.fetchStatus).toBe("idle");
      expect(
        queryClient
          .getQueryCache()
          .find({ queryKey: ["user"] })
          ?.getObserversCount()
      ).toBe(0);
      queryClient.setQueryData(["private"], "Sam's data");
      cookie = change === "sign-out" ? null : ben;
      unavailable = change === "outage";
      other.postMessage(cookie?.id ?? null);
      await waitFor(() =>
        expect(queryClient.getQueryState(["user"])?.isInvalidated).toBe(true)
      );
      expect(check).toHaveBeenCalledTimes(1);
      await act(async () => child.resolve());
      if (change === "outage") {
        const retry = await view.findByRole("button", { name: "Try again" });
        expect(view.queryByRole("textbox")).toBeNull();
        unavailable = false;
        fireEvent.click(retry);
      }
      if (change === "sign-out") {
        await view.findByText("Welcome");
        expect(router.state.location.search).toMatchObject({
          redirect: "/dashboard/books",
        });
      } else {
        await view.findByLabelText("Ben's draft");
        expect(loaded).toHaveBeenCalledWith("books", ben.id);
      }
      expect(shown).not.toHaveBeenCalledWith(sam.id);
      expect(queryClient.getQueryData(["private"])).toBeUndefined();
    } finally {
      child.resolve();
      other.close();
    }
  }
);

it.each(["sign-out", "switch"])(
  "hides a mounted account during a cross-tab %s even if the session check fails",
  async (change) => {
    const { view, queryClient } = await tab();
    const other = new BroadcastChannel("kamille.account");
    const pending = Promise.withResolvers<Response>();
    try {
      fireEvent.change(view.getByLabelText("Sam's draft"), {
        target: { value: "private" },
      });
      const calls = check.mock.calls.length;
      check.mockReturnValueOnce(pending.promise);
      cookie = change === "sign-out" ? null : ben;
      other.postMessage(cookie?.id ?? null);
      await waitFor(() =>
        expect(check.mock.calls.length).toBeGreaterThan(calls)
      );
      expect(view.queryByRole("textbox")).toBeNull();
      await act(async () =>
        pending.resolve(new Response(null, { status: 503 }))
      );
      const retry = await view.findByRole("button", { name: "Try again" });
      expect(view.queryByRole("textbox")).toBeNull();
      expect(queryClient.getQueryData(["user"])).toMatchObject(sam);
      fireEvent.click(retry);
      if (cookie)
        expect(await view.findByLabelText("Ben's draft")).toHaveValue("");
      else await view.findByText("Welcome");
      expect(queryClient.getQueryData(["private"])).toBeUndefined();
    } finally {
      pending.resolve(new Response(null, { status: 503 }));
      other.close();
    }
  }
);
