import { streakFrom } from "@/lib/streak/days";
import { addCalendarDays } from "@/lib/training-week/assemble";

/** `count` days in a row, the last of them `ago` days before `today`. */
export const daysInARow = (today: string, count: number, ago: number) =>
  Array.from({ length: count }, (_, index) =>
    addCalendarDays(today, index - ago - count + 1)
  );

export const streak = (count: number, ago: number, today = "2026-12-25") =>
  streakFrom(daysInARow(today, count, ago), today);
