import { describe, expect, it } from "vitest";
import {
  averageOf,
  bucketDailyRows,
  daysInclusive,
} from "@/lib/analytics/area-series";

const range = {
  from: new Date("2026-11-30T05:00:00.000Z"), // Monday Nov 30 in New York
  to: new Date("2026-12-14T04:59:59.000Z"), // Sunday Dec 13 in New York
  timeZone: "America/New_York",
};

describe("bucketDailyRows", () => {
  it("sums counts and averages the days that have a value", () => {
    const points = bucketDailyRows(
      [
        { day: "2026-11-30", values: { calories: 2000, logged: 1 } },
        { day: "2026-12-02", values: { calories: 2400, logged: 1 } },
        { day: "2026-12-03", values: { calories: null, logged: 1 } },
      ],
      { calories: "average", logged: "sum" },
      { ...range, granularity: "week" }
    );

    expect(points).toEqual([
      { ts: "2026-11-30 00:00:00", values: { calories: 2200, logged: 3 } },
      // A quiet week: the count is zero, the average is a gap.
      { ts: "2026-12-07 00:00:00", values: { calories: null, logged: 0 } },
    ]);
  });

  it("rolls days into months", () => {
    const points = bucketDailyRows(
      [
        { day: "2026-11-30", values: { films: 1 } },
        { day: "2026-12-01", values: { films: 1 } },
        { day: "2026-12-12", values: { films: 1 } },
      ],
      { films: "sum" },
      { ...range, granularity: "month" }
    );

    expect(points.map((point) => [point.ts, point.values.films])).toEqual([
      ["2026-11-01 00:00:00", 1],
      ["2026-12-01 00:00:00", 2],
    ]);
  });

  it("starts at the first logged bucket for all time", () => {
    const points = bucketDailyRows(
      [{ day: "2026-12-10", values: { done: 2 } }],
      { done: "sum" },
      {
        ...range,
        from: new Date("2000-01-01T05:00:00.000Z"),
        granularity: "week",
        startAtFirstPoint: true,
      }
    );

    expect(points).toEqual([
      { ts: "2026-12-07 00:00:00", values: { done: 2 } },
    ]);
  });
});

describe("averageOf", () => {
  it("ignores missing values and rounds to two places", () => {
    expect(averageOf([1, null, 2, undefined, 2])).toBe(1.67);
    expect(averageOf([null, undefined])).toBeNull();
  });
});

describe("daysInclusive", () => {
  it("counts both ends", () => {
    expect(daysInclusive("2026-12-01", "2026-12-01")).toBe(1);
    expect(daysInclusive("2026-11-15", "2026-12-14")).toBe(30);
    expect(daysInclusive("2026-12-14", "2026-12-01")).toBe(0);
  });
});
