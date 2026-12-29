import { describe, expect, it } from "vitest";
import { addCalendarDays } from "@/lib/training-week/assemble";
import { streakFrom } from "./days";

const TODAY = "2026-12-25";
/** `count` days in a row, the last of them `ago` days before today. */
const run = (count: number, ago: number) =>
  Array.from({ length: count }, (_, index) =>
    addCalendarDays(TODAY, index - ago - count + 1)
  );

describe("streakFrom", () => {
  it("is nothing for someone who has done nothing yet", () => {
    expect(streakFrom([], TODAY)).toEqual({
      today: TODAY,
      done: false,
      current: 0,
      longest: 0,
      total: 0,
      ended: null,
      days: [],
    });
  });

  it("goes up with the first thing done today", () => {
    expect(streakFrom(run(12, 1), TODAY)).toMatchObject({
      done: false,
      current: 12,
      ended: null,
    });
    expect(streakFrom(run(13, 0), TODAY)).toMatchObject({
      done: true,
      current: 13,
      longest: 13,
      ended: null,
    });
  });

  it("ends once a whole day went by", () => {
    expect(streakFrom([...run(3, 20), ...run(23, 2)], TODAY)).toMatchObject({
      done: false,
      current: 0,
      longest: 23,
      total: 26,
      ended: { length: 23, on: "2026-12-23" },
    });
  });

  it("starts again at one, and remembers the longest", () => {
    expect(streakFrom([...run(23, 2), TODAY], TODAY)).toMatchObject({
      done: true,
      current: 1,
      longest: 23,
      ended: null,
    });
  });

  it("goes on over the end of a month, a year and a leap day", () => {
    expect(streakFrom(["2027-12-31", "2028-01-01"], "2028-01-01").current).toBe(
      2
    );
    expect(
      streakFrom(["2028-02-28", "2028-02-29", "2028-03-01"], "2028-03-01")
        .current
    ).toBe(3);
  });

  it("holds for someone who flew west, whose last day is still to come", () => {
    expect(streakFrom(run(5, -1), TODAY)).toMatchObject({
      done: true,
      current: 5,
    });
  });

  it("counts everything, and sends the last year", () => {
    const streak = streakFrom(run(800, 0), TODAY);
    expect(streak).toMatchObject({ current: 800, longest: 800, total: 800 });
    expect(streak.days).toHaveLength(366);
    expect(streak.days.at(-1)).toBe(TODAY);
  });
});
