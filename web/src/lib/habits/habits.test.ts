import { describe, expect, it } from "vitest";
import {
  daysInARow,
  type DayRecord,
  doneInWeek,
  EVERY_DAY,
  type Habit,
  type HabitData,
  habitDay,
  longestInARow,
  todayCount,
  weekdaysText,
  weeksInARow,
} from "./habits";

const TODAY = "2026-05-16"; // a Saturday
const NONE: DayRecord = {
  sleepMin: null,
  workout: null,
  proteinG: null,
  steps: null,
  pages: null,
};
const habit = (rest: Partial<Habit> = {}): Habit => ({
  id: "h",
  name: "Stretch",
  source: "hand",
  amount: null,
  weekdays: EVERY_DAY,
  perWeek: 7,
  since: "2026-05-01",
  ...rest,
});
const data = (
  ticked: string[] = [],
  records: Record<string, Partial<DayRecord>> = {}
): HabitData => ({
  today: TODAY,
  ticks: { h: new Set(ticked) },
  records: new Map(
    Object.entries(records).map(([day, part]) => [day, { ...NONE, ...part }])
  ),
});
const state = (one: Habit, day: string, all: HabitData) =>
  habitDay(one, day, all).state;

describe("a day", () => {
  it("is never missed while it is today", () => {
    expect(state(habit(), TODAY, data())).toBe("open");
    expect(state(habit(), "2026-05-15", data())).toBe("missed");
    expect(state(habit(), "2026-05-17", data())).toBe("ahead");
  });

  it("does not count against a habit that is off or not begun", () => {
    const weekdays = habit({ weekdays: [0, 1, 2, 3, 4] });
    expect(state(weekdays, TODAY, data())).toBe("off");
    expect(state(habit(), "2026-04-30", data())).toBe("off");
    expect(state(weekdays, TODAY, data([TODAY]))).toBe("done");
  });

  it("ticks itself from what was recorded", () => {
    const sleep = habit({ source: "sleep", amount: 420 });
    const nights = data([], {
      "2026-05-14": { sleepMin: 420 },
      "2026-05-15": { sleepMin: 419 },
    });
    expect(habitDay(sleep, "2026-05-14", nights)).toMatchObject({
      state: "done",
      value: "7h",
    });
    expect(habitDay(sleep, "2026-05-15", nights)).toMatchObject({
      state: "missed",
      value: "6h 59m",
    });
  });

  it("shows how far today is, and takes a tick by hand as well", () => {
    const protein = habit({ source: "protein", amount: 110 });
    const eaten = { [TODAY]: { proteinG: 55 } };
    expect(habitDay(protein, TODAY, data([], eaten))).toMatchObject({
      state: "open",
      share: 0.5,
      value: "55 g",
    });
    expect(state(protein, TODAY, data([TODAY], eaten))).toBe("done");
  });

  it("does not take nothing recorded for zero", () => {
    const reading = habit({ source: "reading" });
    const pages = data([], { "2026-05-15": { pages: 0 } });
    expect(state(reading, "2026-05-15", pages)).toBe("missed");
    expect(habitDay(reading, "2026-05-14", pages).value).toBeNull();
  });
});

describe("in a row", () => {
  it("waits for today and passes over days that are off", () => {
    const weekdays = habit({ weekdays: [0, 1, 2, 3, 4] });
    const days = ["2026-05-08", "2026-05-11", "2026-05-12", "2026-05-13"];
    expect(daysInARow(weekdays, data(days))).toBe(0);
    expect(
      daysInARow(weekdays, data([...days, "2026-05-14", "2026-05-15"]))
    ).toBe(6);
    expect(daysInARow(habit(), data(["2026-05-14", "2026-05-15"]))).toBe(2);
  });

  it("knows the longest", () => {
    const days = ["2026-05-02", "2026-05-03", "2026-05-04", "2026-05-15"];
    expect(longestInARow(habit(), data(days))).toBe(3);
  });

  it("counts weeks with enough days, and this one once it has them", () => {
    const twice = habit({ perWeek: 2, since: "2026-04-27" });
    const before = ["2026-04-27", "2026-04-30", "2026-05-05", "2026-05-10"];
    expect(weeksInARow(twice, data(before))).toBe(2);
    expect(weeksInARow(twice, data([...before, "2026-05-11"]))).toBe(2);
    const enough = data([...before, "2026-05-11", TODAY]);
    expect(weeksInARow(twice, enough)).toBe(3);
    expect(doneInWeek(twice, TODAY, enough)).toBe(2);
  });
});

it("asks today only for what is planned today", () => {
  const list = [
    habit(),
    habit({ id: "other" }),
    habit({ id: "sunday", weekdays: [6] }),
  ];
  const { due, done } = todayCount(list, data([TODAY]));
  expect(due.map(({ id }) => id)).toEqual(["h", "other"]);
  expect(done).toBe(1);
});

it("names weekdays", () => {
  expect(weekdaysText(EVERY_DAY)).toBe("Every day");
  expect(weekdaysText([4, 3, 2, 1, 0])).toBe("Weekdays");
  expect(weekdaysText([6])).toBe("Sundays");
  expect(weekdaysText([4, 0])).toBe("Mon, Fri");
});
