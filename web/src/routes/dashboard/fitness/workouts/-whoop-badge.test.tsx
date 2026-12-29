/**
 * A workout's Whoop badge is kept for a few minutes, but not past a Whoop
 * sync or disconnect.
 */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import type { ComponentType, ReactNode } from "react";
import { afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";
import { refreshBodyWeight } from "@/components/health/refresh-body-weight";

const badge = { recoveryScore: 81, strain: 12.4 };
const loaded = {
  activity: {
    id: "run",
    title: "River run",
    sport: "strength",
    source: "manual",
    providerSlug: null,
    startTime: "2026-12-22T09:00:00.000Z",
    startTimeUtc: "2026-12-22T09:00:00.000Z",
    endTime: null,
    durationSec: 1800,
    createdAt: "2026-12-22T09:00:00.000Z",
    elevationProfile: null,
  },
  sets: [],
  setsCount: 0,
  volumeKg: 0,
  // Read on hovering the link, before the change below.
  whoop: badge,
  knowsTimeZone: true,
  strava: null,
  hevy: null,
};

vi.mock("@tanstack/react-router", async (importOriginal) => ({
  ...(await importOriginal<object>()),
  Link: ({ children }: { children: ReactNode }) => <a href="/">{children}</a>,
  useRouter: () => ({ invalidate: async () => {} }),
  useNavigate: () => () => {},
  createFileRoute: () => (options: object) => ({
    options,
    useParams: () => ({ id: "run" }),
    useLoaderData: () => loaded,
    useMatch: () => Date.now(),
  }),
}));

import { Route } from "./$id";

const Page = Route.options.component as ComponentType & {
  preload?: () => Promise<unknown>;
};
beforeAll(async () => {
  await Page.preload?.();
}, 30_000);

let whoop: typeof badge | null = null;
let asked = 0;
let down = false;

beforeEach(() => {
  whoop = badge;
  asked = 0;
  down = false;
  vi.stubGlobal("fetch", async (input: string) => {
    if (!String(input).startsWith("/api/fitness/workouts/run")) {
      return Response.json({});
    }
    asked += 1;
    if (down) {
      return new Response("no", { status: 500 });
    }
    return Response.json({ whoop });
  });
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

async function open(client: QueryClient) {
  const view = render(
    <QueryClientProvider client={client}>
      <Page />
    </QueryClientProvider>
  );
  await screen.findAllByText("River run");
  await waitFor(() => expect(client.isFetching()).toBe(0));
  return view;
}

const newClient = () =>
  new QueryClient({ defaultOptions: { queries: { retry: false } } });

it("keeps the badge, until Whoop is synced or disconnected", async () => {
  const client = newClient();
  (await open(client)).unmount();
  expect(asked).toBe(1);

  const again = await open(client);
  expect(screen.getByText(/81/)).toBeInTheDocument();
  expect(asked).toBe(1);
  again.unmount();

  whoop = null;
  await refreshBodyWeight(client);
  await open(client);
  expect(asked).toBe(2);
  expect(screen.queryByText(/81/)).not.toBeInTheDocument();
});

it("does not take the badge from a page loaded before the change", async () => {
  whoop = null;
  const client = newClient();
  await refreshBodyWeight(client);
  await open(client);
  expect(screen.queryByText(/81/)).not.toBeInTheDocument();
});

it.each([
  ["the request failed", () => (down = true)],
  ["Whoop had nothing yet", () => (whoop = null)],
])("asks again on opening after %s", async (_why, miss) => {
  miss();
  const client = newClient();
  const first = await open(client);
  expect(screen.queryByText(/81/)).not.toBeInTheDocument();
  first.unmount();

  down = false;
  whoop = badge;
  await open(client);
  expect(asked).toBe(2);
  expect(screen.getByText(/81/)).toBeInTheDocument();
});
