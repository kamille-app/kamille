/**
 * Speed limits that hold on any machine, however busy. They compare two pieces
 * of work with each other instead of one with the clock.
 */

/** How much longer the large work may take. Quadratic work takes 16 times. */
const MOST = 5;
const STEPS = [2, 4, 8, 16];
/** Another process can only make a round slower, so the fastest one counts. */
const ROUNDS = 12;
/** One this long, in milliseconds, is too long for another process to hide. */
const LONG_ROUND = 1000;

/**
 * For a test that uses these. A good result takes a second or less, but a
 * failure is measured several times, and a busy machine is many times slower.
 */
export const SPEED_TEST_TIMEOUT = 120_000;

function timeOf(work: () => void): number {
  const started = performance.now();
  work();
  return performance.now() - started;
}

/** Whether `large` takes at most `most` times as long as `small`. */
function staysClose(large: () => void, small: () => void, most: number) {
  let fastestLarge = Number.POSITIVE_INFINITY;
  let fastestSmall = Number.POSITIVE_INFINITY;
  for (let round = 0; round < ROUNDS; round += 1) {
    fastestSmall = Math.min(fastestSmall, timeOf(small));
    fastestLarge = Math.min(fastestLarge, timeOf(large));
    if (fastestLarge <= fastestSmall * most) return null;
    if (round >= 2 && fastestLarge > LONG_ROUND) break;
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
  read: (input: T) => unknown
): void {
  const short = make(1);
  for (const times of STEPS) {
    const long = make(times);
    const slower = staysClose(
      () => read(long),
      () => {
        for (let part = 0; part < times; part += 1) read(short);
      },
      MOST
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
  read: (input: T) => unknown
): void {
  const slower = staysClose(
    () => read(long),
    () => read(short),
    MOST
  );
  if (slower !== null) {
    throw new Error(`${name}: takes ${slower.toFixed(0)} times as long`);
  }
}
