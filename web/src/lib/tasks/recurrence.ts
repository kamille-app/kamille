/**
 * Repeat rules for Kamille tasks, read from Todoist-style due strings such as
 * "every monday", "every 2 weeks", "every! 3 days" or "every last workday".
 *
 * Pure and safe to import from client code. Dates are "YYYY-MM-DD" calendar
 * days and times are "HH:MM" wall-clock times; no time zone math happens
 * here. The caller passes the user's own "today".
 *
 * Behaviour follows Todoist's help center:
 * - "every" schedules from the task's date, so finishing late doesn't shift
 *   the cycle; "every!" (and "after N days") schedules from the day it was
 *   completed.
 * - Completing moves the task to the first date in its schedule after its
 *   current date that is also after today, so a daily task due yesterday
 *   and completed today moves to tomorrow.
 * - "Nth weekday of the month" rules always move to a later month.
 */

export type RepeatUnit = "hour" | "day" | "workday" | "week" | "month" | "year";

export type RepeatSelector =
  | { kind: "weekday"; weekday: number }
  | { kind: "monthDay"; day: number }
  | { kind: "monthWorkday"; n: number }
  | { kind: "monthNthWeekday"; n: number; weekday: number }
  | { kind: "yearDate"; month: number; day: number }
  | { kind: "yearNthWeekday"; month: number; n: number; weekday: number };

export type RepeatDateSpec =
  | { kind: "date"; year: number | null; month: number; day: number }
  | { kind: "relative"; days: number };

export type RepeatRule = {
  /** "every!" or "after": counts from the completion day. */
  fromCompletion: boolean;
  interval: number;
  unit: RepeatUnit;
  /** Specific days. Empty means a plain interval from the task's date. */
  selectors: RepeatSelector[];
  /** A time written into the rule ("at 9am"), as HH:MM. */
  time: string | null;
  start: RepeatDateSpec | null;
  end:
    | { kind: "date"; spec: RepeatDateSpec }
    | { kind: "for"; amount: number; unit: "day" | "week" | "month" | "year" }
    | null;
};

/** What Kamille stores next to a recurring due date, resolved on save. */
export type RepeatState = {
  /** Last day an occurrence may fall on, or null for no end. */
  until: string | null;
  /** Day of month that month and year intervals keep (31 stays 31). */
  anchorDay: number | null;
};

export type ParseResult =
  | { recurring: false }
  | { recurring: true; rule: RepeatRule }
  | { recurring: true; rule: null; error: string };

// ---------------------------------------------------------------------------
// Calendar helpers on day numbers (days since 1970-01-01)
// ---------------------------------------------------------------------------

const MS_PER_DAY = 86_400_000;

export function toDayNumber(day: string): number {
  const [year, month, date] = day.split("-").map(Number);
  return Math.round(Date.UTC(year, month - 1, date) / MS_PER_DAY);
}

export function fromDayNumber(value: number): string {
  return new Date(value * MS_PER_DAY).toISOString().slice(0, 10);
}

function makeDay(year: number, month: number, day: number): number {
  return Math.round(Date.UTC(year, month - 1, day) / MS_PER_DAY);
}

function parts(value: number): { year: number; month: number; day: number } {
  const date = new Date(value * MS_PER_DAY);
  return {
    year: date.getUTCFullYear(),
    month: date.getUTCMonth() + 1,
    day: date.getUTCDate(),
  };
}

/** 0 = Sunday ... 6 = Saturday. */
function weekdayOf(value: number): number {
  return (((value + 4) % 7) + 7) % 7;
}

function isWorkday(value: number): boolean {
  const weekday = weekdayOf(value);
  return weekday !== 0 && weekday !== 6;
}

/** Monday of the week holding `value`. */
function weekStart(value: number): number {
  return value - ((weekdayOf(value) + 6) % 7);
}

function daysInMonth(year: number, month: number): number {
  return new Date(Date.UTC(year, month, 0)).getUTCDate();
}

