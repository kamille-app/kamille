/**
 * Habits, worked out from what is stored: the days someone ticked, and what
 * Kamille recorded anyway. Whether a day counts is never stored, so a late
 * sync or an edited meal changes it by itself, as with the weekly goals.
 * Free of React and the network so tests can cover it.
 */
import {
  addCalendarDays,
  mondayOnOrBefore,
} from "@/lib/training-week/assemble";

/** Where a day's answer comes from. `hand`: the person ticks it. */
export const HABIT_SOURCES = [
  "sleep",
  "workout",
  "protein",
  "steps",
  "reading",
  "hand",
] as const;
export type HabitSource = (typeof HABIT_SOURCES)[number];

export type Habit = {
  id: string;
  name: string;
  source: HabitSource;
  /** What a recorded day needs: minutes asleep, grams, steps. */
  amount: number | null;
  /** Take A: the weekdays it is for, 0 for Monday. */
  weekdays: readonly number[];
  /** Take B: how many days a week are enough. */
  perWeek: number;
  /** The first day it can count. */
  since: string;
};

/** What Kamille already knows about one day. */
export type DayRecord = {
  sleepMin: number | null;
  workout: string | null;
  proteinG: number | null;
  steps: number | null;
  pages: number | null;
};

export type HabitData = {
  today: string;
  /** The days ticked by hand, by habit. */
  ticks: Readonly<Record<string, ReadonlySet<string>>>;
  records: ReadonlyMap<string, DayRecord>;
};

/**
 * - `done`: it counts.
 * - `open`: today, and not there yet. Today is never missed.
 * - `missed`: a past day without it.
 * - `off`: not a day for this habit, or before it began.
 * - `ahead`: still to come.
 */
export type HabitDayState = "done" | "open" | "missed" | "off" | "ahead";

export type HabitDay = {
  day: string;
  state: HabitDayState;
  /** What was recorded, in words: "7h 52m". Null for a tick. */
  value: string | null;
  /** How far a day with an amount is, from 0 to 1. */
  share: number;
};

export const EVERY_DAY = [0, 1, 2, 3, 4, 5, 6] as const;

/** 0 for a Monday. */
export function weekdayIndex(day: string): number {
  const monday = mondayOnOrBefore(day);
  return EVERY_DAY.find((index) => addCalendarDays(monday, index) === day) ?? 0;
}

/** The seven days, Monday first, of the week `day` is in. */
export const weekOf = (day: string): string[] =>
  EVERY_DAY.map((index) => addCalendarDays(mondayOnOrBefore(day), index));

export function sleepText(minutes: number): string {
  const rest = minutes % 60;
  return `${Math.floor(minutes / 60)}h${rest ? ` ${rest}m` : ""}`;
}

const number = (value: number) => value.toLocaleString("en-US");

/** An amount with its unit: "7h", "110 g", "8,000 steps". */
export function amountText(source: HabitSource, amount: number): string {
  if (source === "sleep") {
    return sleepText(amount);
  }
  return source === "steps" ? `${number(amount)} steps` : `${number(amount)} g`;
}

/** The amount in a habit's name: "7 hours" where 7h would look odd. */
export const nameAmount = (source: HabitSource, amount: number): string =>
  source === "sleep" && amount % 60 === 0
    ? `${amount / 60} hours`
    : amountText(source, amount);

type Recorded = { done: boolean; value: string | null; share: number };

const NOTHING: Recorded = { done: false, value: null, share: 0 };

function reached(
  amount: number | null,
  recorded: number | null,
  text: (value: number) => string
): Recorded {
  if (recorded === null) {
    return NOTHING;
  }
  const needed = amount ?? 1;
  return {
    done: recorded >= needed,
    value: text(recorded),
    share: Math.min(recorded / needed, 1),
  };
}

