import { describe, expect, it } from "vitest";
import { decodePolyline, toGeoJsonPositions } from "./decode-polyline";

describe("decodePolyline", () => {
  it("decodes the Google docs sample polyline", () => {
    // From Google Encoded Polyline Algorithm documentation
    const encoded = "_p~iF~ps|U_ulLnnqC_mqNvxq`@";
    expect(decodePolyline(encoded)).toEqual([
      [38.5, -120.2],
      [40.7, -120.95],
      [43.252, -126.453],
    ]);
  });

  it("returns an empty array for empty input", () => {
    expect(decodePolyline("")).toEqual([]);
  });

  it("decodes a single-point polyline", () => {
    // Encoded from (0, 0) — just the terminating characters for zero deltas
    const points = decodePolyline("??");
    expect(points).toHaveLength(1);
    expect(points[0]?.[0]).toBeCloseTo(0);
    expect(points[0]?.[1]).toBeCloseTo(0);
  });
});

describe("toGeoJsonPositions", () => {
  it("swaps lat/lng to GeoJSON order", () => {
    expect(
      toGeoJsonPositions([
        [38.5, -120.2],
        [40.7, -120.95],
      ])
    ).toEqual([
      [-120.2, 38.5],
      [-120.95, 40.7],
    ]);
  });
});
