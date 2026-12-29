import { format, formatDistanceStrict, isValid } from "date-fns";
import { formatInTimeZone } from "date-fns-tz";

const SECOND_MS = 1000;
const MINUTE_MS = 60 * SECOND_MS;
const HOUR_MS = 60 * MINUTE_MS;
const DAY_MS = 24 * HOUR_MS;

const APP_DATE = "MMM d, yyyy";
const APP_DATE_SHORT = "MMM d";
const APP_DATE_TIME = "MMM d, yyyy 'at' h:mm a";
const APP_EXACT = "MMM d, yyyy 'at' h:mm:ss a";

const CALENDAR_DAY = /^(\d{4})-(\d{2})-(\d{2})/;

export type AppDateInput = Date | string | number | null | undefined;

export function toAppDate(value: AppDateInput): Date | null {
  if (value == null || value === "") {
    return null;
  }
  const date = value instanceof Date ? value : new Date(value);
  return isValid(date) ? date : null;
}

function formatValid(value: AppDateInput, pattern: string): string | null {
  const date = toAppDate(value);
  return date ? format(date, pattern) : null;
}

/** Local calendar day, such as Oct 6, 2026. */
export function formatAppDate(value: AppDateInput): string | null {
  return formatValid(value, APP_DATE);
}

/** Short local day, such as Oct 6. */
export function formatAppDateShort(value: AppDateInput): string | null {
  return formatValid(value, APP_DATE_SHORT);
}

/** Local date and time, such as Oct 6, 2026 at 5:34 PM. */
export function formatAppDateTime(value: AppDateInput): string | null {
  return formatValid(value, APP_DATE_TIME);
}

/** Full local timestamp for tooltips. */
export function formatAppExact(value: AppDateInput): string | null {
  return formatValid(value, APP_EXACT);
}

/**
 * The calendar day, YYYY-MM-DD, that a person sees on their clock at `at`.
 * With no zone it is the runtime's own zone, which in the browser is the
 * viewer's. Use this, not `toISOString().slice(0, 10)`, for any day a person
 * picks or sees: 10:34 PM on Dec 14 in New York is already Dec 15 in UTC.
 * Throws a RangeError for an unknown zone name.
 */
export function localCalendarDay(at: Date = new Date(), timeZone?: string) {
  return timeZone === undefined
    ? format(at, "yyyy-MM-dd")
    : formatInTimeZone(at, timeZone, "yyyy-MM-dd");
}

/**
 * Format the calendar day written in the value, without shifting it into
 * another timezone. ISO timestamps use their YYYY-MM-DD prefix.
 */
export function formatAppCalendarDate(value: AppDateInput): string | null {
  if (value == null || value === "") {
    return null;
  }
  const source = value instanceof Date ? value.toISOString() : String(value);
  const match = CALENDAR_DAY.exec(source);
  if (!match) {
    return formatAppDate(value);
  }
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  return format(new Date(year, month - 1, day), APP_DATE);
}

/**
 * Short label for an analytics bucket. Buckets are already local calendar
 * days, so use the date written in the value instead of shifting it again.
 */
export function formatAppChartDay(value: string | Date | number): string {
  const source = value instanceof Date ? value.toISOString() : String(value);
  const match = CALENDAR_DAY.exec(source);
  if (!match) {
    return formatInTimeZone(value, "UTC", APP_DATE_SHORT);
  }
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  return format(new Date(year, month - 1, day), APP_DATE_SHORT);
}

/**
 * Axis label for a bucket. A series that crosses a calendar year includes
 * the year so June 2024 and June 2025 stay distinct.
 */
export function formatAnalyticsBucketLabel(
  value: string,
  series: readonly string[]
): string {
  const spansYears = new Set(series.map((ts) => ts.slice(0, 4))).size > 1;
  const monthSeries =
    series.length > 0 && series.every((ts) => ts.slice(8, 10) === "01");
  if (monthSeries) {
    const match = CALENDAR_DAY.exec(value);
    if (!match) {
      return formatAppChartDay(value);
    }
    const date = new Date(Number(match[1]), Number(match[2]) - 1, 1);
    return format(date, spansYears ? "MMM yyyy" : APP_DATE_SHORT);
  }
  const day = formatAppChartDay(value);
  if (!spansYears) {
    return day;
  }
  return `${day}, ${value.slice(0, 4)}`;
}

/** Distance from target to now, such as "3 minutes ago". */
export function formatRelativeTime(target: Date, now: Date): string {
  return formatDistanceStrict(target, now, { addSuffix: true });
}

/** How long to wait before the relative label can change. */
export function relativeTimeRefreshDelay(
  targetMs: number,
  nowMs: number
): number {
  const elapsed = Math.abs(nowMs - targetMs);
  if (elapsed < MINUTE_MS) {
    const untilNextSecond = SECOND_MS - (elapsed % SECOND_MS);
    return untilNextSecond === 0 ? SECOND_MS : untilNextSecond;
  }
  if (elapsed < HOUR_MS) {
    const untilNextMinute = MINUTE_MS - (elapsed % MINUTE_MS);
    return untilNextMinute === 0 ? MINUTE_MS : untilNextMinute;
  }
  if (elapsed < DAY_MS) {
    const untilNextHour = HOUR_MS - (elapsed % HOUR_MS);
    return untilNextHour === 0 ? HOUR_MS : untilNextHour;
  }
  return DAY_MS;
}