function addMonthsKeepingDay(
  value: number,
  months: number,
  anchorDay: number
): number {
  const { year, month } = parts(value);
  const total = year * 12 + (month - 1) + months;
  const nextYear = Math.floor(total / 12);
  const nextMonth = (total % 12) + 1;
  return makeDay(
    nextYear,
    nextMonth,
    Math.min(anchorDay, daysInMonth(nextYear, nextMonth))
  );
}

function addWorkdays(value: number, count: number): number {
  let current = value;
  let left = count;
  while (left > 0) {
    current += 1;
    if (isWorkday(current)) {
      left -= 1;
    }
  }
  return current;
}

function nthWeekdayOfMonth(
  year: number,
  month: number,
  n: number,
  weekday: number
): number | null {
  const last = daysInMonth(year, month);
  if (n === -1) {
    for (let day = last; day > last - 7; day--) {
      const value = makeDay(year, month, day);
      if (weekdayOf(value) === weekday) {
        return value;
      }
    }
    return null;
  }
  const first = makeDay(year, month, 1);
  const offset = (weekday - weekdayOf(first) + 7) % 7;
  const day = 1 + offset + (n - 1) * 7;
  return day <= last ? makeDay(year, month, day) : null;
}

function nthWorkdayOfMonth(
  year: number,
  month: number,
  n: number
): number | null {
  const last = daysInMonth(year, month);
  if (n === -1) {
    for (let day = last; day >= 1; day--) {
      const value = makeDay(year, month, day);
      if (isWorkday(value)) {
        return value;
      }
    }
    return null;
  }
  let seen = 0;
  for (let day = 1; day <= last; day++) {
    const value = makeDay(year, month, day);
    if (isWorkday(value)) {
      seen += 1;
      if (seen === n) {
        return value;
      }
    }
  }
  return null;
}

// ---------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------

