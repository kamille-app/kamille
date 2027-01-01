// @vitest-environment node
import { expect, it } from "vitest";
import { expectLinearTime, expectSameTime } from "./growth";

const text = (times: number) => "a".repeat(2_000 * times);
let seen = 0;
/** Looks at each character once. */
const once = (value: string) => {
  for (let at = 0; at < value.length; at += 1) seen += value.charCodeAt(at);
};
/** Reads on to the end from every 20th character. */
const again = (value: string) => {
  for (let from = 0; from < value.length; from += 20) {
    for (let at = from; at < value.length; at += 1)
      seen += value.charCodeAt(at);
  }
};

it("tells work that grows with its input from work that grows faster", () => {
  expect(() => expectLinearTime("once", text, once)).not.toThrow();
  expect(() => expectLinearTime("again", text, again)).toThrow(
    /^again: an input \d+ times as long takes \d+ times as long$/
  );
});

it("finds a pattern that would never finish at a small size", () => {
  const never = /^(?:a+)+$/;
  expect(() =>
    expectLinearTime(
      "never",
      (times) => `${"a".repeat(10 * times)}b`,
      (value) => never.test(value)
    )
  ).toThrow(/an input 2 times as long/);
});

it("tells work that only looks at the start from work that reads it all", () => {
  const start = (value: string) => once(value.slice(0, 2_000));
  expect(() => expectSameTime("start", text(50), text(1), start)).not.toThrow();
  expect(() => expectSameTime("all", text(50), text(1), once)).toThrow(/^all:/);
});
