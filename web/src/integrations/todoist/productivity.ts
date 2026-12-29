/**
 * Todoist's productivity stats (`GET /api/v1/tasks/completed/stats`): karma,
 * its trend and history, why it last changed, completed counts by day and
 * week, and the daily and weekly goals with their streaks. These are what
 * Todoist's own Productivity view shows.
 *
 * Parsed from the raw snake_case JSON into plain JSON (dates stay strings),
 * so the result can be stored as is and sent to the browser. Anything
 * malformed falls back to an empty value rather than being trusted.
 */

export type KarmaTrend = "up" | "down" | "none";

/** A run of days or weeks that met the goal. Dates are `YYYY-MM-DD`. */
export type GoalStreak = {
  count: number;
  start: string | null;
  end: string | null;
};

/** One count of completed tasks in one Todoist project. */
export type ProjectCount = { remoteProjectId: string; completed: number };

export type ProductivityDay = {
  /** `YYYY-MM-DD`, in the Todoist account's time zone. */
  date: string;
  completed: number;
  byProject: ProjectCount[];
};

export type ProductivityWeek = {
  /** First and last day of the week, `YYYY-MM-DD`. */
  from: string;
  to: string;
  completed: number;
  byProject: ProjectCount[];
};

/** One karma change and why it happened. */
export type KarmaUpdate = {
  /** ISO time, or null when Todoist sent one Kamille couldn't read. */
  at: string | null;
  newKarma: number;
  /** Karma gained, zero or more. */
  gained: number;
  /** Karma lost, as a positive number. */
  lost: number;
  gainReasons: number[];
  lossReasons: number[];
};

export type ProductivityGoals = {
  dailyGoal: number;
  weeklyGoal: number;
  /** Days that don't count toward streaks: 1 is Monday, 7 is Sunday. */
  daysOff: number[];
  vacationMode: boolean;
  karmaDisabled: boolean;
  currentDailyStreak: GoalStreak;
  lastDailyStreak: GoalStreak;
  maxDailyStreak: GoalStreak;
  currentWeeklyStreak: GoalStreak;
  lastWeeklyStreak: GoalStreak;
  maxWeeklyStreak: GoalStreak;
};

export type TodoistProductivityStats = {
  karma: number;
  karmaTrend: KarmaTrend;
  /** Net karma change at the last update. */
  karmaLastUpdate: number;
  /** Karma by day, oldest first. */
  karmaGraph: { date: string; karma: number }[];
  /** Newest first. */
  karmaUpdates: KarmaUpdate[];
  /** Every task completed since the account began. */
  completedCount: number;
  /** Oldest first. */
  days: ProductivityDay[];
  /** Oldest first. */
  weeks: ProductivityWeek[];
  goals: ProductivityGoals;
};

type Row = Record<string, unknown>;

const DAY = /^\d{4}-\d{2}-\d{2}/;

function asRow(value: unknown): Row | null {
  return typeof value === "object" && value !== null && !Array.isArray(value)
    ? (value as Row)
    : null;
}

function num(row: Row | null, key: string, fallback = 0): number {
  const value = row?.[key];
  return typeof value === "number" && Number.isFinite(value) ? value : fallback;
}

function count(row: Row | null, key: string): number {
  return Math.max(0, Math.round(num(row, key)));
}

/** Todoist sends some flags as 0/1 and some as booleans. */
function flag(row: Row | null, key: string): boolean {
  const value = row?.[key];
  return value === true || value === 1;
}

function day(value: unknown): string | null {
  return typeof value === "string" && DAY.test(value)
    ? value.slice(0, 10)
    : null;
}

function rows(value: unknown): Row[] {
  return Array.isArray(value)
    ? value.map(asRow).filter((row): row is Row => row !== null)
    : [];
}

function codes(value: unknown): number[] {
  return Array.isArray(value)
    ? value.filter(
        (code): code is number =>
          typeof code === "number" && Number.isInteger(code)
      )
    : [];
}

function projectCounts(value: unknown): ProjectCount[] {
  const out: ProjectCount[] = [];
  for (const row of rows(value)) {
    const raw = row.id;
    const remoteProjectId =
      typeof raw === "string" && raw.length > 0
        ? raw
        : typeof raw === "number" && Number.isFinite(raw)
          ? String(raw)
          : null;
    const completed = count(row, "completed");
    if (remoteProjectId && completed > 0) {
      out.push({ remoteProjectId, completed });
    }
  }
  return out;
}

function streak(value: unknown): GoalStreak {
  const row = asRow(value);
  return {
    count: count(row, "count"),
    start: day(row?.start),
    end: day(row?.end),
  };
}

