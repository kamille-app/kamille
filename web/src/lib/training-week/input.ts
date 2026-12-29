import { realCalendarDate } from "@/lib/dates/calendar-date";
import { parse, type } from "@/lib/validation";

const CALENDAR_DATE = /^\d{4}-\d{2}-\d{2}$/;
const TIME_ZONE_INPUT = /^[A-Za-z0-9_+\-/]{1,64}$/;

export const requestedTimeZone = type("string | null").pipe((value) => {
  if (value == null) {
    return null;
  }
  const trimmed = value.trim();
  if (!TIME_ZONE_INPUT.test(trimmed)) {
    return null;
  }
  return trimmed;
});

export const weekField = type("string | null").pipe((value, ctx) => {
  if (value == null || value === "") {
    return null;
  }
  if (!CALENDAR_DATE.test(value)) {
    return ctx.error({ message: "Week must be YYYY-MM-DD" });
  }
  return (
    realCalendarDate(value) ??
    ctx.error({ message: "Week must be a real calendar date" })
  );
});

export function parseRequestedTimeZone(
  value: string | null | undefined
): string | null {
  return parse(requestedTimeZone, value ?? null);
}

export function parseWeekField(
  value: string | null | undefined
): string | null {
  return parse(weekField, value ?? null);
}
