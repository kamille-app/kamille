import {
  addDays,
  nextWeekDate,
  weekday,
  weekendDate,
} from "@/lib/dates/typed-date";

export {
  nextWeekDate,
  parseTypedDate,
  weekendDate,
} from "@/lib/dates/typed-date";

/**
 * Dates for the Reschedule picker, like Todoist's. Pure and safe to import
 * from client code. Days are YYYY-MM-DD in the user's own calendar.
 */

export type QuickDate = {
  key: "today" | "tomorrow" | "weekend" | "nextWeek";
  label: string;
  date: string;
};

export function quickDates(today: string): QuickDate[] {
  const day = weekday(today);
  return [
    { key: "today", label: "Today", date: today },
    { key: "tomorrow", label: "Tomorrow", date: addDays(today, 1) },
    {
      key: "weekend",
      label: day === 6 || day === 0 ? "Next weekend" : "This weekend",
      date: weekendDate(today),
    },
    { key: "nextWeek", label: "Next week", date: nextWeekDate(today) },
  ];
}

/** "Tue" within this week, else "Mon, Dec 21", as Todoist's picker shows. */
export function shortDay(date: string, today: string): string {
  const [year, month, day] = date.split("-").map(Number);
  const value = new Date(Date.UTC(year, month - 1, day));
  const thisWeek = date >= today && date < nextWeekDate(today);
  return value.toLocaleDateString("en-US", {
    weekday: "short",
    ...(thisWeek
      ? {}
      : {
          month: "short",
          day: "numeric",
          year: date.slice(0, 4) === today.slice(0, 4) ? undefined : "numeric",
        }),
    timeZone: "UTC",
  });
}
