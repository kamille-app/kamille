/** What signing out leaves behind in the tab, with the real router. */
import {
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
} from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";

const server = vi.hoisted(() => ({
  signedIn: true,
  unavailable: false,
  asked: [] as string[],
}));

vi.mock("./queries", () => ({
  authQueryOptions: () => ({
    queryKey: ["user"],
    queryFn: async () => {
      if (!server.signedIn && server.unavailable) {
        throw new Error("Session unavailable");
      }
      return server.signedIn ? { id: "sam", name: "Sam" } : null;
    },
  }),
}));

import type authClient from "./auth-client";
import { AuthProvider, useAuth } from "./use-auth";

const answer = (from: string) => {
  server.asked.push(from);
  return server.signedIn ? "friends-only run" : "nothing to see";
};

function Profile() {
  const { signOut } = useAuth();
  const loaded = profile.useLoaderData();
  // Kept for a while, as several pages do.
  const { data } = useQuery({
    queryKey: ["profile", "robin"],
    queryFn: async () => answer("query"),
    staleTime: 5 * 60_000,
  });
  return (
    <>
      <p>loader: {loaded}</p>
      <p>query: {data}</p>
      <button onClick={() => void signOut()} type="button">
        Sign out
      </button>
    </>
  );
}

function Landing() {
  const { user } = useAuth();
  return <p>{user ? `Hello ${user.name}` : "Welcome"}</p>;
}

const root = createRootRoute({
  component: () => (
    <AuthProvider
      client={
        {
          signOut: async () => {
            server.signedIn = false;
          },
        } as unknown as typeof authClient
      }
    >
      <Outlet />
    </AuthProvider>
  ),
});
const landing = createRoute({
  getParentRoute: () => root,
  path: "/",
  component: Landing,
});
const profile = createRoute({
  getParentRoute: () => root,
  path: "/u/robin",
  loader: async () => answer("loader"),
  component: Profile,
});

afterEach(() => {
  cleanup();
  server.signedIn = true;
  server.unavailable = false;
  server.asked = [];
});

it(
  "shows nothing of the account after signing out and going back",
  checkSignOut
);

it("forgets the SPA account even if the refresh after sign-out fails", async () => {
  server.unavailable = true;
  await checkSignOut();
});

async function checkSignOut() {
  const client = new QueryClient();
  const router = createRouter({
    routeTree: root.addChildren([landing, profile]),
    history: createMemoryHistory({
      initialEntries: ["/u/robin", "/u/robin?recent=true"],
    }),
  });
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>
  );
  await screen.findByText("query: friends-only run");
  expect(screen.getByText("loader: friends-only run")).toBeInTheDocument();
  server.asked = [];

  fireEvent.click(screen.getByRole("button", { name: "Sign out" }));
  await screen.findByText("Welcome");
  if (server.unavailable) {
    await act(() => client.invalidateQueries({ queryKey: ["user"] }));
    expect(client.getQueryState(["user"])?.status).toBe("error");
  }
  expect(
    client
      .getQueryCache()
      .getAll()
      .map((q) => q.queryKey)
  ).toEqual([["user"]]);
  expect(client.getQueryData(["user"])).toBeNull();
  // The page that was open did not ask again on its way out.
  expect(server.asked).toEqual([]);

  const seen: string[] = [];
  const watch = new MutationObserver(() =>
    seen.push(document.body.textContent ?? "")
  );
  watch.observe(document.body, { childList: true, subtree: true });
  act(() => router.history.back());
  await screen.findByText("query: nothing to see");
  watch.disconnect();
  expect(screen.getByText("loader: nothing to see")).toBeInTheDocument();
  expect(seen.filter((text) => text.includes("friends-only"))).toEqual([]);
}