function recorded(habit: Habit, record: DayRecord | undefined): Recorded {
  if (!record) {
    return NOTHING;
  }
  switch (habit.source) {
    case "sleep":
      return reached(habit.amount, record.sleepMin, sleepText);
    case "protein":
      return reached(habit.amount, record.proteinG, (g) => `${number(g)} g`);
    case "steps":
      return reached(habit.amount, record.steps, number);
    case "reading":
      return reached(1, record.pages, (pages) => `${number(pages)} p.`);
    case "workout":
      return record.workout
        ? { done: true, value: record.workout, share: 1 }
        : NOTHING;
    case "hand":
      return NOTHING;
  }
}

/** One day of one habit. A tick counts for a recorded habit as well. */
export function habitDay(
  habit: Habit,
  day: string,
  { today, ticks, records }: HabitData
): HabitDay {
  if (day > today) {
    return { day, state: "ahead", value: null, share: 0 };
  }
  const found = recorded(habit, records.get(day));
  const done = found.done || (ticks[habit.id]?.has(day) ?? false);
  const { value } = found;
  if (done) {
    return { day, state: "done", value, share: 1 };
  }
  const due = day >= habit.since && habit.weekdays.includes(weekdayIndex(day));
  const state = !due ? "off" : day === today ? "open" : "missed";
  return { day, state, value, share: found.share };
}

/** Days in a row. A day that is off is passed over, and so is today. */
export function daysInARow(habit: Habit, data: HabitData): number {
  let length = 0;
  for (
    let day = data.today;
    day >= habit.since;
    day = addCalendarDays(day, -1)
  ) {
    const { state } = habitDay(habit, day, data);
    if (state === "done") {
      length += 1;
    } else if (state === "missed") {
      break;
    }
  }
  return length;
}

export function longestInARow(habit: Habit, data: HabitData): number {
  let longest = 0;
  let length = 0;
  for (
    let day = habit.since;
    day <= data.today;
    day = addCalendarDays(day, 1)
  ) {
    const { state } = habitDay(habit, day, data);
    length = state === "done" ? length + 1 : state === "missed" ? 0 : length;
    longest = Math.max(longest, length);
  }
  return longest;
}

/** How many days of the week `day` is in are done. */
export const doneInWeek = (habit: Habit, day: string, data: HabitData) =>
  weekOf(day).filter((each) => habitDay(habit, each, data).state === "done")
    .length;

/** Weeks in a row with enough days, this one included once it has them. */
export function weeksInARow(habit: Habit, data: HabitData): number {
  const now = mondayOnOrBefore(data.today);
  let length = 0;
  for (let week = now; week >= mondayOnOrBefore(habit.since);) {
    if (doneInWeek(habit, week, data) >= habit.perWeek) {
      length += 1;
    } else if (week !== now) {
      break;
    }
    week = addCalendarDays(week, -7);
  }
  return length;
}

/** The habits today asks for, and how many of them are done. */
export function todayCount(habits: readonly Habit[], data: HabitData) {
  const due = habits.filter(
    (habit) => habitDay(habit, data.today, data).state !== "off"
  );
  const done = due.filter(
    (habit) => habitDay(habit, data.today, data).state === "done"
  );
  return { due, done: done.length };
}

const WEEKDAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] as const;
export const WEEKDAY_NAMES = [
  "Monday",
  "Tuesday",
  "Wednesday",
  "Thursday",
  "Friday",
  "Saturday",
  "Sunday",
] as const;

/** "Every day", "Weekdays", "Sundays" or "Mon, Wed, Fri" */
export function weekdaysText(weekdays: readonly number[]): string {
  const days = [...weekdays].sort((a, b) => a - b);
  if (days.length === 7) {
    return "Every day";
  }
  if (days.join() === "0,1,2,3,4") {
    return "Weekdays";
  }
  if (days.length === 1) {
    return `${WEEKDAY_NAMES[days[0]!]}s`;
  }
  return days.map((day) => WEEKDAYS[day]).join(", ");
}

/** "Every day" or "5 days a week" */
export const perWeekText = (perWeek: number): string =>
  perWeek === 7
    ? "Every day"
    : `${perWeek} ${perWeek === 1 ? "day" : "days"} a week`;

export const countText = (
  count: number,
  unit: "day" | "time" | "week"
): string => `${number(count)} ${unit}${count === 1 ? "" : "s"}`;
