import { format } from "date-fns";
import { toAppDate } from "@/lib/datetime";

const DAY_MS = 24 * 60 * 60 * 1000;
const WEEKDAY_RANGE = 7;

export type FeedDay<T> = {
  /** Local calendar day as YYYY-MM-DD, or "undated" for rows with no start time. */
  key: string;
  /** "Today", "Yesterday", a weekday within the past week, else "Dec 10". */
  label: string;
  /** The rest of the date, such as "Sunday, Dec 14", so the day is never ambiguous. */
  detail: string | null;
  items: T[];
};

export const UNDATED_DAY = "undated";

/** Local calendar day for an instant, as YYYY-MM-DD. */
export function localDayKey(value: Date): string {
  return format(value, "yyyy-MM-dd");
}

function dayFromKey(key: string): Date {
  const [year, month, day] = key.split("-").map(Number);
  return new Date(year, month - 1, day);
}

/** Whole local calendar days from `day` to `today`; 1 means yesterday. */
function daysAgo(day: string, today: string): number {
  return Math.round(
    (dayFromKey(today).getTime() - dayFromKey(day).getTime()) / DAY_MS
  );
}

export function feedDayLabel(
  key: string,
  now: Date = new Date()
): { label: string; detail: string | null } {
  if (key === UNDATED_DAY) {
    return { label: "No date", detail: null };
  }
  const today = localDayKey(now);
  const date = dayFromKey(key);
  const offset = daysAgo(key, today);
  const sameYear = key.slice(0, 4) === today.slice(0, 4);
  const shortDate = format(date, sameYear ? "MMM d" : "MMM d, yyyy");

  if (offset === 0) {
    return { label: "Today", detail: format(date, "EEEE, MMM d") };
  }
  if (offset === 1) {
    return { label: "Yesterday", detail: format(date, "EEEE, MMM d") };
  }
  if (offset > 1 && offset < WEEKDAY_RANGE) {
    return { label: format(date, "EEEE"), detail: shortDate };
  }
  return { label: shortDate, detail: format(date, "EEEE") };
}

/**
 * The day a Feed row belongs to. A row with a calendar `day` (a book
 * finished on Dec 12) keeps it; anything else uses its start time in the
 * viewer's time zone.
 */
function feedDayKey(item: {
  startTime?: string | null;
  day?: string | null;
}): string | null {
  if (item.day) {
    return item.day;
  }
  const start = toAppDate(item.startTime ?? null);
  return start ? localDayKey(start) : null;
}

/**
 * Groups feed rows by the viewer's local calendar day, newest day first,
 * keeping the order rows already have within a day. Rows with no date go
 * last.
 */
export function groupFeedByDay<
  T extends { startTime?: string | null; day?: string | null },
>(items: readonly T[], now: Date = new Date()): FeedDay<T>[] {
  const groups = new Map<string, T[]>();
  const undated: T[] = [];
  for (const item of items) {
    const key = feedDayKey(item);
    if (!key) {
      undated.push(item);
      continue;
    }
    const list = groups.get(key);
    if (list) {
      list.push(item);
    } else {
      groups.set(key, [item]);
    }
  }

  const days: FeedDay<T>[] = [...groups.entries()]
    .sort(([a], [b]) => (a < b ? 1 : a > b ? -1 : 0))
    .map(([key, dayItems]) => ({
      key,
      ...feedDayLabel(key, now),
      items: dayItems,
    }));
  if (undated.length > 0) {
    days.push({
      key: UNDATED_DAY,
      ...feedDayLabel(UNDATED_DAY, now),
      items: undated,
    });
  }
  return days;
}

/** Local start time for a feed row, such as "7:30 AM". */
export function formatFeedTime(value: string | null): string | null {
  const date = toAppDate(value);
  return date ? format(date, "h:mm a") : null;
}
