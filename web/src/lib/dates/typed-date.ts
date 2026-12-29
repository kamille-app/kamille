/**
 * Reads dates people type into the date picker. Pure and safe to import from
 * client code. Days are YYYY-MM-DD in the user's own calendar.
 *
 * Two readings share the same words: `parseTypedDate` looks forward, for
 * plans such as tasks ("fri" is the coming Friday), and `parsePastDate`
 * looks back, for things that already happened such as a book finished or
 * a film watched ("fri" is the last Friday, "dec 3" the last December 3).
 */

const DAY_MS = 86_400_000;

function utcDay(day: string): Date {
  const [year, month, date] = day.split("-").map(Number);
  return new Date(Date.UTC(year, month - 1, date));
}

function isoDay(year: number, month: number, day: number): string {
  return `${String(year).padStart(4, "0")}-${String(month).padStart(2, "0")}-${String(day).padStart(2, "0")}`;
}

function daysIn(year: number, month: number): number {
  return new Date(Date.UTC(year, month, 0)).getUTCDate();
}

export function addDays(day: string, amount: number): string {
  return new Date(utcDay(day).getTime() + amount * DAY_MS)
    .toISOString()
    .slice(0, 10);
}

/** The same day `amount` months on, kept inside a shorter month. */
export function addMonths(day: string, amount: number): string {
  const [year, month, date] = day.split("-").map(Number);
  const index = year * 12 + (month - 1) + amount;
  const nextYear = Math.floor(index / 12);
  const nextMonth = index - nextYear * 12 + 1;
  return isoDay(
    nextYear,
    nextMonth,
    Math.min(date, daysIn(nextYear, nextMonth))
  );
}

/** 0 = Sunday. */
export function weekday(day: string): number {
  return utcDay(day).getUTCDay();
}

/** The next given weekday (0 = Sunday) after `today`, or today itself. */
function nextWeekday(today: string, target: number, includeToday: boolean) {
  const ahead = (target - weekday(today) + 7) % 7;
  return addDays(today, ahead === 0 && !includeToday ? 7 : ahead);
}

/** The last given weekday before `today`, or today itself. */
function lastWeekday(today: string, target: number, includeToday: boolean) {
  const back = (weekday(today) - target + 7) % 7;
  return addDays(today, -(back === 0 && !includeToday ? 7 : back));
}

/** Saturday of this week, or of next week once the weekend has started. */
export function weekendDate(today: string): string {
  return nextWeekday(today, 6, false);
}

/** Monday of next week. */
export function nextWeekDate(today: string): string {
  return nextWeekday(today, 1, false);
}

const WEEKDAYS: Record<string, number> = {
  sun: 0,
  sunday: 0,
  mon: 1,
  monday: 1,
  tue: 2,
  tues: 2,
  tuesday: 2,
  wed: 3,
  wednesday: 3,
  thu: 4,
  thur: 4,
  thurs: 4,
  thursday: 4,
  fri: 5,
  friday: 5,
  sat: 6,
  saturday: 6,
};

const MONTHS: Record<string, number> = {
  jan: 1,
  january: 1,
  feb: 2,
  february: 2,
  mar: 3,
  march: 3,
  apr: 4,
  april: 4,
  may: 5,
  jun: 6,
  june: 6,
  jul: 7,
  july: 7,
  aug: 8,
  august: 8,
  sep: 9,
  sept: 9,
  september: 9,
  oct: 10,
  october: 10,
  nov: 11,
  november: 11,
  dec: 12,
  december: 12,
};

type MonthDay = { year: number | null; month: number; day: number };

/**
 * "dec 20", "20 dec", "December 31st 2027", "on dec 20" or "2026-12-20".
 * The year is null when it isn't given.
 */
function readMonthDay(text: string): MonthDay | null {
  const value = text.replace(/^on\s+/, "").trim();
  const iso = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value);
  if (iso) {
    const [year, month, day] = [Number(iso[1]), Number(iso[2]), Number(iso[3])];
    return month >= 1 && month <= 12 && day >= 1 && day <= daysIn(year, month)
      ? { year, month, day }
      : null;
  }
  let month: number | null = null;
  let day: number | null = null;
  let year: number | null = null;
  for (const word of value.split(" ").filter(Boolean)) {
    if (word in MONTHS && month === null) {
      month = MONTHS[word];
    } else if (/^\d{4}$/.test(word) && year === null) {
      year = Number(word);
    } else if (/^\d{1,2}(st|nd|rd|th)?$/.test(word) && day === null) {
      day = Number(word.replace(/\D/g, ""));
    } else {
      return null;
    }
  }
  if (month === null || day === null) {
    return null;
  }
  if (day < 1 || day > daysIn(year ?? 2000, month)) {
    return null;
  }
  return { year, month, day };
}

/** "12/20", "12/20/27" or "12/20/2027", month first. */
function readSlashed(text: string): MonthDay | "invalid" | null {
  const slash = /^(\d{1,2})\/(\d{1,2})(?:\/(\d{2}|\d{4}))?$/.exec(text);
  if (!slash) {
    return null;
  }
  const month = Number(slash[1]);
  const day = Number(slash[2]);
  if (month < 1 || month > 12 || day < 1) {
    return "invalid";
  }
  if (!slash[3]) {
    return { year: null, month, day };
  }
  const year =
    slash[3].length === 2 ? 2000 + Number(slash[3]) : Number(slash[3]);
  return day <= daysIn(year, month) ? { year, month, day } : "invalid";
}

