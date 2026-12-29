/**
 * What the Karma view shows, worked out from Todoist's stats: the karma
 * level, why karma changed, and how far today and this week are toward the
 * goals. Free of React so tests can cover it.
 */

import type {
  ProductivityDay,
  ProductivityWeek,
  TodoistProductivityStats,
} from "@/integrations/todoist/productivity";
import type { KarmaProject } from "@/lib/tasks/types";

/** Todoist's karma levels and the karma each starts at. */
export const KARMA_LEVELS = [
  { name: "Beginner", min: 0 },
  { name: "Novice", min: 500 },
  { name: "Intermediate", min: 2500 },
  { name: "Professional", min: 5000 },
  { name: "Expert", min: 7500 },
  { name: "Master", min: 10_000 },
  { name: "Grand Master", min: 20_000 },
  { name: "Enlightened", min: 50_000 },
] as const;

export type KarmaLevel = {
  name: string;
  min: number;
  /** The next level, or null at the top. */
  next: { name: string; min: number } | null;
  /** How far through this level, 0 to 1; 1 at the top. */
  progress: number;
};

export function karmaLevel(karma: number): KarmaLevel {
  let index = 0;
  for (const [at, level] of KARMA_LEVELS.entries()) {
    if (karma >= level.min) {
      index = at;
    }
  }
  const level = KARMA_LEVELS[index];
  const next = KARMA_LEVELS[index + 1] ?? null;
  return {
    name: level.name,
    min: level.min,
    next: next ? { name: next.name, min: next.min } : null,
    progress: next
      ? Math.min(1, Math.max(0, (karma - level.min) / (next.min - level.min)))
      : 1,
  };
}

/** Todoist's reason codes for a karma change, in plain words. */
const REASONS: Record<number, string> = {
  1: "Added tasks",
  2: "Completed tasks",
  3: "Used advanced features",
  4: "Used Todoist",
  5: "Joined the beta",
  6: "Visited Todoist's help",
  7: "Upgraded to Pro",
  8: "Finished the getting started guide",
  9: "Reached the daily goal",
  10: "Reached the weekly goal",
  50: "Tasks overdue too long",
  51: "Tasks postponed",
  52: "Inactive for a while",
};

/** One line for a change's reasons, e.g. "Completed tasks, added tasks". */
export function karmaReasonText(codes: readonly number[]): string {
  const words = [...new Set(codes)]
    .map((code) => REASONS[code])
    .filter((word): word is string => Boolean(word));
  if (words.length === 0) {
    return "";
  }
  return [words[0], ...words.slice(1).map((word) => word.toLowerCase())].join(
    ", "
  );
}

export const WEEKDAYS = [
  { value: 1, short: "Mon", long: "Monday" },
  { value: 2, short: "Tue", long: "Tuesday" },
  { value: 3, short: "Wed", long: "Wednesday" },
  { value: 4, short: "Thu", long: "Thursday" },
  { value: 5, short: "Fri", long: "Friday" },
  { value: 6, short: "Sat", long: "Saturday" },
  { value: 7, short: "Sun", long: "Sunday" },
] as const;

export type GoalProgress = {
  done: number;
  goal: number;
  /** 0 to 1; 0 when the goal is off. */
  ratio: number;
  met: boolean;
};

export function goalProgress(done: number, goal: number): GoalProgress {
  return {
    done,
    goal,
    ratio: goal > 0 ? Math.min(1, done / goal) : 0,
    met: goal > 0 && done >= goal,
  };
}

/** Today and this week, by Todoist's own clock: its newest day and week. */
export function currentProgress(stats: TodoistProductivityStats): {
  today: GoalProgress;
  week: GoalProgress;
} {
  return {
    today: goalProgress(
      stats.days.at(-1)?.completed ?? 0,
      stats.goals.dailyGoal
    ),
    week: goalProgress(
      stats.weeks.at(-1)?.completed ?? 0,
      stats.goals.weeklyGoal
    ),
  };
}

function parseDay(day: string): Date {
  return new Date(`${day}T00:00:00Z`);
}

