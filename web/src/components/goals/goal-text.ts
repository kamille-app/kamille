import { formatWeekRange } from "@/lib/analytics/week-series";
import type { GoalKey, GoalView, GoalWeek } from "@/lib/weekly-goals/weeks";

export const GOAL_NAMES: Record<GoalKey, string> = {
  food: "Food",
  workouts: "Workouts",
  tasks: "Tasks",
};

const number = (value: number | null) =>
  value === null ? "–" : value.toLocaleString("en-US");

function units(key: GoalKey, amount: number): string {
  const unit = key === "tasks" ? "task" : "day";
  return amount === 1 ? unit : `${unit}s`;
}

type Progress = Pick<GoalView, "count" | "target">;

/** "4 of 5" */
export const amountText = ({ count, target }: Progress): string =>
  `${number(count)} of ${number(target)}`;

/** "days", or nothing for tasks, whose name says it. */
export const unitText = (key: GoalKey, target: number | null): string =>
  key === "tasks" ? "" : units(key, target ?? 0);

/** "4 of 5 days", or "18 of 25" for tasks. */
export const progressText = (key: GoalKey, progress: Progress): string =>
  `${amountText(progress)} ${unitText(key, progress.target)}`.trim();

/** "5 days a week" */
export function targetText(key: GoalKey, target: number): string {
  return `${number(target)} ${units(key, target)} a week`;
}

/** "3 weeks" */
export function weeksText(streak: number): string {
  return `${number(streak)} ${streak === 1 ? "week" : "weeks"}`;
}

/** One square of the last 12 weeks in words. */
export function weekText(key: GoalKey, week: GoalWeek): string {
  const range = formatWeekRange(week.week);
  const progress =
    week.count === null || week.target === null
      ? ""
      : `, ${progressText(key, week)}`;
  const state = {
    hit: "reached",
    missed: "not reached",
    open: "so far",
    paused: "paused",
    none: "not counted",
  }[week.state];
  return `${range}${progress}, ${state}`;
}
