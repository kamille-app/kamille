import { describe, expect, it } from "vitest";
import {
  localWeekStart,
  monthTitle,
  startOfWeek,
  upcomingDays,
  upcomingDayTitle,
  weekDays,
  weekdayName,
} from "./upcoming";

describe("Upcoming week strip days", () => {
  it("starts the week on the day asked for", () => {
    // Thursday, Dec 17 2026.
    expect(startOfWeek("2026-12-17", 0)).toBe("2026-12-13");
    expect(startOfWeek("2026-12-17", 1)).toBe("2026-12-14");
    expect(startOfWeek("2026-12-13", 0)).toBe("2026-12-13");
    expect(startOfWeek("2026-12-13", 1)).toBe("2026-12-07");
    expect(startOfWeek("2026-12-17", 6)).toBe("2026-12-12");
  });

  it("runs a week across a month and a year", () => {
    expect(weekDays("2026-12-27")).toEqual([
      "2026-12-27",
      "2026-12-28",
      "2026-12-29",
      "2026-12-30",
      "2026-12-31",
      "2027-01-01",
      "2027-01-02",
    ]);
  });

  it("lists every day through the week jumped to, then days with tasks", () => {
    expect(
      upcomingDays("2026-12-17", "2026-12-19", [
        "2026-12-10",
        "2026-12-18",
        "2027-01-05",
      ])
    ).toEqual(["2026-12-17", "2026-12-18", "2026-12-19", "2027-01-05"]);
  });

  it("heads each day as Todoist does", () => {
    expect(upcomingDayTitle("2026-12-17", "2026-12-17")).toBe(
      "Dec 17 · Today · Thursday"
    );
    expect(upcomingDayTitle("2026-12-18", "2026-12-17")).toBe(
      "Dec 18 · Tomorrow · Friday"
    );
    expect(upcomingDayTitle("2026-12-20", "2026-12-17")).toBe(
      "Dec 20 · Sunday"
    );
    expect(upcomingDayTitle("2027-01-03", "2026-12-17")).toBe(
      "Jan 3, 2027 · Sunday"
    );
  });

  it("names months and weekdays", () => {
    expect(monthTitle("2026-12-17")).toBe("December 2026");
    expect(weekdayName("2026-12-17")).toBe("Thu");
    expect(weekdayName("2026-12-17", true)).toBe("T");
  });

  it("reads the week start from the language, Monday when unknown", () => {
    const us = localWeekStart("en-US");
    const de = localWeekStart("de-DE");
    // Runtimes without week info fall back to Monday for both.
    expect([0, 1]).toContain(us);
    expect(de).toBe(1);
    expect(localWeekStart("not a tag")).toBe(1);
  });
});
