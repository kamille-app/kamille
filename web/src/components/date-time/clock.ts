/**
 * Days and times for the shared date picker. Days are YYYY-MM-DD in the
 * user's own calendar, times are HH:MM on a 24-hour clock. Nothing here is
 * about any one page, so every page can use it.
 */

export function dayFromDate(value: Date): string {
  return `${value.getFullYear()}-${String(value.getMonth() + 1).padStart(2, "0")}-${String(value.getDate()).padStart(2, "0")}`;
}

export function dateFromDay(day: string): Date {
  const [year, month, date] = day.split("-").map(Number);
  return new Date(year, month - 1, date);
}

function utcDay(day: string): Date {
  const [year, month, date] = day.split("-").map(Number);
  return new Date(Date.UTC(year, month - 1, date));
}

/**
 * A day in words: "Today", "Tomorrow", "Yesterday", else "Fri, Dec 18",
 * with the year when it isn't this one.
 */
export function dayInWords(day: string, today: string): string {
  const offset = Math.round(
    (utcDay(day).getTime() - utcDay(today).getTime()) / 86_400_000
  );
  if (offset === 0) {
    return "Today";
  }
  if (offset === 1) {
    return "Tomorrow";
  }
  if (offset === -1) {
    return "Yesterday";
  }
  return utcDay(day).toLocaleDateString("en-US", {
    weekday: "short",
    month: "short",
    day: "numeric",
    year: day.slice(0, 4) === today.slice(0, 4) ? undefined : "numeric",
    timeZone: "UTC",
  });
}

/**
 * Reads a typed time: "8pm", "8 p.m.", "20:00", "9:30 am", "0930", "noon"
 * or "midnight". Returns HH:MM, or null for text it can't read.
 */
export function parseClock(input: string): string | null {
  const text = input
    .toLowerCase()
    .replace(/\./g, "")
    .replace(/\s+/g, " ")
    .trim();
  if (!text) {
    return null;
  }
  if (text === "noon" || text === "midday") {
    return "12:00";
  }
  if (text === "midnight") {
    return "00:00";
  }
  const match = /^(\d{1,2})(?:[:h ]?(\d{2}))? ?(am|pm|a|p)?$/.exec(text);
  if (!match) {
    return null;
  }
  let hour = Number(match[1]);
  const minute = match[2] === undefined ? 0 : Number(match[2]);
  const half = match[3]?.[0];
  if (minute > 59) {
    return null;
  }
  if (half) {
    if (hour < 1 || hour > 12) {
      return null;
    }
    hour = (hour % 12) + (half === "p" ? 12 : 0);
  } else if (hour > 23) {
    return null;
  }
  return `${String(hour).padStart(2, "0")}:${String(minute).padStart(2, "0")}`;
}

/** "8 PM", "9:30 AM". */
export function formatClock(time: string): string {
  const [hours, minutes] = time.split(":").map(Number);
  const suffix = hours >= 12 ? "PM" : "AM";
  const hour12 = hours % 12 === 0 ? 12 : hours % 12;
  return minutes === 0
    ? `${hour12} ${suffix}`
    : `${hour12}:${String(minutes).padStart(2, "0")} ${suffix}`;
}

/** Every half hour of the day, for the time list. */
export const HALF_HOURS: string[] = Array.from(
  { length: 48 },
  (_, index) =>
    `${String(Math.floor(index / 2)).padStart(2, "0")}:${index % 2 ? "30" : "00"}`
);
