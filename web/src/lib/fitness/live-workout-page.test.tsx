// @vitest-environment jsdom
import {
  createMemoryHistory,
  createRootRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { Route } from "@/routes/dashboard/fitness/live";

vi.mock("@/components/fitness/LiveWorkout", () => ({
  LiveWorkout: () => null,
}));
vi.mock("@/components/layout/DocumentTitle", () => ({
  DocumentTitle: () => null,
}));

const path = "/dashboard/fitness/live";
const root = createRootRoute();
const live = Route.update({ path, getParentRoute: () => root } as never);
const tree = root.addChildren([live as never]);

function open(response: Response, search = "start=true") {
  vi.stubGlobal("scrollTo", vi.fn());
  const request = vi
    .fn<typeof fetch>()
    .mockImplementation(async (_url, init) => {
      // Stop at the first attempted write, before the subsequent refetch.
      if (init?.method === "POST") {
        throw new Error("Offline");
      }
      return response;
    });
  vi.stubGlobal("fetch", request);
  const router = createRouter({
    routeTree: tree,
    history: createMemoryHistory({ initialEntries: [`${path}?${search}`] }),
  });
  render(<RouterProvider router={router as never} />);
  return request;
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it.each([
  new Response("<html>Route not found</html>", {
    status: 404,
    headers: { "Content-Type": "text/html" },
  }),
  new Response('{"error":"Workout not found"}', { status: 404 }),
  new Response("{", {
    status: 404,
    headers: { "Content-Type": "application/json" },
  }),
  Response.json({}, { status: 404 }),
  Response.json({ error: "Not found" }, { status: 404 }),
  Response.json(
    { error: "Workout not found", code: "NO_ROUTE" },
    { status: 404 }
  ),
  Response.json({ error: "Workout not found" }),
])(
  "does not POST on ?start=true after a routing or response error %#",
  async (response) => {
    const request = open(response);
    await screen.findByText("Workout isn't available");
    expect(request).toHaveBeenCalledExactlyOnceWith(
      "/api/fitness/live",
      expect.objectContaining({ mode: "same-origin" })
    );
  }
);

it.each([
  ["start=true", null],
  [
    "routine=11111111-1111-4111-8111-111111111111",
    "11111111-1111-4111-8111-111111111111",
  ],
])(
  "starts once for %s on the endpoint's exact empty response",
  async (search, routineId) => {
    const request = open(
      Response.json({ error: "Workout not found" }, { status: 404 }),
      search
    );
    await screen.findByText("Couldn't start a workout.");
    expect(request).toHaveBeenCalledTimes(2);
    expect(request).toHaveBeenLastCalledWith(
      "/api/fitness/live",
      expect.objectContaining({
        method: "POST",
        body: JSON.stringify({ routineId }),
      })
    );
  }
);
