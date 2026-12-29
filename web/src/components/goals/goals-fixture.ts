import {
  goalView,
  type GoalKey,
  SHOWN_WEEKS,
  type WeeklyGoals,
} from "@/lib/weekly-goals/weeks";
import { addCalendarDays } from "@/lib/training-week/assemble";

const WEEK = "2026-12-21";

type Sample = {
  /** What was done each week, ending with this one. */
  counts?: Partial<Record<GoalKey, number[]>>;
  targets?: Partial<Record<GoalKey, number | null>>;
  off?: GoalKey[];
  /** How many weeks ago. */
  paused?: number[];
  tasks?: Partial<WeeklyGoals["goals"]["tasks"]>;
};

/** Made-up weekly goals for tests, worked out as the server does. */
export function weeklyGoals({
  counts = { food: [5, 6, 4], workouts: [3, 1, 3, 4, 3], tasks: [30, 18] },
  targets = {},
  off = [],
  paused = [],
  tasks = {},
}: Sample = {}): WeeklyGoals {
  const ago = (weeks: number) => addCalendarDays(WEEK, -7 * weeks);
  const pausedWeeks = new Set(paused.map(ago));
  const numbers = { food: 5, workouts: 3, tasks: 25, ...targets };
  const view = (key: GoalKey) => {
    const done = (counts[key] ?? []).slice(-SHOWN_WEEKS);
    const byWeek = done.map(
      (count, index) => [ago(done.length - 1 - index), count] as const
    );
    return goalView({
      on: !off.includes(key),
      week: WEEK,
      counts: new Map(byWeek),
      since: byWeek[0]?.[0] ?? null,
      targetFor: () => numbers[key],
      paused: pausedWeeks,
    });
  };
  return {
    week: WEEK,
    lastWeek: ago(1),
    paused: {
      thisWeek: pausedWeeks.has(WEEK),
      lastWeek: pausedWeeks.has(ago(1)),
    },
    goals: {
      food: view("food"),
      workouts: view("workouts"),
      tasks: {
        ...view("tasks"),
        source: "todoist",
        notice: null,
        filling: false,
        ...tasks,
      },
    },
  };
}
