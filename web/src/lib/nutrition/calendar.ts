import { addCalendarDays } from "@/lib/training-week/assemble";

const CALENDAR_DAY = /^(\d{4})-(\d{2})-(\d{2})$/;

export function isCalendarDate(value: string): boolean {
  const match = CALENDAR_DAY.exec(value);
  if (!match) {
    return false;
  }
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  const date = new Date(Date.UTC(year, month - 1, day));
  return (
    date.getUTCFullYear() === year &&
    date.getUTCMonth() === month - 1 &&
    date.getUTCDate() === day
  );
}

export function weekdayIndex(day: string): number {
  const match = CALENDAR_DAY.exec(day);
  if (!match || !isCalendarDate(day)) {
    return 0;
  }
  const year = Number(match[1]);
  const month = Number(match[2]);
  const date = Number(match[3]);
  return new Date(Date.UTC(year, month - 1, date)).getUTCDay();
}

/** Whole days from `start` to `end`. Negative when `end` is earlier. */
export function daysBetween(start: string, end: string): number {
  const startMatch = CALENDAR_DAY.exec(start);
  const endMatch = CALENDAR_DAY.exec(end);
  if (!startMatch || !endMatch) {
    return 0;
  }
  const startUtc = Date.UTC(
    Number(startMatch[1]),
    Number(startMatch[2]) - 1,
    Number(startMatch[3])
  );
  const endUtc = Date.UTC(
    Number(endMatch[1]),
    Number(endMatch[2]) - 1,
    Number(endMatch[3])
  );
  return Math.round((endUtc - startUtc) / 86_400_000);
}

export function eachDate(start: string, end: string): string[] {
  if (daysBetween(start, end) < 0) {
    return [];
  }
  const dates: string[] = [];
  let cursor = start;
  while (daysBetween(cursor, end) >= 0) {
    dates.push(cursor);
    cursor = addCalendarDays(cursor, 1);
  }
  return dates;
}

export function earlierDate(left: string, right: string): string {
  return daysBetween(left, right) >= 0 ? left : right;
}

export function laterDate(left: string, right: string): string {
  return daysBetween(left, right) >= 0 ? right : left;
}

export { addCalendarDays };
