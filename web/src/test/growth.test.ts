// @vitest-environment node
import { describe, expect, it } from "vitest";
import { expectLinearTime, expectSameTime } from "./growth";

/**
 * A clock that only moves when something is read, by the milliseconds `cost`
 * gives for that length. `nth` counts the readings of this length from 1. So
 * the times here are made up, and no machine can change them.
 */
function invented(cost: (length: number, nth: number) => number, step = 0) {
  let time = 0;
  const readings: number[] = [];
  const counts = new Map<number, number>();
  return {
    readings,
    read: (length: number) => {
      const nth = (counts.get(length) ?? 0) + 1;
      counts.set(length, nth);
      readings.push(length);
      time += cost(length, nth);
    },
    /** With `step`, it shows only whole steps, like a coarse clock. */
    now: () => (step ? Math.floor(time / step) * step : time),
  };
}

const linear = (cost: (length: number, nth: number) => number, step = 0) => {
  const { read, now, readings } = invented(cost, step);
  return {
    readings,
    run: () => expectLinearTime("text", (times) => times, read, now),
  };
};
const same = (cost: (length: number, nth: number) => number, step = 0) => {
  const { read, now } = invented(cost, step);
  return () => expectSameTime("text", 50, 1, read, now);
};

describe("work that should grow with its input", () => {
  it("passes when it does", () => {
    expect(linear((length) => length).run).not.toThrow();
    // With some work that is the same for any length.
    expect(linear((length) => 7 + length).run).not.toThrow();
  });

  it("fails when it grows with the square", () => {
    expect(linear((length) => length ** 2).run).toThrow(
      "text: an input 8 times as long takes 64 times as long"
    );
  });

  it("fails at a small size when it would never finish", () => {
    const { run, readings } = linear((length) => 2 ** (10 * length));
    expect(run).toThrow("text: an input 2 times as long takes 1024 times");
    expect(Math.max(...readings)).toBe(2);
    // The long one takes 17 minutes here, so it is not read 12 times.
    expect(readings.filter((length) => length === 2)).toHaveLength(3);
  });
});

describe("work that should take the same time", () => {
  it("passes when it does", () => {
    expect(same(() => 3)).not.toThrow();
  });

  it("fails when it reads it all", () => {
    expect(same((length) => length)).toThrow("text: takes 50 times as long");
  });
});

describe("readings that something else slowed down", () => {
  const slowed = (slow: boolean) => (slow ? 50 : 1);

  it("still fails when most readings of the short one are slow", () => {
    // One slow reading of the short one is what made this pass in CI.
    for (const until of [1, 4]) {
      const first = (length: number, nth: number) =>
        length === 1 && nth <= until;
      expect(
        same((length, nth) => length * slowed(first(length, nth)))
      ).toThrow("text: takes 50 times as long");
    }
  });

  it("still passes when all but one reading of the long one are slow", () => {
    expect(
      same((length, nth) => slowed(length > 1 && nth !== 9))
    ).not.toThrow();
    expect(
      linear((length, nth) => length * slowed(length > 1 && nth !== 9)).run
    ).not.toThrow();
  });
});

it("repeats work that is too short for the clock", () => {
  // A thousandth of what the clock can show, and nothing at all before.
  const short = 0.001;
  expect(linear((length) => length * short, 1).run).not.toThrow();
  expect(same(() => short, 1)).not.toThrow();
  expect(linear((length) => length ** 2 * short, 1).run).toThrow(
    /^text: an input (8|16) times as long/
  );
  expect(same((length) => length * short, 1)).toThrow(/^text: takes \d+ times/);
});

// The one test here that reads the real clock: 5 times is the limit, and this
// is 1000 times as much work.
it("measures real work when no clock is given", () => {
  const sum = (length: number) => {
    let total = 0;
    for (let at = 0; at < length; at += 1) total += Math.sqrt(at);
    return total;
  };
  expect(() => expectSameTime("sum", 2_000_000, 2_000, sum)).toThrow(/^sum:/);
});
