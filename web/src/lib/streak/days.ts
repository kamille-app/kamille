import { addCalendarDays } from "@/lib/training-week/assemble";

/** What the page gets. Days are `YYYY-MM-DD`. */
export type Streak = {
  /** Today in the account's time zone. */
  today: string;
  /** Something was done today. */
  done: boolean;
  /** Days in a row up to today, or up to yesterday while today is open. */
  current: number;
  longest: number;
  /** Every day that ever counted. */
  total: number;
  /** The last streak, once a day was missed and nothing was done since. */
  ended: { length: number; on: string } | null;
  /** The days that counted in the last year, oldest first. */
  days: string[];
};

const SHOWN_DAYS = 366;

/** `days` are different days, oldest first. */
export function streakFrom(days: readonly string[], today: string): Streak {
  let length = 0;
  let longest = 0;
  let previous: string | undefined;
  for (const day of days) {
    length =
      previous !== undefined && day === addCalendarDays(previous, 1)
        ? length + 1
        : 1;
    longest = Math.max(longest, length);
    previous = day;
  }
  // Someone who flew west did today's thing on a day that is still to come.
  const done = previous !== undefined && previous >= today;
  const alive = done || previous === addCalendarDays(today, -1);
  const from = addCalendarDays(today, -SHOWN_DAYS);
  return {
    today,
    done,
    current: alive ? length : 0,
    longest,
    total: days.length,
    ended: previous !== undefined && !alive ? { length, on: previous } : null,
    days: days.filter((day) => day > from),
  };
}
