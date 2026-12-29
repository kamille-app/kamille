/**
 * Someone's own part of the weekly goals, kept under `weeklyGoals` in their
 * saved preferences: a number they changed and from which week, what is turned
 * off, and which weeks are paused. Someone who changed nothing has none.
 */

import { realCalendarDate } from "@/lib/dates/calendar-date";
import { GOAL_KEYS, type GoalKey } from "@/lib/weekly-goals/weeks";

/** The numbers to start with. Tasks have none: Todoist's, or one you set. */
const FIRST_TARGETS: Record<GoalKey, number | null> = {
  food: 5,
  workouts: 3,
  tasks: null,
};

/** Food and workouts count days. Todoist's own weekly goal stops here too. */
export const MAX_TARGETS: Record<GoalKey, number> = {
  food: 7,
  workouts: 7,
  tasks: 10_000,
};

export type GoalSettings = {
  off: boolean;
  /** Oldest first. Each holds from its Monday until the next one. */
  targets: { from: string; target: number }[];
};

export type WeeklyGoalSettings = {
  goals: Record<GoalKey, GoalSettings>;
  /** Mondays. */
  pausedWeeks: string[];
};

export type WeeklyGoalsChange =
  | { goal: GoalKey; target: number }
  | { goal: GoalKey; on: boolean }
  | { week: string; paused: boolean };

const asRecord = (value: unknown): Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};

const asList = (value: unknown): unknown[] =>
  Array.isArray(value) ? value : [];

const asDay = (value: unknown): string | null =>
  typeof value === "string" ? realCalendarDate(value) : null;

/** Reads the stored preferences; anything malformed is left out. */
export function weeklyGoalSettings(stored: unknown): WeeklyGoalSettings {
  const saved = asRecord(asRecord(stored).weeklyGoals);
  const goalOf = (key: GoalKey): GoalSettings => {
    const goal = asRecord(saved[key]);
    return {
      off: goal.off === true,
      targets: asList(goal.targets)
        .flatMap((item) => {
          const { from, target } = asRecord(item);
          const day = asDay(from);
          return day &&
            typeof target === "number" &&
            Number.isInteger(target) &&
            target >= 1 &&
            target <= MAX_TARGETS[key]
            ? [{ from: day, target }]
            : [];
        })
        .sort((a, b) => a.from.localeCompare(b.from)),
    };
  };
  return {
    goals: {
      food: goalOf("food"),
      workouts: goalOf("workouts"),
      tasks: goalOf("tasks"),
    },
    pausedWeeks: asList(saved.pausedWeeks).flatMap((week) => asDay(week) ?? []),
  };
}

/**
 * The number a goal had in a week. A change counts from the week it was made
 * in, so the weeks before keep theirs. A goal without a first number uses the
 * first one that was set for the weeks before it, too.
 */
export function targetIn(
  key: GoalKey,
  settings: GoalSettings,
  week: string
): number | null {
  const { targets } = settings;
  return (
    targets.filter((item) => item.from <= week).at(-1)?.target ??
    FIRST_TARGETS[key] ??
    targets[0]?.target ??
    null
  );
}

/** The stored preferences with one change, made in the week of `thisWeek`. */
export function changeWeeklyGoals(
  stored: unknown,
  change: WeeklyGoalsChange,
  thisWeek: string
): Record<string, unknown> {
  const { goals, pausedWeeks } = weeklyGoalSettings(stored);
  let paused = pausedWeeks;
  if ("week" in change) {
    paused = pausedWeeks.filter((week) => week !== change.week);
    if (change.paused) {
      paused.push(change.week);
    }
  } else if ("on" in change) {
    goals[change.goal].off = !change.on;
  } else {
    const goal = goals[change.goal];
    goal.off = false;
    goal.targets = [
      ...goal.targets.filter((item) => item.from < thisWeek),
      { from: thisWeek, target: change.target },
    ];
  }
  return {
    ...asRecord(stored),
    weeklyGoals: {
      ...Object.fromEntries(GOAL_KEYS.map((key) => [key, goals[key]])),
      pausedWeeks: paused.sort(),
    },
  };
}
