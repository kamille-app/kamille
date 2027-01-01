/**
 * Speed limits that hold on any machine, however busy. They compare two pieces
 * of work with each other instead of one with the clock.
 */

/** How much longer the large work may take. Quadratic work takes 16 times. */
const MOST = 5;
const STEPS = [2, 4, 8, 16];
/**
 * Another process, or code that is not compiled yet, can only make a reading
 * slower, so the fastest one counts. Either of the two can be the slow one, so
 * one round decides nothing: work can pass after `ENOUGH` of them, and fails
 * only after all.
 */
const ENOUGH = 5;
const ROUNDS = 12;
/** Milliseconds. Shorter work is repeated, for a clock with coarse steps. */
const SHORTEST = 1;
/** Milliseconds. Three rounds are enough for work that takes this long. */
const LONG = 1000;

/**
 * For a test that uses these. A good result takes a few seconds at most, but a
 * failure is measured more often, and a busy machine is many times slower.
 */
export const SPEED_TEST_TIMEOUT = 120_000;

/** Milliseconds from any start. Only the test of this file gives another. */
type Clock = () => number;
const realClock: Clock = () => performance.now();

/** Each call measures `work` once more and returns its milliseconds. */
function measured(work: () => void, now: Clock): () => number {
  let repeats = 1;
  return () => {
    for (;;) {
      const started = now();
      for (let done = 0; done < repeats; done += 1) work();
      const took = now() - started;
      if (took >= SHORTEST) return took / repeats;
      repeats *= 2;
    }
  };
}

/** Null if `large` takes at most `MOST` times as long as `small`, or how many. */
function timesAsLong(large: () => void, small: () => void, now: Clock) {
  const timeLarge = measured(large, now);
  const timeSmall = measured(small, now);
  let fastestLarge = Number.POSITIVE_INFINITY;
  let fastestSmall = Number.POSITIVE_INFINITY;
  for (let round = 1; round <= ROUNDS; round += 1) {
    fastestSmall = Math.min(fastestSmall, timeSmall());
    fastestLarge = Math.min(fastestLarge, timeLarge());
    if (fastestLarge > LONG ? round < 3 : round < ENOUGH) continue;
    if (fastestLarge <= fastestSmall * MOST) return null;
    if (fastestLarge > LONG) break;
  }
  return fastestLarge / fastestSmall;
}

/**
 * That the time of `read` grows with the length of its input and no faster.
 * `make(16)` has to be 16 times as long as `make(1)`. Reading it once is then
 * as much work as reading `make(1)` 16 times, unless reading starts again and
 * again on the way. The steps between find a pattern that would never finish.
 */
export function expectLinearTime<T>(
  name: string,
  make: (times: number) => T,
  read: (input: T) => unknown,
  now: Clock = realClock
): void {
  const short = make(1);
  for (const times of STEPS) {
    const long = make(times);
    const slower = timesAsLong(
      () => read(long),
      () => {
        for (let part = 0; part < times; part += 1) read(short);
      },
      now
    );
    if (slower !== null) {
      throw new Error(
        `${name}: an input ${times} times as long takes ${(slower * times).toFixed(0)} times as long`
      );
    }
  }
}

/** That `read` takes no longer for `long` than for `short`, whatever is in it. */
export function expectSameTime<T>(
  name: string,
  long: T,
  short: T,
  read: (input: T) => unknown,
  now: Clock = realClock
): void {
  const slower = timesAsLong(
    () => read(long),
    () => read(short),
    now
  );
  if (slower !== null) {
    throw new Error(`${name}: takes ${slower.toFixed(0)} times as long`);
  }
}
