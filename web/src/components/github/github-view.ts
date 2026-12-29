import type { GithubCounts, GithubDay } from "@/integrations/github/summary";

/**
 * Pure helpers for the GitHub tab: the calendar grid, the daily bars and
 * the words. No React, so tests can cover them.
 */

export function dayTotal(counts: GithubCounts): number {
  return (
    counts.commits +
    counts.prsOpened +
    counts.prsMerged +
    counts.prsClosed +
    counts.reviews +
    counts.comments +
    counts.issuesOpened
  );
}

export function addDays(day: string, days: number): string {
  const at = new Date(`${day}T00:00:00Z`);
  at.setUTCDate(at.getUTCDate() + days);
  return at.toISOString().slice(0, 10);
}

export type CalendarCell = {
  day: string;
  total: number;
  /** 0 for none, then 1 to 4 by how busy the day was. */
  level: 0 | 1 | 2 | 3 | 4;
  future: boolean;
};

/**
 * 53 columns of Monday-to-Sunday weeks ending with the week of `today`.
 * Levels follow the busiest day in view, so a quiet year still shows its
 * shape.
 */
export function calendarWeeks(
  days: readonly GithubDay[],
  weekStart: string,
  today: string
): CalendarCell[][] {
  const totals = new Map(days.map((entry) => [entry.day, dayTotal(entry)]));
  const first = addDays(weekStart, -52 * 7);
  const max = Math.max(0, ...totals.values());
  const weeks: CalendarCell[][] = [];
  for (let week = 0; week < 53; week += 1) {
    const cells: CalendarCell[] = [];
    for (let weekday = 0; weekday < 7; weekday += 1) {
      const day = addDays(first, week * 7 + weekday);
      const total = totals.get(day) ?? 0;
      cells.push({
        day,
        total,
        level: levelOf(total, max),
        future: day > today,
      });
    }
    weeks.push(cells);
  }
  return weeks;
}

export function levelOf(total: number, max: number): CalendarCell["level"] {
  if (total <= 0 || max <= 0) {
    return 0;
  }
  const share = total / max;
  if (share > 0.75) return 4;
  if (share > 0.5) return 3;
  if (share > 0.25) return 2;
  return 1;
}

/** One bar per day for the last `count` days, oldest first. */
export function dailyBars(
  days: readonly GithubDay[],
  today: string,
  count = 30
): Array<{ day: string; total: number; commits: number }> {
  const byDay = new Map(days.map((entry) => [entry.day, entry]));
  const out: Array<{ day: string; total: number; commits: number }> = [];
  for (let index = count - 1; index >= 0; index -= 1) {
    const day = addDays(today, -index);
    const entry = byDay.get(day);
    out.push({
      day,
      total: entry ? dayTotal(entry) : 0,
      commits: entry?.commits ?? 0,
    });
  }
  return out;
}

export function plural(count: number, one: string, many: string): string {
  return `${count.toLocaleString("en-US")} ${count === 1 ? one : many}`;
}

const MONTHS = [
  "Jan",
  "Feb",
  "Mar",
  "Apr",
  "May",
  "Jun",
  "Jul",
  "Aug",
  "Sep",
  "Oct",
  "Nov",
  "Dec",
];

/** "Dec 3" (or "Dec 3, 2025" when `withYear`), from `YYYY-MM-DD`. */
export function shortDay(day: string, withYear = false): string {
  const month = MONTHS[Number(day.slice(5, 7)) - 1] ?? "";
  const date = Number(day.slice(8, 10));
  return withYear ? `${month} ${date}, ${day.slice(0, 4)}` : `${month} ${date}`;
}

export function monthName(day: string): string {
  return MONTHS[Number(day.slice(5, 7)) - 1] ?? "";
}

/** "2019 Q2" from "2019Q2". */
export function quarterLabel(key: string): string {
  return key.replace("Q", " Q");
}