/** A month and day with no year: this year, or next year once it's past. */
function upcoming(today: string, month: number, day: number): string | null {
  const year = Number(today.slice(0, 4));
  for (const candidate of [year, year + 1]) {
    if (day > daysIn(candidate, month)) {
      continue;
    }
    const date = isoDay(candidate, month, day);
    if (date >= today) {
      return date;
    }
  }
  return null;
}

/**
 * A month and day with no year: this year, or last year when it hasn't come
 * yet. February 29 goes back to the last leap year.
 */
function mostRecent(today: string, month: number, day: number): string | null {
  const year = Number(today.slice(0, 4));
  for (let candidate = year; candidate >= year - 8; candidate -= 1) {
    if (day > daysIn(candidate, month)) {
      continue;
    }
    const date = isoDay(candidate, month, day);
    if (date <= today) {
      return date;
    }
  }
  return null;
}

function clean(input: string): string {
  return input.toLowerCase().replace(/[.,]/g, " ").replace(/\s+/g, " ").trim();
}

/**
 * Reads a typed date, looking forward: "today", "tom", "fri", "next week",
 * "in 3 days", "dec 20", "20 dec 2027", "12/20" or "2026-12-20". Returns
 * null for text it can't read and, unless `allowPast`, for days before
 * `today`.
 */
export function parseTypedDate(
  input: string,
  today: string,
  options: { allowPast?: boolean } = {}
): string | null {
  const text = clean(input);
  if (!text) {
    return null;
  }
  const date = readUpcoming(text, today);
  return date && (options.allowPast || date >= today) ? date : null;
}

function readUpcoming(text: string, today: string): string | null {
  if (text === "today" || text === "tod" || text === "on today") {
    return today;
  }
  if (
    text === "tomorrow" ||
    text === "tom" ||
    text === "tmr" ||
    text === "on tomorrow"
  ) {
    return addDays(today, 1);
  }
  if (text === "next week") {
    return nextWeekDate(today);
  }
  if (text === "weekend" || text === "this weekend") {
    return weekendDate(today);
  }
  if (text === "next weekend") {
    return addDays(weekendDate(today), weekday(today) === 6 ? 0 : 7);
  }
  if (text === "next month") {
    return addMonths(today, 1);
  }

  const relative =
    /^(?:in )?(\d{1,3}) ?(days?|d|weeks?|wks?|w|months?|mos?)$/.exec(text);
  if (relative) {
    const amount = Number(relative[1]);
    const unit = relative[2][0];
    if (unit === "d") {
      return addDays(today, amount);
    }
    if (unit === "w") {
      return addDays(today, amount * 7);
    }
    return addMonths(today, amount);
  }

  const named = /^(next |this )?([a-z]+)$/.exec(text);
  if (named && named[2] in WEEKDAYS) {
    const target = WEEKDAYS[named[2]];
    const soonest = nextWeekday(today, target, named[1] === undefined);
    // "next fri" is the Friday of next week, like Todoist.
    return named[1] === "next "
      ? addDays(nextWeekDate(today), (target + 6) % 7)
      : soonest;
  }

  const slashed = readSlashed(text);
  if (slashed === "invalid") {
    return null;
  }
  const spec = slashed ?? readMonthDay(text);
  if (spec) {
    return spec.year === null
      ? upcoming(today, spec.month, spec.day)
      : isoDay(spec.year, spec.month, spec.day);
  }
  return null;
}

/**
 * Reads a typed date, looking back: "today", "yesterday", "fri" or
 * "last fri", "3 days ago", "last week", "dec 3", "12/3" or "12/3/2025".
 * Without a year, a month and day is the most recent one. Returns null for
 * text it can't read; a date it can read is returned even when it is
 * ahead, such as "tomorrow" or "12/3/2030".
 */
export function parsePastDate(input: string, today: string): string | null {
  const text = clean(input);
  if (!text) {
    return null;
  }
  if (text === "today" || text === "tod" || text === "now") {
    return today;
  }
  if (["yesterday", "yest", "yday", "yda"].includes(text)) {
    return addDays(today, -1);
  }
  if (text === "tomorrow" || text === "tom" || text === "tmr") {
    return addDays(today, 1);
  }
  if (text === "last week" || text === "a week ago") {
    return addDays(today, -7);
  }
  if (text === "last month" || text === "a month ago") {
    return addMonths(today, -1);
  }
  if (text === "last year" || text === "a year ago") {
    return addMonths(today, -12);
  }

  const ago =
    /^(\d{1,3}) ?(days?|d|weeks?|wks?|w|months?|mos?|years?|yrs?|y) ago$/.exec(
      text
    );
  if (ago) {
    const amount = Number(ago[1]);
    const unit = ago[2][0];
    if (unit === "d") {
      return addDays(today, -amount);
    }
    if (unit === "w") {
      return addDays(today, -amount * 7);
    }
    return addMonths(today, unit === "y" ? -amount * 12 : -amount);
  }

  const named = /^(last |this |on )?([a-z]+)$/.exec(text);
  if (named && named[2] in WEEKDAYS) {
    // "fri" may be today; "last fri" is the Friday before today.
    return lastWeekday(today, WEEKDAYS[named[2]], named[1] !== "last ");
  }

  const slashed = readSlashed(text);
  if (slashed === "invalid") {
    return null;
  }
  const spec = slashed ?? readMonthDay(text);
  if (spec) {
    return spec.year === null
      ? mostRecent(today, spec.month, spec.day)
      : isoDay(spec.year, spec.month, spec.day);
  }
  return null;
}
