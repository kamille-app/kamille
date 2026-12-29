import type { Streak } from "@/lib/streak/days";

const number = (value: number) => value.toLocaleString("en-US");

/** "1 day", "12 days" */
export const daysText = (count: number) =>
  `${number(count)} ${count === 1 ? "day" : "days"}`;

function dateOf(day: string): Date {
  const [year, month, date] = day.split("-").map(Number);
  return new Date(year!, month! - 1, date);
}

const format = (day: string, options: Intl.DateTimeFormatOptions) =>
  dateOf(day).toLocaleDateString("en-US", options);

/** "Dec 22" */
export const shortDay = (day: string) =>
  format(day, { month: "short", day: "numeric" });

/** "Tue" */
export const weekday = (day: string) => format(day, { weekday: "short" });

/** "December 2026" */
export const monthName = (day: string) =>
  format(day, { month: "long", year: "numeric" });

/** What today asks for, or that nothing is left to do. */
export function streakLine({ done, current, ended }: Streak): string {
  if (done) {
    return `Today is done. Come back tomorrow for day ${number(current + 1)}.`;
  }
  if (current > 0) {
    return `Do any one thing before midnight to make it ${number(current + 1)}.`;
  }
  return ended
    ? `Your ${number(ended.length)}-day streak ended on ${shortDay(ended.on)}. Do any one thing today to start a new one.`
    : "Do any one thing in Kamille today to start one.";
}

/** The header button, for a screen reader. */
export function streakLabel({ done, current }: Streak): string {
  return `Daily streak: ${daysText(current)}. ${
    done ? "Today is done." : "Nothing done today yet."
  }`;
}

/** The message on the day's first action. */
export const keptText = (current: number) =>
  current === 1 ? "Day 1 of a new streak" : `${daysText(current)} in a row`;
