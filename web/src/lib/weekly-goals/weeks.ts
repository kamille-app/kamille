/**
 * Weekly goals, worked out from what is already logged: how many days had
 * food, how many had a workout, how many tasks were done, each Monday to
 * Sunday, and how many weeks in a row reached the number. Nothing here is
 * stored, so a late sync or an edited day changes the past weeks by itself.
 * Free of React and the database so tests can cover it.
 */

import { addCalendarDays } from "@/lib/training-week/assemble";

export const GOAL_KEYS = ["food", "workouts", "tasks"] as const;
export type GoalKey = (typeof GOAL_KEYS)[number];

/** How many weeks the details show, this one included. */
export const SHOWN_WEEKS = 12;

/**
 * - `hit`: reached the number.
 * - `missed`: over, and did not.
 * - `open`: this week, not there yet. It is only missed once it is over.
 * - `paused`: neither adds to the streak nor ends it.
 * - `none`: before the first entry, or not known.
 */
export type GoalWeekState = "hit" | "missed" | "open" | "paused" | "none";

export type GoalWeek = {
  /** The week's Monday, `YYYY-MM-DD`. */
  week: string;
  /** Null when it is not known. */
  count: number | null;
  /** The number the goal had that week; null when it had none. */
  target: number | null;
  state: GoalWeekState;
};

export type GoalView = {
  on: boolean;
  /** This week's number. Null when none is set yet. */
  target: number | null;
  /** This week so far. */
  count: number | null;
  /** Weeks in a row, this one included once it is reached. */
  streak: number;
  /** Oldest first, ending with this week. */
  weeks: GoalWeek[];
};

export type TasksGoalView = GoalView & {
  /** Who counts the tasks and holds the number. */
  source: "kamille" | "todoist";
  /** Why the numbers may be old. */
  notice: string | null;
  /** Older weeks are being read from Todoist right now. */
  filling: boolean;
};

export type WeeklyGoals = {
  /** This week's Monday. */
  week: string;
  lastWeek: string;
  /** Which of the two weeks that can be paused are. */
  paused: { thisWeek: boolean; lastWeek: boolean };
  goals: { food: GoalView; workouts: GoalView; tasks: TasksGoalView };
};

export type GoalInput = {
  on: boolean;
  /** This week's Monday. */
  week: string;
  /** What was counted, by the week's Monday. */
  counts: ReadonlyMap<string, number>;
  /**
   * Weeks from here on without a count had nothing. Null: nothing was ever
   * logged. Leave it out when a week without a count is simply not known.
   */
  since?: string | null;
  targetFor: (week: string) => number | null;
  paused: ReadonlySet<string>;
  /** Weeks somebody else already counted as reached: Todoist's own streaks. */
  reached?: (week: string) => boolean;
};

function goalWeek(input: GoalInput, week: string): GoalWeek {
  const target = input.targetFor(week) || null;
  const current = week === input.week;
  const { since } = input;
  const inside =
    since === undefined ? current : since !== null && week >= since;
  const count = input.counts.get(week) ?? (inside || current ? 0 : null);
  const state = (): GoalWeekState => {
    if (input.paused.has(week)) {
      return "paused";
    }
    if (target !== null && count !== null && count >= target) {
      return "hit";
    }
    if (current) {
      return target === null ? "none" : "open";
    }
    if (input.reached?.(week)) {
      return "hit";
    }
    // Someone who began on a Friday did not miss that week.
    return target === null || count === null || week === since
      ? "none"
      : "missed";
  };
  return { week, count, target, state: state() };
}

export function goalView(input: GoalInput): GoalView {
  const weekBefore = (week: string) => addCalendarDays(week, -7);
  const weeks: GoalWeek[] = [];
  let week = input.week;
  for (let index = 0; index < SHOWN_WEEKS; index++) {
    weeks.unshift(goalWeek(input, week));
    week = weekBefore(week);
  }

  let streak = 0;
  // Each paused week was put there by hand, so this ends.
  for (week = input.week; ; week = weekBefore(week)) {
    const { state } = goalWeek(input, week);
    if (state === "hit") {
      streak += 1;
    } else if (state !== "open" && state !== "paused") {
      break;
    }
  }

  const now = weeks[weeks.length - 1]!;
  return {
    on: input.on && now.target !== null,
    target: now.target,
    count: now.count,
    streak,
    weeks,
  };
}