const WEEKDAYS: Record<string, number> = {
  sun: 0,
  sunday: 0,
  mon: 1,
  monday: 1,
  tue: 2,
  tues: 2,
  tuesday: 2,
  wed: 3,
  weds: 3,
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

const ORDINAL_WORDS: Record<string, number> = {
  first: 1,
  second: 2,
  third: 3,
  fourth: 4,
  fifth: 5,
  last: -1,
};

const UNIT_WORDS: Record<string, { unit: RepeatUnit; multiplier: number }> = {
  hour: { unit: "hour", multiplier: 1 },
  hours: { unit: "hour", multiplier: 1 },
  hr: { unit: "hour", multiplier: 1 },
  hrs: { unit: "hour", multiplier: 1 },
  day: { unit: "day", multiplier: 1 },
  days: { unit: "day", multiplier: 1 },
  workday: { unit: "workday", multiplier: 1 },
  workdays: { unit: "workday", multiplier: 1 },
  weekday: { unit: "workday", multiplier: 1 },
  weekdays: { unit: "workday", multiplier: 1 },
  "business day": { unit: "workday", multiplier: 1 },
  "business days": { unit: "workday", multiplier: 1 },
  week: { unit: "week", multiplier: 1 },
  weeks: { unit: "week", multiplier: 1 },
  wk: { unit: "week", multiplier: 1 },
  wks: { unit: "week", multiplier: 1 },
  month: { unit: "month", multiplier: 1 },
  months: { unit: "month", multiplier: 1 },
  quarter: { unit: "month", multiplier: 3 },
  quarters: { unit: "month", multiplier: 3 },
  year: { unit: "year", multiplier: 1 },
  years: { unit: "year", multiplier: 1 },
  yr: { unit: "year", multiplier: 1 },
  yrs: { unit: "year", multiplier: 1 },
};

const SHORTHANDS: Record<string, { unit: RepeatUnit; interval: number }> = {
  hourly: { unit: "hour", interval: 1 },
  daily: { unit: "day", interval: 1 },
  weekly: { unit: "week", interval: 1 },
  biweekly: { unit: "week", interval: 2 },
  fortnightly: { unit: "week", interval: 2 },
  monthly: { unit: "month", interval: 1 },
  quarterly: { unit: "month", interval: 3 },
  yearly: { unit: "year", interval: 1 },
  annually: { unit: "year", interval: 1 },
};

const RECURRING_START =
  /^(every!?(\s|$)|every!\S|ev!?\s|everyday\b|after\s+\d|(hourly|daily|weekly|biweekly|fortnightly|monthly|quarterly|yearly|annually)\b)/;

function normalize(text: string): string {
  return text.toLowerCase().replace(/\s+/g, " ").replace(/[.]$/, "").trim();
}

/** True when the due string asks for a repeat (whether or not Kamille can read it). */
export function looksRecurring(text: string | null | undefined): boolean {
  return text ? RECURRING_START.test(normalize(text)) : false;
}

function parseOrdinal(word: string): number | null {
  if (word in ORDINAL_WORDS) {
    return ORDINAL_WORDS[word];
  }
  const match = /^(\d{1,2})(st|nd|rd|th)?$/.exec(word);
  return match ? Number(match[1]) : null;
}

function parseTime(text: string): { time: string | null; rest: string } {
  const named = /\b(?:at\s+)?(noon|midday|midnight)\b/.exec(text);
  if (named) {
    return {
      time: named[1] === "midnight" ? "00:00" : "12:00",
      rest: text.replace(named[0], " "),
    };
  }
  const twelve = /\b(?:at\s+)?(\d{1,2})(?::(\d{2}))?\s*(am|pm)\b/.exec(text);
  if (twelve) {
    let hours = Number(twelve[1]);
    const minutes = Number(twelve[2] ?? "0");
    if (hours < 1 || hours > 12 || minutes > 59) {
      return { time: null, rest: text };
    }
    if (twelve[3] === "pm" && hours !== 12) {
      hours += 12;
    }
    if (twelve[3] === "am" && hours === 12) {
      hours = 0;
    }
    return {
      time: `${String(hours).padStart(2, "0")}:${String(minutes).padStart(2, "0")}`,
      rest: text.replace(twelve[0], " "),
    };
  }
  const clock = /\b(?:at\s+)?([01]?\d|2[0-3]):([0-5]\d)\b/.exec(text);
  if (clock) {
    return {
      time: `${clock[1].padStart(2, "0")}:${clock[2]}`,
      rest: text.replace(clock[0], " "),
    };
  }
  return { time: null, rest: text };
}

export function parseDateSpec(text: string): RepeatDateSpec | null {
  const value = text.replace(/^on\s+/, "").trim();
  if (value === "today") {
    return { kind: "relative", days: 0 };
  }
  if (value === "tomorrow") {
    return { kind: "relative", days: 1 };
  }
  const iso = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value);
  if (iso) {
    const [year, month, day] = [Number(iso[1]), Number(iso[2]), Number(iso[3])];
    return validDate(year, month, day)
      ? { kind: "date", year, month, day }
      : null;
  }
  const words = value.replace(/,/g, " ").split(" ").filter(Boolean);
  let month: number | null = null;
  let day: number | null = null;
  let year: number | null = null;
  for (const word of words) {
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
  if (!validDate(year ?? 2000, month, day)) {
    return null;
  }
  return { kind: "date", year, month, day };
}

function validDate(year: number, month: number, day: number): boolean {
  return (
    month >= 1 && month <= 12 && day >= 1 && day <= daysInMonth(year, month)
  );
}

function parseSelector(item: string): RepeatSelector | null {
  const words = item.split(" ").filter(Boolean);
  if (words.length === 0) {
    return null;
  }
  // "mon", "friday"
  if (words.length === 1 && words[0] in WEEKDAYS) {
    return { kind: "weekday", weekday: WEEKDAYS[words[0]] };
  }
  // "last day"
  if (words.length === 2 && words[0] === "last" && words[1] === "day") {
    return { kind: "monthDay", day: -1 };
  }
  // "15", "15th", "first"
  if (words.length === 1) {
    const day = parseOrdinal(words[0]);
    if (day !== null && day >= 1 && day <= 31) {
      return { kind: "monthDay", day };
    }
  }
  // "first workday", "15th workday", "last workday"
  if (
    words.length === 2 &&
    (words[1] === "workday" || words[1] === "weekday")
  ) {
    const n = parseOrdinal(words[0]);
    if (n !== null && (n === -1 || (n >= 1 && n <= 23))) {
      return { kind: "monthWorkday", n };
    }
  }
  // "2nd monday", "last fri", optionally with a month: "1st wed jan"
  if ((words.length === 2 || words.length === 3) && words[1] in WEEKDAYS) {
    const n = parseOrdinal(words[0]);
    if (n !== null && (n === -1 || (n >= 1 && n <= 5))) {
      const weekday = WEEKDAYS[words[1]];
      if (words.length === 2) {
        return { kind: "monthNthWeekday", n, weekday };
      }
      if (words[2] in MONTHS) {
        return {
          kind: "yearNthWeekday",
          month: MONTHS[words[2]],
          n,
          weekday,
        };
      }
    }
    return null;
  }
  // "jan 14", "14 jan", "january 14th"
  const spec = parseDateSpec(item);
  if (spec?.kind === "date" && spec.year === null) {
    return { kind: "yearDate", month: spec.month, day: spec.day };
  }
  return null;
}

function selectorUnit(selector: RepeatSelector): RepeatUnit {
  switch (selector.kind) {
    case "weekday":
      return "week";
    case "monthDay":
    case "monthWorkday":
    case "monthNthWeekday":
      return "month";
    default:
      return "year";
  }
}

const SEGMENT = /\b(starting on|starting|from|until|ending on|ending|for)\b/;

/** Reads a Todoist-style due string. */
export function parseRepeat(input: string | null | undefined): ParseResult {
  if (!input || !looksRecurring(input)) {
    return { recurring: false };
  }
  const fail = (): ParseResult => ({
    recurring: true,
    rule: null,
    error: `Kamille can't read the repeat rule "${input.trim()}" yet`,
  });

  let text = normalize(input)
    .replace(/^ev(!?)\s/, "every$1 ")
    .replace(/^everyday\b/, "every day")
    .replace(/^every!(?=\S)/, "every! ");

  const { time, rest } = parseTime(text);
  text = normalize(rest);

  // Split "core starting X until Y for Z" into its parts.
  let core = text;
  let start: RepeatRule["start"] = null;
  let end: RepeatRule["end"] = null;
  const pieces = text.split(SEGMENT);
  if (pieces.length > 1) {
    core = pieces[0].trim();
    for (let i = 1; i < pieces.length; i += 2) {
      const keyword = pieces[i];
      const value = (pieces[i + 1] ?? "").trim();
      if (value === "") {
        // "starting at 9pm": the time was already read.
        continue;
      }
      if (keyword === "for") {
        const match = /^(\d+) (\w+)$/.exec(value);
        const unit = match ? UNIT_WORDS[match[2]] : undefined;
        if (
          !match ||
          !unit ||
          unit.unit === "hour" ||
          unit.unit === "workday"
        ) {
          return fail();
        }
        end = {
          kind: "for",
          amount: Number(match[1]) * unit.multiplier,
          unit: unit.unit as "day" | "week" | "month" | "year",
        };
      } else {
        const spec = parseDateSpec(value);
        if (!spec) {
          return fail();
        }
        if (keyword.startsWith("until") || keyword.startsWith("ending")) {
          end = { kind: "date", spec };
        } else {
          start = spec;
        }
      }
    }
  }

  let fromCompletion = false;
  let body: string;
  const shorthand = SHORTHANDS[core];
  if (shorthand) {
    return {
      recurring: true,
      rule: {
        fromCompletion,
        interval: shorthand.interval,
        unit: shorthand.unit,
        selectors: [],
        time,
        start,
        end,
      },
    };
  }
  if (core.startsWith("after ")) {
    fromCompletion = true;
    body = core.slice(6).trim();
    if (!/^\d+ /.test(body)) {
      return fail();
    }
  } else if (core.startsWith("every! ")) {
    fromCompletion = true;
    body = core.slice(7).trim();
  } else if (core.startsWith("every ")) {
    body = core.slice(6).trim();
  } else {
    return fail();
  }

  let interval = 1;
  if (body.startsWith("other ")) {
    interval = 2;
    body = body.slice(6).trim();
  } else {
    const count = /^(\d+) (.+)$/.exec(body);
    if (count && UNIT_WORDS[count[2]]) {
      interval = Number(count[1]);
      body = count[2];
    } else if (count) {
      // "every 2 weeks on mon, fri"
      const weeksOn = /^(weeks?|wks?) on (.+)$/.exec(count[2]);
      if (weeksOn) {
        interval = Number(count[1]);
        body = weeksOn[2];
        return selectorRule(body, "week");
      }
    }
  }
  if (interval < 1 || interval > 1000) {
    return fail();
  }

  const unitWord = UNIT_WORDS[body];
  if (unitWord) {
    return {
      recurring: true,
      rule: {
        fromCompletion,
        interval: interval * unitWord.multiplier,
        unit: unitWord.unit,
        selectors: [],
        time,
        start,
        end,
      },
    };
  }

  return selectorRule(body, null);

  function selectorRule(list: string, forced: RepeatUnit | null): ParseResult {
    const items = list
      .split(/,| and /)
      .map((item) => item.trim())
      .filter(Boolean);
    const selectors: RepeatSelector[] = [];
    for (const item of items) {
      const selector = parseSelector(item);
      if (!selector) {
        return fail();
      }
      selectors.push(selector);
    }
    if (selectors.length === 0) {
      return fail();
    }
    const unit = selectorUnit(selectors[0]);
    if (
      selectors.some((selector) => selectorUnit(selector) !== unit) ||
      (forced && forced !== unit)
    ) {
      return fail();
    }
    return {
      recurring: true,
      rule: {
        // Specific days don't count from the completion day.
        fromCompletion: false,
        interval,
        unit,
        selectors,
        time,
        start,
        end,
      },
    };
  }
}

// ---------------------------------------------------------------------------
// Scheduling
// ---------------------------------------------------------------------------

/** Dates the selectors give inside one week, month or year, sorted. */
function matchesInPeriod(rule: RepeatRule, periodStart: number): number[] {
  const found = new Set<number>();
  const { year, month } = parts(periodStart);
  for (const selector of rule.selectors) {
    switch (selector.kind) {
      case "weekday":
        found.add(periodStart + ((selector.weekday + 6) % 7));
        break;
      case "monthDay": {
        const last = daysInMonth(year, month);
        const day = selector.day === -1 ? last : Math.min(selector.day, last);
        found.add(makeDay(year, month, day));
        break;
      }
      case "monthWorkday": {
        const value = nthWorkdayOfMonth(year, month, selector.n);
        if (value !== null) {
          found.add(value);
        }
        break;
      }
      case "monthNthWeekday": {
        const value = nthWeekdayOfMonth(
          year,
          month,
          selector.n,
          selector.weekday
        );
        if (value !== null) {
          found.add(value);
        }
        break;
      }
      case "yearDate": {
        if (selector.month === 2 && selector.day === 29) {
          if (daysInMonth(year, 2) === 29) {
            found.add(makeDay(year, 2, 29));
          }
        } else {
          found.add(makeDay(year, selector.month, selector.day));
        }
        break;
      }
      case "yearNthWeekday": {
        const value = nthWeekdayOfMonth(
          year,
          selector.month,
          selector.n,
          selector.weekday
        );
        if (value !== null) {
          found.add(value);
        }
        break;
      }
    }
  }
  return [...found].sort((a, b) => a - b);
}

function periodStartOf(unit: RepeatUnit, value: number): number {
  const { year, month } = parts(value);
  if (unit === "week") {
    return weekStart(value);
  }
  if (unit === "month") {
    return makeDay(year, month, 1);
  }
  return makeDay(year, 1, 1);
}

function shiftPeriod(unit: RepeatUnit, start: number, count: number): number {
  if (unit === "week") {
    return start + 7 * count;
  }
  if (unit === "month") {
    return addMonthsKeepingDay(start, count, 1);
  }
  const { year } = parts(start);
  return makeDay(year + count, 1, 1);
}

/** First selector date after `after` (strictly), honouring the interval. */
function nextSelectorDate(rule: RepeatRule, after: number): number {
  const onlyNthWeekday = rule.selectors.every(
    (selector) => selector.kind === "monthNthWeekday"
  );
  const current = periodStartOf(rule.unit, after);
  if (!(rule.unit === "month" && onlyNthWeekday)) {
    const sameMonth = matchesInPeriod(rule, current).find(
      (value) => value > after
    );
    if (sameMonth !== undefined) {
      return sameMonth;
    }
  }
  let period = shiftPeriod(rule.unit, current, rule.interval);
  for (let guard = 0; guard < 400; guard++) {
    const first = matchesInPeriod(rule, period).find((value) => value > after);
    if (first !== undefined) {
      return first;
    }
    period = shiftPeriod(rule.unit, period, rule.interval);
  }
  throw new Error("No later date matches this repeat rule");
}

function firstSelectorDate(rule: RepeatRule, onOrAfter: number): number {
  let period = periodStartOf(rule.unit, onOrAfter);
  for (let guard = 0; guard < 400; guard++) {
    const first = matchesInPeriod(rule, period).find(
      (value) => value >= onOrAfter
    );
    if (first !== undefined) {
      return first;
    }
    period = shiftPeriod(rule.unit, period, 1);
  }
  throw new Error("No date matches this repeat rule");
}

export type Occurrence = { date: string; time: string | null };

function minutesOf(time: string): number {
  const [hours, minutes] = time.split(":").map(Number);
  return hours * 60 + minutes;
}

function timeOf(minutes: number): string {
  return `${String(Math.floor(minutes / 60)).padStart(2, "0")}:${String(minutes % 60).padStart(2, "0")}`;
}

function resolveSpec(spec: RepeatDateSpec, reference: number): number {
  if (spec.kind === "relative") {
    return reference + spec.days;
  }
  if (spec.year !== null) {
    return makeDay(spec.year, spec.month, spec.day);
  }
  const { year } = parts(reference);
  const thisYear = makeDay(year, spec.month, spec.day);
  return thisYear >= reference
    ? thisYear
    : makeDay(year + 1, spec.month, spec.day);
}

/**
 * First occurrence for a rule set on `today`, used when a due string comes
 * without a date. Honours "starting".
 */
export function firstOccurrence(rule: RepeatRule, today: string): Occurrence {
  const base = toDayNumber(today);
  const from = rule.start ? resolveSpec(rule.start, base) : base;
  let date: number;
  if (rule.selectors.length > 0) {
    date = firstSelectorDate(rule, from);
  } else if (rule.unit === "workday" && !isWorkday(from)) {
    date = addWorkdays(from, 1);
  } else {
    date = from;
  }
  return { date: fromDayNumber(date), time: rule.time };
}

/** Resolves the parts of a rule that depend on when it was set. */
export function repeatState(rule: RepeatRule, firstDate: string): RepeatState {
  const first = toDayNumber(firstDate);
  let until: number | null = null;
  if (rule.end?.kind === "date") {
    until = resolveSpec(rule.end.spec, first);
  } else if (rule.end?.kind === "for") {
    const { amount, unit } = rule.end;
    const { day } = parts(first);
    const after =
      unit === "day"
        ? first + amount
        : unit === "week"
          ? first + amount * 7
          : addMonthsKeepingDay(
              first,
              unit === "month" ? amount : amount * 12,
              day
            );
    until = after - 1;
  }
  const keepsDay =
    rule.selectors.length === 0 &&
    (rule.unit === "month" || rule.unit === "year");
  return {
    until: until === null ? null : fromDayNumber(until),
    anchorDay: keepsDay ? parts(first).day : null,
  };
}

function stepPlain(
  rule: RepeatRule,
  value: number,
  minutes: number | null,
  anchorDay: number
): { day: number; minutes: number | null } {
  switch (rule.unit) {
    case "hour": {
      const total = (minutes ?? 0) + rule.interval * 60;
      return {
        day: value + Math.floor(total / 1440),
        minutes: total % 1440,
      };
    }
    case "day":
      return { day: value + rule.interval, minutes };
    case "workday":
      return { day: addWorkdays(value, rule.interval), minutes };
    case "week":
      return { day: value + rule.interval * 7, minutes };
    case "month":
      return {
        day: addMonthsKeepingDay(value, rule.interval, anchorDay),
        minutes,
      };
    case "year":
      return {
        day: addMonthsKeepingDay(value, rule.interval * 12, anchorDay),
        minutes,
      };
  }
}

export type NextDueInput = {
  rule: RepeatRule;
  state: RepeatState | null;
  /** The occurrence being completed. */
  due: Occurrence;
  /** The user's local date when they complete it. */
  today: string;
  /** The user's local time, HH:MM, for hourly rules. */
  now?: string | null;
};

/**
 * Where a recurring task moves when completed, or null when the rule has
 * ended and the task should close for good.
 */
export function nextOccurrence(input: NextDueInput): Occurrence | null {
  const { rule, due } = input;
  const today = toDayNumber(input.today);
  const nowMinutes = input.now ? minutesOf(input.now) : null;
  const anchorDay = input.state?.anchorDay ?? parts(toDayNumber(due.date)).day;
  let day = toDayNumber(due.date);
  let minutes = due.time ? minutesOf(due.time) : null;

  const isPast = (candidateDay: number, candidateMinutes: number | null) => {
    if (rule.unit !== "hour") {
      return candidateDay <= today;
    }
    if (candidateDay !== today) {
      return candidateDay < today;
    }
    return (
      nowMinutes === null ||
      candidateMinutes === null ||
      candidateMinutes <= nowMinutes
    );
  };

  if (rule.selectors.length === 0 && rule.fromCompletion) {
    // every!: count from the completion day (or time, for hours).
    const baseMinutes =
      rule.unit === "hour" ? (nowMinutes ?? minutes ?? 0) : minutes;
    const step = stepPlain(
      rule,
      today,
      baseMinutes,
      rule.unit === "month" || rule.unit === "year"
        ? parts(today).day
        : anchorDay
    );
    day = step.day;
    minutes = step.minutes;
  } else {
    for (let guard = 0; guard < 20_000; guard++) {
      if (rule.selectors.length > 0) {
        day = nextSelectorDate(rule, day);
      } else {
        const step = stepPlain(rule, day, minutes, anchorDay);
        day = step.day;
        minutes = step.minutes;
      }
      if (!isPast(day, minutes)) {
        break;
      }
    }
  }

  const until = input.state?.until ? toDayNumber(input.state.until) : null;
  if (until !== null && day > until) {
    return null;
  }
  return {
    date: fromDayNumber(day),
    time: minutes === null ? null : timeOf(minutes),
  };
}

/** The user's calendar day in a time zone (UTC when none is given). */
export function todayIn(timeZone: string | null, at = new Date()): string {
  try {
    return new Intl.DateTimeFormat("en-CA", {
      timeZone: timeZone ?? "UTC",
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
    }).format(at);
  } catch {
    return at.toISOString().slice(0, 10);
  }
}

/** The user's wall-clock time, HH:MM, in a time zone (UTC when none). */
export function clockIn(timeZone: string | null, at = new Date()): string {
  try {
    return new Intl.DateTimeFormat("en-GB", {
      timeZone: timeZone ?? "UTC",
      hour: "2-digit",
      minute: "2-digit",
      hourCycle: "h23",
    }).format(at);
  } catch {
    return at.toISOString().slice(11, 16);
  }
}
