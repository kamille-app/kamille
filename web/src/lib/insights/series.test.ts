import { describe, expect, it } from "vitest";
import {
  axisFor,
  formatChange,
  formatClock,
  formatHours,
  MEASURES,
  roundTo,
  sameScale,
} from "@/lib/insights/measures";
import {
  bucketsFor,
  bucketValues,
  type InsightsData,
  pairedDays,
  valueOn,
} from "@/lib/insights/series";

const data: InsightsData = {
  // A Friday. The history starts on a Wednesday.
  today: "2026-12-18",
  firstDay: "2026-11-25",
  values: {
    sleep: { "2026-11-30": 7, "2026-12-01": 8, "2026-12-02": 9 },
    training: { "2026-12-01": 1, "2026-12-03": 0.5, "2026-12-18": 3 },
    weight: { "2026-12-09": 81.2 },
  },
  books: [],
};

describe("days", () => {
  it("knows a real zero from a day nothing was recorded", () => {
    expect(valueOn(data, "training", "2026-12-02")).toBe(0);
    expect(valueOn(data, "sleep", "2026-12-03")).toBeNull();
  });

  it("leaves out today and days before the history", () => {
    expect(valueOn(data, "training", "2026-12-18")).toBeNull();
    expect(valueOn(data, "training", "2026-11-24")).toBeNull();
  });

  it("pairs a day with the day after it", () => {
    expect(pairedDays(data, "training", "sleep", "30d", 1)).toEqual([
      { day: "2026-11-29", a: 0, b: 7 },
      { day: "2026-11-30", a: 0, b: 8 },
      { day: "2026-12-01", a: 1, b: 9 },
    ]);
  });
});

describe("weeks", () => {
  it("holds only whole weeks of the history", () => {
    expect(bucketsFor(data, "12w")).toEqual([
      { start: "2026-11-30", end: "2026-12-06" },
      { start: "2026-12-07", end: "2026-12-13" },
    ]);
    // On a Monday the week that ended yesterday is whole.
    expect(bucketsFor({ ...data, today: "2026-12-21" }, "12w").at(-1)).toEqual({
      start: "2026-12-14",
      end: "2026-12-20",
    });
  });

  it("adds up totals, averages the rest, and leaves a gap for too little", () => {
    const weeks = bucketsFor(data, "6m");
    expect(bucketValues(data, "training", weeks)).toEqual([1.5, 0]);
    expect(bucketValues(data, "sleep", weeks)).toEqual([8, null]);
    expect(bucketValues(data, "weight", weeks)).toEqual([null, 81.2]);
  });

  it("shows 30 days, or as many as there are", () => {
    expect(bucketsFor(data, "30d")).toHaveLength(23);
  });
});

describe("text and scales", () => {
  it("writes hours, clock times and changes", () => {
    expect([0, 0.75, 2, 7.0833].map(formatHours)).toEqual([
      "0m",
      "45m",
      "2h",
      "7h 5m",
    ]);
    expect([-0.75, 0, 0.5, 12, 13.25].map(formatClock)).toEqual([
      "11:15 PM",
      "12:00 AM",
      "12:30 AM",
      "12:00 PM",
      "1:15 PM",
    ]);
    expect(formatChange(MEASURES.bedtime, -0.75)).toBe("45m");
    expect(formatChange(MEASURES.recovery, 1)).toBe("1 point");
    expect(roundTo(80.1000001, 0.1)).toBe(80.1);
  });

  it("shares a scale only for the same unit and the same kind of number", () => {
    expect(sameScale(MEASURES.eaten, MEASURES.burned)).toBe(true);
    expect(sameScale(MEASURES.training, MEASURES.watched)).toBe(true);
    expect(sameScale(MEASURES.sleep, MEASURES.training)).toBe(false);
  });

  it("starts totals at zero and gives readable ticks", () => {
    expect(axisFor([2.2, 5.8], MEASURES.training)).toEqual({
      domain: [0, 6],
      ticks: [0, 2, 4, 6],
    });
    expect(axisFor([51, 68], MEASURES.recovery).domain).toEqual([50, 70]);
    expect(axisFor([], MEASURES.protein).ticks.length).toBeGreaterThan(1);
    expect(axisFor([80, 80], MEASURES.weight).domain[0]).toBe(80);
  });
});