function trend(value: unknown): KarmaTrend {
  return value === "up" || value === "down" ? value : "none";
}

/** Todoist's time, ISO or the older "Mon 22 Dec 2026 13:44:23 +0000" form. */
function time(value: unknown): string | null {
  if (typeof value !== "string" || value.length === 0) {
    return null;
  }
  const parsed = new Date(value);
  return Number.isNaN(parsed.getTime()) ? null : parsed.toISOString();
}

function byDate<T>(key: (item: T) => string) {
  return (a: T, b: T) => key(a).localeCompare(key(b));
}

/** Parses a stats response. Null when it isn't an object with a karma number. */
export function parseTodoistProductivityStats(
  value: unknown
): TodoistProductivityStats | null {
  const row = asRow(value);
  if (!(row && typeof row.karma === "number" && Number.isFinite(row.karma))) {
    return null;
  }
  const goals = asRow(row.goals);
  const daysOff = codes(goals?.ignore_days)
    .filter((weekday) => weekday >= 1 && weekday <= 7)
    .sort((a, b) => a - b);

  const karmaGraph = rows(row.karma_graph_data)
    .flatMap((point) => {
      const date = day(point.date);
      const karma = point.karma_avg;
      return date && typeof karma === "number" && Number.isFinite(karma)
        ? [{ date, karma: Math.round(karma) }]
        : [];
    })
    .sort(byDate((point) => point.date));

  const karmaUpdates = rows(row.karma_update_reasons)
    .map((update): KarmaUpdate => ({
      at: time(update.time),
      newKarma: Math.round(num(update, "new_karma")),
      gained: Math.max(0, Math.round(num(update, "positive_karma"))),
      lost: Math.abs(Math.round(num(update, "negative_karma"))),
      gainReasons: codes(update.positive_karma_reasons),
      lossReasons: codes(update.negative_karma_reasons),
    }))
    .sort((a, b) => (b.at ?? "").localeCompare(a.at ?? ""));

  const days = rows(row.days_items)
    .flatMap((item): ProductivityDay[] => {
      const date = day(item.date);
      return date
        ? [
            {
              date,
              completed: count(item, "total_completed"),
              byProject: projectCounts(item.items),
            },
          ]
        : [];
    })
    .sort(byDate((item) => item.date));

  const weeks = rows(row.week_items)
    .flatMap((item): ProductivityWeek[] => {
      const from = day(item.from);
      const to = day(item.to);
      return from && to
        ? [
            {
              from,
              to,
              completed: count(item, "total_completed"),
              byProject: projectCounts(item.items),
            },
          ]
        : [];
    })
    .sort(byDate((item) => item.from));

  return {
    karma: Math.round(row.karma),
    karmaTrend: trend(row.karma_trend),
    karmaLastUpdate: Math.round(num(row, "karma_last_update")),
    karmaGraph,
    karmaUpdates,
    completedCount: count(row, "completed_count"),
    days,
    weeks,
    goals: {
      dailyGoal: count(goals, "daily_goal"),
      weeklyGoal: count(goals, "weekly_goal"),
      daysOff,
      vacationMode: flag(goals, "vacation_mode"),
      karmaDisabled: flag(goals, "karma_disabled"),
      currentDailyStreak: streak(goals?.current_daily_streak),
      lastDailyStreak: streak(goals?.last_daily_streak),
      maxDailyStreak: streak(goals?.max_daily_streak),
      currentWeeklyStreak: streak(goals?.current_weekly_streak),
      lastWeeklyStreak: streak(goals?.last_weekly_streak),
      maxWeeklyStreak: streak(goals?.max_weekly_streak),
    },
  };
}

/** The goal settings Todoist's `update_goals` command takes. */
export type KarmaGoalsInput = {
  dailyGoal?: number;
  weeklyGoal?: number;
  daysOff?: number[];
  vacationMode?: boolean;
  karmaDisabled?: boolean;
};

/** The `args` of an `update_goals` command, only for the fields given. */
export function updateGoalsArgs(
  input: KarmaGoalsInput
): Record<string, unknown> {
  const args: Record<string, unknown> = {};
  if (input.dailyGoal !== undefined) {
    args.daily_goal = input.dailyGoal;
  }
  if (input.weeklyGoal !== undefined) {
    args.weekly_goal = input.weeklyGoal;
  }
  if (input.daysOff !== undefined) {
    args.ignore_days = [...new Set(input.daysOff)].sort((a, b) => a - b);
  }
  if (input.vacationMode !== undefined) {
    args.vacation_mode = input.vacationMode ? 1 : 0;
  }
  if (input.karmaDisabled !== undefined) {
    args.karma_disabled = input.karmaDisabled ? 1 : 0;
  }
  return args;
}
