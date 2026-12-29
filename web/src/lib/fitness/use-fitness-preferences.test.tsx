/**
 * Two people use one browser, one after the other. The units kept in it are a
 * copy of one account's choice, for when the server does not answer.
 */
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, renderHook, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { useFitnessPreferences } from "@/lib/fitness/use-fitness-preferences";

const POUNDS = {
  fitnessWeightUnit: "lbs",
  fitnessDistanceUnit: "mi",
  fitnessElevationUnit: "ft",
};
const METRIC = {
  fitnessWeightUnit: "kg",
  fitnessDistanceUnit: "km",
  fitnessElevationUnit: "m",
};

const server = {
  account: "sam",
  down: false,
  saved: {} as Record<string, typeof POUNDS | undefined>,
  posted: [] as unknown[],
};

beforeEach(() => {
  window.localStorage.clear();
  // Sam chose pounds and miles. Alex never opened these settings.
  Object.assign(server, {
    account: "sam",
    down: false,
    saved: { sam: POUNDS },
    posted: [],
  });
  vi.stubGlobal("fetch", async (_url: string, init?: RequestInit) => {
    if (server.down) {
      return new Response("no", { status: 500 });
    }
    if (init?.method === "POST") {
      const patch = JSON.parse(String(init.body)) as typeof POUNDS;
      server.posted.push({ account: server.account, patch });
      server.saved[server.account] = patch;
    }
    const saved = server.saved[server.account];
    return Response.json({
      ...(saved ?? METRIC),
      saved: {
        fitnessWeightUnit: Boolean(saved),
        fitnessDistanceUnit: Boolean(saved),
        fitnessElevationUnit: Boolean(saved),
      },
    });
  });
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

/** Loads the app as this account and answers the units it shows. */
async function unitsAs(account: string, lookupTakes = 0) {
  server.account = account;
  const client = new QueryClient();
  void client.prefetchQuery({
    queryKey: ["user"],
    queryFn: async () => {
      await new Promise((resolve) => setTimeout(resolve, lookupTakes));
      return { id: account };
    },
  });
  const page = renderHook(useFitnessPreferences, {
    wrapper: ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    ),
  });
  await waitFor(() => expect(page.result.current.isPending).toBe(false));
  page.unmount();
  return page.result.current.data;
}

it("does not save one account's units to the next one", async () => {
  expect(await unitsAs("sam")).toEqual(POUNDS);
  expect(await unitsAs("alex")).toEqual(METRIC);
  expect(server.posted).toEqual([]);
  expect(server.saved.alex).toBeUndefined();
});

it("does not show them to the next one while the server is down", async () => {
  await unitsAs("sam");
  server.down = true;
  expect(await unitsAs("alex")).toBeUndefined();
});

it("still shows an account its own units while the server is down", async () => {
  await unitsAs("sam");
  server.down = true;
  // Also when who is signed in is answered later than the units.
  expect(await unitsAs("sam", 30)).toEqual(POUNDS);
});

it("leaves a copy alone that does not say whose it is", async () => {
  window.localStorage.setItem("kamille.fitness-units", JSON.stringify(POUNDS));
  expect(await unitsAs("alex")).toEqual(METRIC);
  server.down = true;
  expect(await unitsAs("alex")).toEqual(METRIC);
  expect(server.posted).toEqual([]);
});

it("shows the server's units without waiting for who is signed in", async () => {
  server.account = "sam";
  let answer = (_user: { id: string }) => {};
  const client = new QueryClient();
  void client.prefetchQuery({
    queryKey: ["user"],
    queryFn: () =>
      new Promise<{ id: string }>((resolve) => {
        answer = resolve;
      }),
  });
  const page = renderHook(useFitnessPreferences, {
    wrapper: ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    ),
  });
  await waitFor(() => expect(page.result.current.data).toEqual(POUNDS));
  expect(window.localStorage).toHaveLength(0);
  // The copy is kept once the account is known.
  answer({ id: "sam" });
  await waitFor(() => expect(window.localStorage).toHaveLength(1));
});
