import { describe, expect, it } from "vitest";
import {
  addRating,
  averageRating,
  emptyDistribution,
  hoursFromMinutes,
} from "@/lib/watching/stats";

describe("watching stats math", () => {
  it("averages half-star ratings and ignores an empty year", () => {
    expect(averageRating([])).toBeNull();
    expect(averageRating([8, 10])).toBe(9);
    expect(averageRating([7, 8, 8])).toBe(7.67);
  });

  it("turns minutes into hours at two decimal places", () => {
    expect(hoursFromMinutes(270)).toBe(4.5);
    expect(hoursFromMinutes(90)).toBe(1.5);
    expect(hoursFromMinutes(1)).toBe(0.02);
  });

  it("fills ten half-star buckets", () => {
    const distribution = emptyDistribution();
    addRating(distribution, 1);
    addRating(distribution, 10);
    addRating(distribution, 10);
    addRating(distribution, 0);
    addRating(distribution, 11);
    expect(distribution).toEqual({
      1: 1,
      2: 0,
      3: 0,
      4: 0,
      5: 0,
      6: 0,
      7: 0,
      8: 0,
      9: 0,
      10: 2,
    });
  });
});