/** "Mon 22" for a bar under a day. */
export function shortWeekday(day: string): string {
  const date = parseDay(day);
  return `${date.toLocaleDateString("en-US", { weekday: "short", timeZone: "UTC" })} ${date.getUTCDate()}`;
}

/** "Dec 22" for an axis tick or a list row. */
export function shortDate(day: string): string {
  return parseDay(day).toLocaleDateString("en-US", {
    month: "short",
    day: "numeric",
    timeZone: "UTC",
  });
}

/** "Dec 15 – 21" or "Dec 29 – Jan 4" for a week. */
export function weekRange(week: Pick<ProductivityWeek, "from" | "to">): string {
  const from = parseDay(week.from);
  const to = parseDay(week.to);
  const sameMonth = from.getUTCMonth() === to.getUTCMonth();
  return `${shortDate(week.from)} – ${
    sameMonth ? to.getUTCDate() : shortDate(week.to)
  }`;
}

/** A streak's length in words, e.g. "3 days" or "1 week". */
export function streakText(count: number, unit: "day" | "week"): string {
  return `${count.toLocaleString("en-US")} ${count === 1 ? unit : `${unit}s`}`;
}

export type ProjectShare = {
  key: string;
  name: string;
  color: string | null;
  completed: number;
};

/**
 * Completed tasks by project over some days or weeks, most first. A project
 * Kamille has no link for is named "Other project".
 */
export function projectShares(
  entries: readonly (ProductivityDay | ProductivityWeek)[],
  projects: readonly KarmaProject[],
  colorOf: (project: KarmaProject) => string | null
): ProjectShare[] {
  const byRemote = new Map(
    projects.map((project) => [project.remoteProjectId, project])
  );
  const totals = new Map<string, number>();
  for (const entry of entries) {
    for (const item of entry.byProject) {
      totals.set(
        item.remoteProjectId,
        (totals.get(item.remoteProjectId) ?? 0) + item.completed
      );
    }
  }
  return [...totals]
    .map(([remoteProjectId, completed]) => {
      const project = byRemote.get(remoteProjectId);
      return {
        key: remoteProjectId,
        name: project?.name ?? "Other project",
        color: project ? colorOf(project) : null,
        completed,
      };
    })
    .sort((a, b) => b.completed - a.completed || a.name.localeCompare(b.name));
}

/**
 * The karma graph's points: Kamille's saved days, with today's karma from
 * the latest read in place of a saved value for the same day.
 */
export function karmaSeries(
  history: readonly { date: string; karma: number }[],
  stats: TodoistProductivityStats | null
): { date: string; karma: number }[] {
  const byDay = new Map(history.map((point) => [point.date, point.karma]));
  for (const point of stats?.karmaGraph ?? []) {
    if (!byDay.has(point.date)) {
      byDay.set(point.date, point.karma);
    }
  }
  const today = stats?.days.at(-1)?.date;
  if (stats && today) {
    byDay.set(today, stats.karma);
  }
  return [...byDay]
    .map(([date, karma]) => ({ date, karma }))
    .sort((a, b) => a.date.localeCompare(b.date));
}

/**
 * The karma graph's y axis: from the lowest value to the highest, widened
 * to round numbers so the area meets the axis.
 */
export function karmaAxis(
  values: readonly number[]
): readonly [number, number] {
  if (values.length === 0) {
    return [0, 1];
  }
  const low = Math.min(...values);
  const high = Math.max(...values);
  const spread = Math.max(high - low, 10);
  const raw = spread / 5;
  const magnitude = 10 ** Math.floor(Math.log10(raw));
  const ratio = raw / magnitude;
  const step =
    magnitude *
    (ratio >= Math.sqrt(50)
      ? 10
      : ratio >= Math.sqrt(10)
        ? 5
        : ratio >= Math.SQRT2
          ? 2
          : 1);
  const bottom = Math.floor(low / step) * step;
  const top = Math.ceil(high / step) * step;
  return top > bottom
    ? [Math.max(0, bottom), top]
    : [Math.max(0, bottom - step), top + step];
}
