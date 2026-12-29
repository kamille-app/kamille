import { fromZonedTime } from "date-fns-tz";
import type { GithubCounts } from "@/integrations/github/summary";

/** Everything added up, closed pull requests too. */
export function contributionsTotal(counts: GithubCounts): number {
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

/**
 * Words and week rules for GitHub totals shown to friends. Pure, so the
 * profile and the Feed can format them without touching the database.
 */

export type ProfileGithubTotals = {
  week: GithubCounts;
  last30Days: GithubCounts;
};

export function shiftDay(day: string, days: number): string {
  const at = new Date(`${day}T00:00:00Z`);
  at.setUTCDate(at.getUTCDate() + days);
  return at.toISOString().slice(0, 10);
}

export function sundayOf(monday: string): string {
  return shiftDay(monday, 6);
}

export function startOfLocalDay(day: string, zone: string): Date {
  return fromZonedTime(`${day}T00:00:00`, zone);
}

/** Last millisecond of `day` in `zone`, so a Sunday post tops that day. */
export function endOfLocalDay(day: string, zone: string): Date {
  return new Date(startOfLocalDay(shiftDay(day, 1), zone).getTime() - 1);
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

function monthDay(day: string, withYear: boolean): string {
  const month = MONTHS[Number(day.slice(5, 7)) - 1] ?? "";
  const date = Number(day.slice(8, 10));
  return withYear ? `${month} ${date}, ${day.slice(0, 4)}` : `${month} ${date}`;
}

/**
 * The finished week as the Feed names it: "GitHub · Dec 7–13",
 * "GitHub · Nov 30–Dec 6", or "GitHub · Dec 28, 2025–Jan 3, 2026".
 */
export function githubWeekLabel(monday: string): string {
  const sunday = sundayOf(monday);
  const sameYear = monday.slice(0, 4) === sunday.slice(0, 4);
  const sameMonth = sameYear && monday.slice(5, 7) === sunday.slice(5, 7);
  if (sameMonth) {
    return `GitHub · ${monthDay(monday, false)}–${Number(sunday.slice(8, 10))}`;
  }
  if (sameYear) {
    return `GitHub · ${monthDay(monday, false)}–${monthDay(sunday, false)}`;
  }
  return `GitHub · ${monthDay(monday, true)}–${monthDay(sunday, true)}`;
}

/** The week is over once the owner's local today is the following Monday. */
export function weekIsComplete(monday: string, today: string): boolean {
  return today > sundayOf(monday);
}

/**
 * A week appears in the Feed only when it ended after GitHub was connected:
 * the instant the following Monday begins in the owner's zone is after
 * `connectedAt`. Weeks that ended before the connection stay off the Feed.
 */
export function weekEndedAfterConnect(
  monday: string,
  connectedAt: Date,
  zone: string
): boolean {
  return (
    startOfLocalDay(shiftDay(monday, 7), zone).getTime() > connectedAt.getTime()
  );
}

function plural(count: number, one: string, many: string): string {
  return `${count.toLocaleString("en-US")} ${count === 1 ? one : many}`;
}

function weekBits(counts: GithubCounts): string[] {
  const bits: string[] = [];
  if (counts.commits > 0) {
    bits.push(plural(counts.commits, "commit", "commits"));
  }
  if (counts.prsOpened > 0) {
    bits.push(
      plural(counts.prsOpened, "pull request opened", "pull requests opened")
    );
  }
  if (counts.prsMerged > 0) {
    bits.push(
      plural(counts.prsMerged, "pull request merged", "pull requests merged")
    );
  }
  if (counts.reviews > 0) {
    bits.push(plural(counts.reviews, "review", "reviews"));
  }
  if (counts.comments > 0) {
    bits.push(plural(counts.comments, "comment", "comments"));
  }
  if (counts.issuesOpened > 0) {
    bits.push(plural(counts.issuesOpened, "issue opened", "issues opened"));
  }
  return bits;
}

/** Compact profile line. Null when both periods are empty. */
export function profileGithubLine(totals: ProfileGithubTotals): string | null {
  const weekTotal = contributionsTotal(totals.week);
  const monthTotal = contributionsTotal(totals.last30Days);
  if (weekTotal === 0 && monthTotal === 0) {
    return null;
  }
  const parts = ["GitHub"];
  const week = weekBits({
    ...totals.week,
    prsClosed: 0,
  });
  if (week.length > 0) {
    parts.push(`${week.join(", ")} this week`);
  }
  if (monthTotal > 0) {
    parts.push(
      `${plural(monthTotal, "contribution", "contributions")} in the last 30 days`
    );
  }
  return parts.join(" · ");
}

/** Weekly Feed sentence: kinds that are zero are left out. Closed PRs stay off. */
export function githubWeekLine(counts: GithubCounts): string {
  return weekBits(counts).join(", ");
}
