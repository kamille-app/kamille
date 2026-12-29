import { describe, expect, it } from "vitest";
import {
  downsampleElevationSeries,
  extractAltitudeStream,
} from "./elevation-profile";

describe("extractAltitudeStream", () => {
  it("returns null when detailJson has no altitude stream", () => {
    expect(extractAltitudeStream(null)).toBeNull();
    expect(extractAltitudeStream({})).toBeNull();
    expect(
      extractAltitudeStream({
        elev_high: 100,
        elev_low: 10,
        total_elevation_gain: 90,
      })
    ).toBeNull();
  });

  it("reads streams.altitude / streams.distance objects", () => {
    const series = extractAltitudeStream({
      streams: {
        altitude: { data: [10, 20, 15] },
        distance: { data: [0, 100, 200] },
      },
    });

    expect(series).toEqual({
      hasDistance: true,
      samples: [
        { distanceM: 0, elevationM: 10 },
        { distanceM: 100, elevationM: 20 },
        { distanceM: 200, elevationM: 15 },
      ],
    });
  });

  it("falls back to sample index when distance is missing", () => {
    const series = extractAltitudeStream({
      altitude: [5, 8, 6],
    });

    expect(series).toEqual({
      hasDistance: false,
      samples: [
        { distanceM: 0, elevationM: 5 },
        { distanceM: 1, elevationM: 8 },
        { distanceM: 2, elevationM: 6 },
      ],
    });
  });

  it("reads a streams array with typed entries", () => {
    const series = extractAltitudeStream({
      streams: [
        { type: "distance", data: [0, 50] },
        { type: "altitude", data: [100, 120] },
      ],
    });

    expect(series?.hasDistance).toBe(true);
    expect(series?.samples).toEqual([
      { distanceM: 0, elevationM: 100 },
      { distanceM: 50, elevationM: 120 },
    ]);
  });

  it("rejects a single altitude sample", () => {
    expect(extractAltitudeStream({ altitude: [42] })).toBeNull();
  });
});

describe("downsampleElevationSeries", () => {
  it("keeps short series unchanged", () => {
    const series = {
      hasDistance: true,
      samples: [
        { distanceM: 0, elevationM: 1 },
        { distanceM: 1, elevationM: 2 },
      ],
    };
    expect(downsampleElevationSeries(series, 10)).toBe(series);
  });

  it("keeps first and last samples when downsampling", () => {
    const samples = Array.from({ length: 21 }, (_, i) => ({
      distanceM: i * 10,
      elevationM: i,
    }));
    const result = downsampleElevationSeries({ samples, hasDistance: true }, 5);

    expect(result.samples).toHaveLength(5);
    expect(result.samples[0]).toEqual({ distanceM: 0, elevationM: 0 });
    expect(result.samples.at(-1)).toEqual({
      distanceM: 200,
      elevationM: 20,
    });
  });
});
