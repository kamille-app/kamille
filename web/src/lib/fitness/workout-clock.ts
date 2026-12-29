/**
 * A workout's date and start time are entered in a time zone. activities.start_time
 * stores that instant's UTC clock in a timestamp without time zone.
 */

export type ZonedWallTime =
  { ok: true; instant: Date } | { ok: false; reason: "invalid" | "gap" };

const DATE = /^(\d{4})-(\d{2})-(\d{2})$/;
const DAY_MS = 24 * 60 * 60 * 1000;
const TIME = /^(\d{2}):(\d{2})$/;

export function isTimeZoneName(value: string): boolean {
  try {
    Intl.DateTimeFormat("en-US", { timeZone: value }).format(new Date());
    return true;
  } catch {
    return false;
  }
}

/**
 * Convert a wall-clock date and minute in `timeZone` to a UTC instant.
 * A time that does not exist on a spring-forward day is a gap.
 * A time that happens twice on a fall-back day uses the first occurrence.
 */
export function zonedWallTimeToUtc(
  date: string,
  time: string,
  timeZone: string
): ZonedWallTime {
  if (!isTimeZoneName(timeZone)) {
    return { ok: false, reason: "invalid" };
  }
  const dateMatch = DATE.exec(date);
  const timeMatch = TIME.exec(time);
  if (!dateMatch || !timeMatch) {
    return { ok: false, reason: "invalid" };
  }
  const year = Number(dateMatch[1]);
  const month = Number(dateMatch[2]);
  const day = Number(dateMatch[3]);
  const hour = Number(timeMatch[1]);
  const minute = Number(timeMatch[2]);
  if (month < 1 || month > 12 || hour > 23 || minute > 59) {
    return { ok: false, reason: "invalid" };
  }
  const probe = new Date(Date.UTC(year, month - 1, day));
  if (
    probe.getUTCFullYear() !== year ||
    probe.getUTCMonth() !== month - 1 ||
    probe.getUTCDate() !== day
  ) {
    return { ok: false, reason: "invalid" };
  }

  // With the offsets of the day before and after, one of them is right, or
  // both when the time happens twice, or none when the clocks skip it.
  const wallAsUtc = Date.UTC(year, month - 1, day, hour, minute, 0);
  const instants = [-DAY_MS, DAY_MS]
    .map((shift) => wallAsUtc - zoneOffsetMs(wallAsUtc + shift, timeZone))
    .filter((instant) => {
      const back = instantFieldsInZone(new Date(instant), timeZone);
      return back.date === date && back.time === time;
    });
  if (instants.length === 0) {
    return { ok: false, reason: "gap" };
  }
  return { ok: true, instant: new Date(Math.min(...instants)) };
}

export function isFutureInstant(
  instant: Date,
  now: Date = new Date()
): boolean {
  return instant.getTime() > now.getTime();
}

/** Date and minute of an instant as shown in a time zone. */
export function instantFieldsInZone(
  instant: Date,
  timeZone: string
): { date: string; time: string } {
  const parts = zoneParts(instant.getTime(), timeZone);
  const month = String(parts.month).padStart(2, "0");
  const day = String(parts.day).padStart(2, "0");
  const hour = String(parts.hour).padStart(2, "0");
  const minute = String(parts.minute).padStart(2, "0");
  return {
    date: `${parts.year}-${month}-${day}`,
    time: `${hour}:${minute}`,
  };
}

type ZoneParts = {
  year: number;
  month: number;
  day: number;
  hour: number;
  minute: number;
  second: number;
};

function zoneParts(utcMs: number, timeZone: string): ZoneParts {
  const parts = new Intl.DateTimeFormat("en-US", {
    timeZone,
    hourCycle: "h23",
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  }).formatToParts(new Date(utcMs));
  const read = (type: Intl.DateTimeFormatPartTypes) =>
    Number(parts.find((part) => part.type === type)?.value ?? "0");
  let hour = read("hour");
  if (hour === 24) {
    hour = 0;
  }
  return {
    year: read("year"),
    month: read("month"),
    day: read("day"),
    hour,
    minute: read("minute"),
    second: read("second"),
  };
}

/** Milliseconds to add to a UTC instant to reach the zone's wall clock, read as UTC. */
function zoneOffsetMs(utcMs: number, timeZone: string): number {
  const parts = zoneParts(utcMs, timeZone);
  const wallAsUtc = Date.UTC(
    parts.year,
    parts.month - 1,
    parts.day,
    parts.hour,
    parts.minute,
    parts.second
  );
  return wallAsUtc - utcMs;
}
