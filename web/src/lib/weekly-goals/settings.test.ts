import { describe, expect, it } from "vitest";
import {
  changeWeeklyGoals,
  targetIn,
  weeklyGoalSettings,
} from "@/lib/weekly-goals/settings";

const WEEK = "2026-12-21";

describe("weekly goal settings", () => {
  it("start at 5 days of food, 3 of workouts, and no number of tasks", () => {
    const { goals } = weeklyGoalSettings(undefined);
    expect(targetIn("food", goals.food, WEEK)).toBe(5);
    expect(targetIn("workouts", goals.workouts, WEEK)).toBe(3);
    expect(targetIn("tasks", goals.tasks, WEEK)).toBeNull();
  });

  it("change a number from this week on", () => {
    let stored = changeWeeklyGoals(
      { timezone: "UTC" },
      { goal: "food", target: 6 },
      "2026-12-07"
    );
    stored = changeWeeklyGoals(stored, { goal: "food", target: 3 }, WEEK);
    stored = changeWeeklyGoals(stored, { goal: "food", target: 4 }, WEEK);
    const { food } = weeklyGoalSettings(stored).goals;
    expect(
      ["2026-11-30", "2026-12-07", "2026-12-14", WEEK].map((week) =>
        targetIn("food", food, week)
      )
    ).toEqual([5, 6, 6, 4]);
    expect(food.targets).toHaveLength(2);
    expect(stored.timezone).toBe("UTC");
  });

  it("use a first number of tasks for the weeks before it", () => {
    const stored = changeWeeklyGoals({}, { goal: "tasks", target: 20 }, WEEK);
    const { tasks } = weeklyGoalSettings(stored).goals;
    expect(targetIn("tasks", tasks, "2026-10-05")).toBe(20);
  });

  it("turn a goal off and on without losing its number", () => {
    let stored = changeWeeklyGoals({}, { goal: "food", target: 4 }, WEEK);
    stored = changeWeeklyGoals(stored, { goal: "food", on: false }, WEEK);
    expect(weeklyGoalSettings(stored).goals.food.off).toBe(true);
    stored = changeWeeklyGoals(stored, { goal: "food", on: true }, WEEK);
    const { food } = weeklyGoalSettings(stored).goals;
    expect(food.off).toBe(false);
    expect(targetIn("food", food, WEEK)).toBe(4);
  });

  it("pause and unpause a week", () => {
    const pause = { week: WEEK, paused: true };
    let stored = changeWeeklyGoals({}, pause, WEEK);
    stored = changeWeeklyGoals(stored, pause, WEEK);
    expect(weeklyGoalSettings(stored).pausedWeeks).toEqual([WEEK]);
    stored = changeWeeklyGoals(stored, { ...pause, paused: false }, WEEK);
    expect(weeklyGoalSettings(stored).pausedWeeks).toEqual([]);
  });

  it("leave out what is malformed", () => {
    const settings = weeklyGoalSettings({
      weeklyGoals: {
        food: { off: "yes", targets: [{ from: WEEK, target: 9 }, null] },
        workouts: { targets: [{ from: "2026-02-31", target: 2 }] },
        tasks: 7,
        pausedWeeks: [WEEK, 3, "soon"],
      },
    });
    expect(settings.goals.food).toEqual({ off: false, targets: [] });
    expect(settings.goals.workouts.targets).toEqual([]);
    expect(settings.pausedWeeks).toEqual([WEEK]);
  });
});
