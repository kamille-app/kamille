import { describe, expect, it } from "vitest";
import {
  parseTodoistProductivityStats,
  type TodoistProductivityStats,
} from "@/integrations/todoist/productivity";
import { STATS_PAYLOAD } from "@/test/todoist-stats-fixture";
import {
  currentProgress,
  goalProgress,
  karmaAxis,
  karmaLevel,
  karmaReasonText,
  karmaSeries,
  projectShares,
  shortWeekday,
  streakText,
  weekRange,
} from "./karma-view";

const stats = parseTodoistProductivityStats(
  STATS_PAYLOAD
) as TodoistProductivityStats;

describe("karmaLevel", () => {
  it("matches Todoist's levels at their edges", () => {
    expect(karmaLevel(0)).toMatchObject({
      name: "Beginner",
      next: { name: "Novice", min: 500 },
      progress: 0,
    });
    expect(karmaLevel(499).name).toBe("Beginner");
    expect(karmaLevel(500).name).toBe("Novice");
    expect(karmaLevel(2499).name).toBe("Novice");
    expect(karmaLevel(7500).name).toBe("Expert");
    expect(karmaLevel(15_000)).toMatchObject({
      name: "Master",
      next: { name: "Grand Master", min: 20_000 },
      progress: 0.5,
    });
    expect(karmaLevel(50_000)).toMatchObject({
      name: "Enlightened",
      next: null,
      progress: 1,
    });
  });
});

describe("karmaReasonText", () => {
  it("names each reason once, in one line", () => {
    expect(karmaReasonText([2, 9, 2])).toBe(
      "Completed tasks, reached the daily goal"
    );
    expect(karmaReasonText([50])).toBe("Tasks overdue too long");
    expect(karmaReasonText([999])).toBe("");
    expect(karmaReasonText([])).toBe("");
  });
});

describe("goal progress", () => {
  it("counts today and this week from Todoist's newest day and week", () => {
    expect(currentProgress(stats)).toEqual({
      today: { done: 3, goal: 5, ratio: 0.6, met: false },
      week: { done: 3, goal: 25, ratio: 0.12, met: false },
    });
  });

  it("treats a goal of 0 as off", () => {
    expect(goalProgress(4, 0)).toEqual({
      done: 4,
      goal: 0,
      ratio: 0,
      met: false,
    });
    expect(goalProgress(9, 5)).toMatchObject({ ratio: 1, met: true });
  });
});

describe("karmaSeries", () => {
  it("joins saved days with Todoist's graph, today's karma last", () => {
    expect(
      karmaSeries(
        [
          { date: "2026-12-01", karma: 11_000 },
          { date: "2026-12-21", karma: 12_340 },
          { date: "2026-12-22", karma: 1 },
        ],
        stats
      )
    ).toEqual([
      { date: "2026-12-01", karma: 11_000 },
      { date: "2026-12-20", karma: 12_300 },
      // A saved day wins over Todoist's average for it.
      { date: "2026-12-21", karma: 12_340 },
      { date: "2026-12-22", karma: 12_345 },
    ]);
  });
});

describe("projectShares", () => {
  it("adds up each project, most first, naming unlinked ones", () => {
    expect(
      projectShares(
        stats.days,
        [
          {
            remoteProjectId: "p-work",
            projectId: "local-work",
            name: "Work",
            color: "berry_red",
          },
        ],
        (project) => project.color
      )
    ).toEqual([
      { key: "p-work", name: "Work", color: "berry_red", completed: 2 },
      { key: "p-home", name: "Other project", color: null, completed: 1 },
    ]);
  });
});

describe("labels", () => {
  it("formats days, weeks and streaks", () => {
    expect(shortWeekday("2026-12-22")).toBe("Tue 22");
    expect(weekRange({ from: "2026-12-15", to: "2026-12-21" })).toBe(
      "Dec 15 – 21"
    );
    expect(weekRange({ from: "2026-12-29", to: "2027-01-04" })).toBe(
      "Dec 29 – Jan 4"
    );
    expect(streakText(1, "day")).toBe("1 day");
    expect(streakText(12, "week")).toBe("12 weeks");
  });
});

describe("karmaAxis", () => {
  it("pads the range out to round numbers", () => {
    expect(karmaAxis([11_480, 12_345])).toEqual([11_400, 12_400]);
    expect(karmaAxis([500, 500])).toEqual([498, 502]);
    expect(karmaAxis([3, 40])).toEqual([0, 40]);
    expect(karmaAxis([])).toEqual([0, 1]);
  });
});
