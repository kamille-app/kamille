import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { ElevationProfile } from "@/components/fitness/ElevationProfile";
import { RouteMap } from "@/components/fitness/RouteMap";

vi.mock("@tanstack/charts/react", () => ({
  Chart: () => {
    throw new TypeError("chart failed to draw");
  },
}));

vi.mock("@/lib/geo/decode-polyline", () => ({
  decodePolyline: () => {
    throw new TypeError("route failed to decode");
  },
  toGeoJsonPositions: () => [],
}));

vi.mock("@/lib/fitness/use-fitness-preferences", () => ({
  useFitnessPreferences: () => ({ data: undefined }),
}));

afterEach(() => vi.restoreAllMocks());

it("shows a note instead of a failing map or chart and keeps the rest", async () => {
  // React reports errors an error boundary caught; keep the test output quiet.
  vi.spyOn(console, "error").mockImplementation(() => {});
  render(
    <QueryClientProvider client={new QueryClient()}>
      <h1>walk</h1>
      <RouteMap polyline="_p~iF~ps|U_ulLnnqC_mqNvxq`@" />
      <ElevationProfile
        series={{
          hasDistance: true,
          samples: [
            { distanceM: 0, elevationM: 2 },
            { distanceM: 500, elevationM: 10 },
          ],
        }}
      />
    </QueryClientProvider>
  );

  expect(
    await screen.findByText("Couldn't draw the elevation chart.")
  ).toBeInTheDocument();
  expect(
    await screen.findByText("Couldn't draw the route map.")
  ).toBeInTheDocument();
  expect(screen.getByRole("heading", { name: "walk" })).toBeInTheDocument();
});
