import { describe, expect, it } from "vitest";
import { pointsToSvgPath, polylineToSvgPath } from "./polyline-svg-path";

describe("polylineToSvgPath", () => {
  it("returns null for empty or single-point polylines", () => {
    expect(polylineToSvgPath("")).toBeNull();
    expect(pointsToSvgPath([[0, 0]])).toBeNull();
  });

  it("builds a path for the Google docs sample", () => {
    const result = polylineToSvgPath("_p~iF~ps|U_ulLnnqC_mqNvxq`@", {
      width: 100,
      height: 50,
      padding: 5,
    });

    expect(result).not.toBeNull();
    expect(result?.width).toBe(100);
    expect(result?.height).toBe(50);
    expect(result?.d.startsWith("M")).toBe(true);
    expect(result?.d.includes(" L")).toBe(true);
    // Three points → one M and two L commands
    expect(result?.d.match(/[ML]/g)?.length).toBe(3);
  });

  it("keeps coordinates inside the padded viewBox", () => {
    const result = pointsToSvgPath(
      [
        [0, 0],
        [0, 10],
        [10, 10],
      ],
      { width: 100, height: 100, padding: 10 }
    );

    expect(result).not.toBeNull();
    const numbers = result!.d.match(/-?\d+(?:\.\d+)?/g)?.map(Number) ?? [];
    for (const value of numbers) {
      expect(value).toBeGreaterThanOrEqual(10 - 0.01);
      expect(value).toBeLessThanOrEqual(90 + 0.01);
    }
  });
});
