import { describe, expect, it } from "vitest";

import { emptyCounts } from "@/integrations/github/summary";
import {
  addDays,
  calendarWeeks,
  dailyBars,
  levelOf,
  plural,
  quarterLabel,
  shortDay,
} from "./github-view";

const day = (date: string, commits: number, reviews = 0) => ({
  day: date,
  ...emptyCounts(),
  commits,
  reviews,
});

describe("GitHub tab helpers", () => {
  it("lays out 53 Monday weeks ending with this week", () => {
    const weeks = calendarWeeks(
      [day("2026-12-14", 8), day("2026-12-15", 2, 1), day("2026-01-05", 1)],
      "2026-12-14",
      "2026-12-17"
    );
    expect(weeks).toHaveLength(53);
    expect(weeks.every((week) => week.length === 7)).toBe(true);
    expect(weeks[0]?.[0]?.day).toBe("2025-12-15");
    const last = weeks.at(-1) ?? [];
    expect(
      last.map((cell) => [cell.day, cell.total, cell.level, cell.future])
    ).toEqual([
      ["2026-12-14", 8, 4, false],
      ["2026-12-15", 3, 2, false],
      ["2026-12-16", 0, 0, false],
      ["2026-12-17", 0, 0, false],
      ["2026-12-18", 0, 0, true],
      ["2026-12-19", 0, 0, true],
      ["2026-12-20", 0, 0, true],
    ]);
  });

  it("grades days against the busiest one", () => {
    expect(levelOf(0, 10)).toBe(0);
    expect(levelOf(1, 10)).toBe(1);
    expect(levelOf(5, 10)).toBe(2);
    expect(levelOf(6, 10)).toBe(3);
    expect(levelOf(10, 10)).toBe(4);
    expect(levelOf(3, 0)).toBe(0);
  });

  it("gives one bar per day, oldest first, across a month boundary", () => {
    const bars = dailyBars(
      [day("2026-11-30", 2), day("2026-12-17", 1, 2)],
      "2026-12-17",
      30
    );
    expect(bars).toHaveLength(30);
    expect(bars[0]?.day).toBe("2026-11-18");
    expect(bars.find((bar) => bar.day === "2026-11-30")).toEqual({
      day: "2026-11-30",
      total: 2,
      commits: 2,
    });
    expect(bars.at(-1)).toEqual({ day: "2026-12-17", total: 3, commits: 1 });
  });

  it("writes counts and dates for people", () => {
    expect(plural(1, "commit", "commits")).toBe("1 commit");
    expect(plural(1204, "commit", "commits")).toBe("1,204 commits");
    expect(shortDay("2026-12-03")).toBe("Dec 3");
    expect(shortDay("2025-01-09", true)).toBe("Jan 9, 2025");
    expect(quarterLabel("2019Q2")).toBe("2019 Q2");
    expect(addDays("2024-02-28", 1)).toBe("2024-02-29");
  });
});
