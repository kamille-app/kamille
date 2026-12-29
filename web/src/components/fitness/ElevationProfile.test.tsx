import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import {
  ElevationProfile,
  elevationChartRows,
} from "@/components/fitness/ElevationProfile";
import {
  downsampleElevationSeries,
  extractAltitudeStream,
} from "@/lib/geo/elevation-profile";

const units = vi.hoisted(() => ({ distance: "km", elevation: "m" }));
vi.mock("@/lib/fitness/use-fitness-preferences", () => ({
  useFitnessPreferences: () => ({
    data: {
      fitnessWeightUnit: "kg",
      fitnessDistanceUnit: units.distance,
      fitnessElevationUnit: units.elevation,
    },
  }),
}));

/**
 * Shaped like the Strava walk that crashed its workout page: 4,866 one-second
 * samples, 1.7–45.1 m altitude, 0–7,446.5 m distance, built by the server's
 * own extract + downsample-to-240 path. It includes a two-minute stop, where
 * Strava's distance stream repeats the same value every second.
 */
function walkSeries() {
  const n = 4866;
  const stopStart = 2000;
  const stopEnd = 2120;
  const moving = n - 1 - (stopEnd - stopStart);
  const altitude = Array.from(
    { length: n },
    (_, i) => 1.7 + 43.4 * Math.abs(Math.sin((i / (n - 1)) * Math.PI * 1.5))
  );
  const distance = Array.from({ length: n }, (_, i) => {
    const moved =
      i <= stopStart ? i : i <= stopEnd ? stopStart : i - (stopEnd - stopStart);
    return (7446.5 * moved) / moving;
  });
  const series = extractAltitudeStream({
    streams: { altitude: { data: altitude }, distance: { data: distance } },
  });
  if (!series) throw new Error("expected an altitude series");
  return downsampleElevationSeries(series, 240);
}

for (const [distance, elevation] of [
  ["km", "m"],
  ["mi", "ft"],
] as const) {
  it(`keeps x strictly increasing for a walk with a stop in ${distance}/${elevation}`, () => {
    const rows = elevationChartRows(walkSeries(), distance, elevation);
    expect(rows.length).toBeGreaterThan(100);
    for (let i = 1; i < rows.length; i++) {
      expect(rows[i]!.x).toBeGreaterThan(rows[i - 1]!.x);
    }
    expect(rows[0]!.x).toBe(0);
  });

  it(`draws the elevation chart for a walk with a stop in ${distance}/${elevation}`, async () => {
    units.distance = distance;
    units.elevation = elevation;
    const errors: unknown[] = [];
    const onError = (event: ErrorEvent) => errors.push(event.error);
    window.addEventListener("error", onError);
    try {
      const { container } = render(
        <QueryClientProvider client={new QueryClient()}>
          <ElevationProfile series={walkSeries()} />
        </QueryClientProvider>
      );
      await waitFor(() =>
        expect(container.querySelector("svg")).not.toBe(null)
      );
      expect(container.textContent).toContain("Elevation");
      expect(container.textContent).not.toContain("Couldn't draw");
      expect(errors).toEqual([]);
    } finally {
      window.removeEventListener("error", onError);
    }
  });
}
