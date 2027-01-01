import { describe, expect, it } from "vitest";
import { expectSameTime, SPEED_TEST_TIMEOUT } from "@/test/growth";
import { cutText } from "./cut";

describe("cutText", () => {
  it.each([
    ["", 3, ""],
    ["abc", 3, "abc"],
    ["abcd", 3, "abc"],
    ["ab🎞", 4, "ab🎞"],
    ["ab🎞", 3, "ab"],
    ["ab🎞", 2, "ab"],
    ["🎞", 1, ""],
    ["🎞", 0, ""],
    ["a👍🏽b", 3, "a"],
    ["a👍🏽b", 5, "a👍🏽"],
  ])("cuts %j at %i", (value, max, kept) => {
    expect(cutText(value, max)).toBe(kept);
  });

  it("never leaves half a character, wherever it cuts", () => {
    const value = "a🎞👩\u200d👧e\u0301🇫🇷👍🏽".repeat(12);
    for (let max = 0; max <= value.length; max += 1) {
      const kept = cutText(value, max);
      expect(kept.length).toBeLessThanOrEqual(max);
      expect(value.startsWith(kept)).toBe(true);
      expect(kept).not.toMatch(/\p{Surrogate}/u);
    }
  });

  it(
    "takes no longer for a long text",
    () => {
      for (const part of ["a", "🇫🇷", "👩\u200d", "\u0301"]) {
        const text = (length: number) => part.repeat(length / part.length);
        expectSameTime(
          JSON.stringify(part),
          text(2_000_000),
          // Not much longer than what is kept.
          text(24_000),
          (value) => {
            for (let pass = 0; pass < 20; pass += 1) cutText(value, 20_000);
          }
        );
      }
    },
    SPEED_TEST_TIMEOUT
  );
});
