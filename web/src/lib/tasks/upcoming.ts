import { addDays, daysBetween } from "@/lib/tasks/view";

/**
 * Days for the Upcoming view's week strip, as Todoist shows it. Days are
 * YYYY-MM-DD; a week starts on `weekStartsOn`, 0 for Sunday to 6 for
 * Saturday. Safe to import from client code.
 */

function utc(day: string): Date {
  const [year, month, date] = day.split("-").map(Number);
  return new Date(Date.UTC(year, month - 1, date));
}

/** 0 for Sunday to 6 for Saturday. */
export function weekdayOf(day: string): number {
  return utc(day).getUTCDay();
}

/** The first day of the week `day` is in. */
export function startOfWeek(day: string, weekStartsOn: number): string {
  return addDays(day, -((weekdayOf(day) - weekStartsOn + 7) % 7));
}

/** The seven days from `start`. */
export function weekDays(start: string): string[] {
  return Array.from({ length: 7 }, (_, index) => addDays(start, index));
}

/**
 * The day a week starts on where the browser is set, as the calendar there
 * shows it: Sunday in the US, Monday in most of Europe. Monday when the
 * browser doesn't say.
 */
export function localWeekStart(locale?: string): number {
  try {
    const tag =
      locale ??
      (typeof navigator !== "undefined" ? navigator.language : undefined) ??
      "en-US";
    const info = new Intl.Locale(tag) as Intl.Locale & {
      getWeekInfo?: () => { firstDay: number };
      weekInfo?: { firstDay: number };
    };
    const firstDay = info.getWeekInfo?.().firstDay ?? info.weekInfo?.firstDay;
    if (typeof firstDay === "number" && firstDay >= 1 && firstDay <= 7) {
      return firstDay % 7;
    }
  } catch {
    // An odd language tag: fall back below.
  }
  return 1;
}

/**
 * The days Upcoming lists: every day from today through `everyDayThrough`,
 * each with its heading even when nothing is due, as in Todoist, then only
 * the later days that have tasks.
 */
export function upcomingDays(
  today: string,
  everyDayThrough: string,
  taskDays: Iterable<string>
): string[] {
  const days = new Set<string>();
  const span = Math.max(0, daysBetween(today, everyDayThrough));
  for (let index = 0; index <= span; index += 1) {
    days.add(addDays(today, index));
  }
  for (const day of taskDays) {
    if (day >= today) {
      days.add(day);
    }
  }
  return [...days].sort();
}

/** "Dec 18 · Tomorrow · Friday", "Dec 20 · Sunday", Todoist's day heading. */
export function upcomingDayTitle(day: string, today: string): string {
  const date = utc(day);
  const sameYear = day.slice(0, 4) === today.slice(0, 4);
  const short = date.toLocaleDateString("en-US", {
    month: "short",
    day: "numeric",
    year: sameYear ? undefined : "numeric",
    timeZone: "UTC",
  });
  const weekday = date.toLocaleDateString("en-US", {
    weekday: "long",
    timeZone: "UTC",
  });
  const offset = daysBetween(today, day);
  const relative =
    offset === 0 ? "Today" : offset === 1 ? "Tomorrow" : undefined;
  return [short, relative, weekday].filter(Boolean).join(" · ");
}

/** "December 2026". */
export function monthTitle(day: string): string {
  return utc(day).toLocaleDateString("en-US", {
    month: "long",
    year: "numeric",
    timeZone: "UTC",
  });
}

/** "Thu" or, with `narrow`, "T". */
export function weekdayName(day: string, narrow = false): string {
  return utc(day).toLocaleDateString("en-US", {
    weekday: narrow ? "narrow" : "short",
    timeZone: "UTC",
  });
}

/** The later of two days. */
export function laterDay(a: string, b: string): string {
  return a > b ? a : b;
}
