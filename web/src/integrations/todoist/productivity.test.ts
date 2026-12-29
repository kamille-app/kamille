import { describe, expect, it } from "vitest";
import { parseTodoistProductivityStats, updateGoalsArgs } from "./productivity";
import { STATS_PAYLOAD } from "@/test/todoist-stats-fixture";

describe("parseTodoistProductivityStats", () => {
  it("reads karma, history, changes, counts and goals", () => {
    const stats = parseTodoistProductivityStats(STATS_PAYLOAD);
    expect(stats).not.toBeNull();
    expect(stats?.karma).toBe(12_345);
    expect(stats?.karmaTrend).toBe("up");
    expect(stats?.karmaLastUpdate).toBe(12);
    expect(stats?.completedCount).toBe(4120);
    // Oldest first, rounded.
    expect(stats?.karmaGraph).toEqual([
      { date: "2026-12-20", karma: 12_300 },
      { date: "2026-12-21", karma: 12_333 },
    ]);
    expect(stats?.days.map((day) => day.date)).toEqual([
      "2026-12-21",
      "2026-12-22",
    ]);
    expect(stats?.days.at(-1)?.byProject).toEqual([
      { remoteProjectId: "p-work", completed: 2 },
      { remoteProjectId: "p-home", completed: 1 },
    ]);
    expect(stats?.weeks.map((week) => week.from)).toEqual([
      "2026-12-15",
      "2026-12-22",
    ]);
    // Newest first, either time format, loss as a positive number.
    expect(stats?.karmaUpdates).toEqual([
      {
        at: "2026-12-22T13:44:23.000Z",
        newKarma: 12_345,
        gained: 12,
        lost: 0,
        gainReasons: [2, 9],
        lossReasons: [],
      },
      {
        at: "2026-12-21T09:00:00.000Z",
        newKarma: 12_333,
        gained: 0,
        lost: 5,
        gainReasons: [],
        lossReasons: [50],
      },
    ]);
    expect(stats?.goals).toMatchObject({
      dailyGoal: 5,
      weeklyGoal: 25,
      daysOff: [6, 7],
      vacationMode: false,
      karmaDisabled: false,
      currentDailyStreak: { count: 3, start: "2026-12-20", end: "2026-12-22" },
      maxWeeklyStreak: { count: 6, start: "2026-09-01", end: "2026-10-12" },
    });
  });

  it("returns null without a karma number", () => {
    expect(parseTodoistProductivityStats(null)).toBeNull();
    expect(parseTodoistProductivityStats([])).toBeNull();
    expect(parseTodoistProductivityStats({ karma: "lots" })).toBeNull();
  });

  it("falls back to empty values for missing or malformed parts", () => {
    const stats = parseTodoistProductivityStats({
      karma: 10,
      karma_trend: "sideways",
      days_items: [{ date: "not a day", total_completed: 4 }, "junk"],
      goals: { vacation_mode: true, karma_disabled: 1, daily_goal: -3 },
    });
    expect(stats).toMatchObject({
      karma: 10,
      karmaTrend: "none",
      karmaGraph: [],
      karmaUpdates: [],
      days: [],
      weeks: [],
      completedCount: 0,
      goals: {
        dailyGoal: 0,
        weeklyGoal: 0,
        daysOff: [],
        vacationMode: true,
        karmaDisabled: true,
        currentDailyStreak: { count: 0, start: null, end: null },
      },
    });
  });
});

describe("updateGoalsArgs", () => {
  it("sends only the fields given, in Todoist's names", () => {
    expect(updateGoalsArgs({ dailyGoal: 7 })).toEqual({ daily_goal: 7 });
    expect(
      updateGoalsArgs({
        weeklyGoal: 30,
        daysOff: [7, 6, 6],
        vacationMode: true,
        karmaDisabled: false,
      })
    ).toEqual({
      weekly_goal: 30,
      ignore_days: [6, 7],
      vacation_mode: 1,
      karma_disabled: 0,
    });
    expect(updateGoalsArgs({})).toEqual({});
  });
});
