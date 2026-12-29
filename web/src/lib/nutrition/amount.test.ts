import { describe, expect, it } from "vitest";
import {
  amountLabel,
  type LastLogged,
  rememberedVolume,
  startingAmount,
} from "./amount";

describe("amountLabel", () => {
  it.each([
    ["1 cup", 1, "1 cup"],
    ["1 cup", 0.75, "¾ cup"],
    ["1 cup", 1.5, "1½ cups"],
    ["1 cup", 0.33, "⅓ cup"],
    ["1 medium", 2, "2 medium"],
    ["2 slices", 1.5, "3 slices"],
    ["1 glass", 2, "2 glasses"],
    ["100 g", 1.68, "168 g"],
    ["100 g", 0.055, "5.5 g"],
    ["12 fl oz", 2, "24 fl oz"],
    ["1 serving", 1.2, "1.2 servings"],
    // The number in the brackets would no longer be true.
    ["1 cup (240 g)", 2, "2 × 1 cup (240 g)"],
    ["Portion", 0.5, "½ × Portion"],
  ])("%s × %d is %s", (label, quantity, words) => {
    expect(amountLabel(label, quantity)).toBe(words);
  });
});

const servings = [
  { label: "1 cup", gramWeight: 80, isDefault: true },
  { label: "100 g", gramWeight: 100 },
];
const last = (changes: Partial<LastLogged>): LastLogged => ({
  servingLabel: "1 cup",
  servingQuantity: 0.75,
  gramWeight: 60,
  volumeMl: null,
  ...changes,
});

describe("startingAmount", () => {
  it.each([
    ["the last amount", last({}), "1 cup", 0.75],
    [
      "the label in another case",
      last({ servingLabel: "1 CUP" }),
      "1 cup",
      0.75,
    ],
    [
      "the same grams of a serving that is gone",
      last({ servingLabel: "1 bowl", gramWeight: 250 }),
      "100 g",
      2.5,
    ],
    [
      "one default serving without grams",
      last({ servingLabel: "1 bowl", gramWeight: null }),
      "1 cup",
      1,
    ],
    ["one default serving at first", null, "1 cup", 1],
  ])("offers %s", (_what, lastLogged, servingLabel, servingQuantity) => {
    expect(startingAmount({ servings, lastLogged })).toEqual({
      servingLabel,
      servingQuantity,
    });
  });
});

describe("rememberedVolume", () => {
  it("scales a volume that was set by hand with the grams", () => {
    const lastLogged = last({ gramWeight: 200, volumeMl: 355 });
    expect(rememberedVolume({ lastLogged }, 100)).toBe(177.5);
  });
  it("leaves it to a food that has its own", () => {
    const lastLogged = last({ gramWeight: 200, volumeMl: 355 });
    expect(rememberedVolume({ fluidMlPer100g: 100, lastLogged }, 100)).toBe(
      undefined
    );
    expect(rememberedVolume({ lastLogged: last({}) }, 100)).toBe(undefined);
  });
});
