import { describe, expect, it } from "vitest";
import {
  feedDayLabel,
  formatFeedTime,
  groupFeedByDay,
  UNDATED_DAY,
} from "./group-by-day";

// Local wall-clock instants, so the test passes in any time zone.
function at(day: number, hour: number, minute = 0, month = 11, year = 2026) {
  return new Date(year, month, day, hour, minute).toISOString();
}

const NOW = new Date(2026, 11, 14, 16, 30); // Monday, Dec 14, 2026

describe("feedDayLabel", () => {
  it("names today and yesterday with the full date beside them", () => {
    expect(feedDayLabel("2026-12-14", NOW)).toEqual({
      label: "Today",
      detail: "Monday, Dec 14",
    });
    expect(feedDayLabel("2026-12-13", NOW)).toEqual({
      label: "Yesterday",
      detail: "Sunday, Dec 13",
    });
  });

  it("uses the weekday within the past week", () => {
    expect(feedDayLabel("2026-12-10", NOW)).toEqual({
      label: "Thursday",
      detail: "Dec 10",
    });
    expect(feedDayLabel("2026-12-08", NOW)).toEqual({
      label: "Tuesday",
      detail: "Dec 8",
    });
  });

  it("uses the date from a week ago on, with the year once it differs", () => {
    expect(feedDayLabel("2026-12-07", NOW)).toEqual({
      label: "Dec 7",
      detail: "Monday",
    });
    expect(feedDayLabel("2025-12-31", NOW)).toEqual({
      label: "Dec 31, 2025",
      detail: "Wednesday",
    });
  });

  it("labels rows with no start time", () => {
    expect(feedDayLabel(UNDATED_DAY, NOW)).toEqual({
      label: "No date",
      detail: null,
    });
  });
});

describe("groupFeedByDay", () => {
  it("keeps feed order and puts each day's rows together", () => {
    const items = [
      { id: "lift", startTime: at(14, 15, 15) },
      { id: "ride", startTime: at(14, 13) },
      { id: "walk", startTime: at(13, 17, 30) },
      { id: "long", startTime: at(30, 10, 0, 10) },
    ];
    const days = groupFeedByDay(items, NOW);
    expect(days.map((day) => [day.label, day.items.map((i) => i.id)])).toEqual([
      ["Today", ["lift", "ride"]],
      ["Yesterday", ["walk"]],
      ["Nov 30", ["long"]],
    ]);
    expect(days[0].key).toBe("2026-12-14");
  });

  it("splits at local midnight, not UTC midnight", () => {
    const days = groupFeedByDay(
      [
        { id: "late", startTime: at(13, 23, 50) },
        { id: "early", startTime: at(13, 0, 10) },
      ],
      NOW
    );
    expect(days).toHaveLength(1);
    expect(days[0].items.map((item) => item.id)).toEqual(["late", "early"]);
  });

  it("puts rows with no start time in a last group", () => {
    const days = groupFeedByDay(
      [
        { id: "none", startTime: null },
        { id: "run", startTime: at(12, 7) },
      ],
      NOW
    );
    expect(days.map((day) => day.key)).toEqual(["2026-12-12", UNDATED_DAY]);
    expect(days[1].items.map((item) => item.id)).toEqual(["none"]);
  });

  it("returns no groups for an empty feed", () => {
    expect(groupFeedByDay([], NOW)).toEqual([]);
  });
});

describe("formatFeedTime", () => {
  it("shows the local start time", () => {
    expect(formatFeedTime(at(14, 7, 30))).toBe("7:30 AM");
    expect(formatFeedTime(at(14, 15, 5))).toBe("3:05 PM");
    expect(formatFeedTime(null)).toBeNull();
  });
});
