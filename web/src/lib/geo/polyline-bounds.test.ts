import { describe, expect, it } from "vitest";
import { polylineBounds } from "./polyline-bounds";

describe("polylineBounds", () => {
  it("returns null for an empty list", () => {
    expect(polylineBounds([])).toBeNull();
  });

  it("returns equal min/max for a single point", () => {
    expect(polylineBounds([[10, 20]])).toEqual({
      minLat: 10,
      maxLat: 10,
      minLng: 20,
      maxLng: 20,
    });
  });

  it("computes axis-aligned bounds", () => {
    expect(
      polylineBounds([
        [38.5, -120.2],
        [40.7, -120.95],
        [43.252, -126.453],
      ])
    ).toEqual({
      minLat: 38.5,
      maxLat: 43.252,
      minLng: -126.453,
      maxLng: -120.2,
    });
  });
});
