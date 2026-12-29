import { describe, expect, it } from "vitest";
import {
  fillSeriesBuckets,
  fillWeeklyWorkouts,
  formatWeekRange,
} from "./week-series";

describe("weekly workout counts", () => {
  const from = new Date("2026-09-07T03:30:00.000Z");
  const to = new Date("2026-10-08T03:59:59.999Z");

  it("sums counts onto Monday and keeps weeks with no workouts", () => {
    const weeks = fillWeeklyWorkouts(
      [
        { ts: "2026-09-20 00:00:00", workouts: "1" },
        { ts: "2026-09-21 00:00:00", workouts: 2 },
        { ts: "2026-09-23 00:00:00", workouts: 1 },
        { ts: "2026-10-06 00:00:00", workouts: "2" },
      ],
      { from, to },
      "America/New_York"
    );

    expect(weeks).toEqual([
      { ts: "2026-08-31 00:00:00", workouts: 0 },
      { ts: "2026-09-07 00:00:00", workouts: 0 },
      { ts: "2026-09-14 00:00:00", workouts: 1 },
      { ts: "2026-09-21 00:00:00", workouts: 3 },
      { ts: "2026-09-28 00:00:00", workouts: 0 },
      { ts: "2026-10-05 00:00:00", workouts: 2 },
    ]);
  });

  it("uses the viewer's calendar day for the range edges", () => {
    const weeks = fillWeeklyWorkouts([], { from, to }, "UTC");

    expect(weeks[0]?.ts).toBe("2026-09-07 00:00:00");
    expect(weeks.at(-1)?.ts).toBe("2026-10-05 00:00:00");
  });

  it("labels a week by its Monday-to-Sunday range", () => {
    expect(formatWeekRange("2026-09-14 00:00:00")).toBe("Sep 14–20");
    expect(formatWeekRange("2026-09-28 00:00:00")).toBe("Sep 28–Oct 4");
    expect(formatWeekRange("2024-06-10 00:00:00", true)).toBe(
      "Jun 10–16, 2024"
    );
  });
});

describe("empty time buckets", () => {
  it("inserts a zero for each missing day in the viewer's zone", () => {
    const series = fillSeriesBuckets(
      [
        { ts: "2026-10-05 00:00:00", volume_kg: 100 },
        { ts: "2026-10-07 00:00:00", volume_kg: 50 },
      ],
      {
        from: new Date("2026-10-05T04:00:00.000Z"),
        to: new Date("2026-10-08T03:59:59.999Z"),
      },
      "America/New_York",
      "day",
      (ts) => ({ ts, volume_kg: 0 })
    );

    expect(series).toEqual([
      { ts: "2026-10-05 00:00:00", volume_kg: 100 },
      { ts: "2026-10-06 00:00:00", volume_kg: 0 },
      { ts: "2026-10-07 00:00:00", volume_kg: 50 },
    ]);
  });

  it("inserts a zero for a month with no workouts", () => {
    const series = fillSeriesBuckets(
      [{ ts: "2026-10-01 00:00:00", volume_kg: 10 }],
      {
        from: new Date("2026-09-15T04:00:00.000Z"),
        to: new Date("2026-10-08T03:59:59.999Z"),
      },
      "America/New_York",
      "month",
      (ts) => ({ ts, volume_kg: 0 })
    );

    expect(series).toEqual([
      { ts: "2026-09-01 00:00:00", volume_kg: 0 },
      { ts: "2026-10-01 00:00:00", volume_kg: 10 },
    ]);
  });

  it("starts at the first workout and keeps later gaps", () => {
    const series = fillSeriesBuckets(
      [
        { ts: "2024-03-01 00:00:00", volume_kg: 10 },
        { ts: "2024-05-01 00:00:00", volume_kg: 20 },
      ],
      {
        from: new Date("2000-01-01T05:00:00.000Z"),
        to: new Date("2024-06-01T03:59:59.999Z"),
      },
      "America/New_York",
      "month",
      (ts) => ({ ts, volume_kg: 0 }),
      { startAtFirstPoint: true }
    );

    expect(series.map((point) => point.ts)).toEqual([
      "2024-03-01 00:00:00",
      "2024-04-01 00:00:00",
      "2024-05-01 00:00:00",
    ]);
    expect(series[1]?.volume_kg).toBe(0);
  });

  it("keeps the most recent buckets when the range is longer than the cap", () => {
    const series = fillSeriesBuckets(
      [{ ts: "2026-10-07 00:00:00", volume_kg: 5 }],
      {
        from: new Date("2000-01-01T00:00:00.000Z"),
        to: new Date("2026-10-07T23:59:59.999Z"),
      },
      "UTC",
      "day",
      (ts) => ({ ts, volume_kg: 0 })
    );

    expect(series).toHaveLength(1400);
    expect(series[0]?.ts).toBe("2022-12-08 00:00:00");
    expect(series.at(-1)?.ts).toBe("2026-10-07 00:00:00");
    expect(series.at(-1)?.volume_kg).toBe(5);
  });
});
