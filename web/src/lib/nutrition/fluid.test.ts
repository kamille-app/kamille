import { describe, expect, it } from "vitest";
import {
  fluidPer100g,
  fluidTotals,
  fluidUnitFor,
  formatFluid,
  volumeAfterAmountChange,
  volumeForGrams,
  volumeFromName,
  waterPresets,
} from "@/lib/nutrition/fluid";

describe("volumeFromName", () => {
  it.each([
    ["Fairlife Core Power Elite Vanilla (14 fl oz)", 414],
    ["Celsius Galaxy Vibe (12 fl oz)", 354.9],
    ["Ronnybrook Chocolate Creamline Milk (12 fl oz)", 354.9],
    ["Chobani 20g Protein Mixed Berry Vanilla Yogurt Drink (10 fl oz)", 295.7],
    ["Skim latte (12 oz)", 354.9],
    ["IZZE Sparkling Juice (1 can)", 355],
    ["Sparkling water, 500 ml", 500],
    ["Smartwater 1 L", 1000],
    ["Oat milk 1.5 L", 1500],
    ["Espresso 8fl oz", 236.6],
  ])("reads %s", (name, ml) => {
    expect(volumeFromName(name)).toBeCloseTo(ml, 0);
  });

  it.each([
    // Weights, not volumes.
    "Ground turkey & egg scramble (8 oz 94% turkey, 2 eggs, 1 cup egg whites)",
    "Steak (8 oz)",
    "Tuna (1 can)",
    "Van's Protein Waffles (2 waffles, 85g)",
    "SmartSweets Sweet Fish Berry (1 bag, 50g)",
    // A cup in a mixed drink isn't the drink's volume.
    "Drip coffee with 1/3 cup skim milk",
    "2% milk, 1/2 cup (with coffee)",
    // Two sizes in one name: ambiguous.
    "Latte (12 fl oz) and cold brew (16 fl oz)",
    "Quick add",
    "",
  ])("leaves %s without a volume", (name) => {
    expect(volumeFromName(name)).toBeNull();
  });
});

describe("units", () => {
  it("follows the weight unit", () => {
    expect(fluidUnitFor("lbs")).toBe("fl_oz");
    expect(fluidUnitFor("kg")).toBe("ml");
  });

  it("formats in the person's unit", () => {
    expect(formatFluid(354.9, "fl_oz")).toBe("12 fl oz");
    expect(formatFluid(118.3, "fl_oz")).toBe("4 fl oz");
    expect(formatFluid(750, "ml")).toBe("750 ml");
    expect(formatFluid(1420, "ml")).toBe("1.4 L");
  });

  it("offers water buttons in each unit", () => {
    expect(waterPresets("ml")).toEqual([250, 500, 750]);
    expect(waterPresets("fl_oz").map((ml) => Math.round(ml))).toEqual([
      237, 473, 710,
    ]);
  });
});

describe("volumes on foods", () => {
  it("turns a serving's volume into ml per 100 g and back", () => {
    const per100 = fluidPer100g(420, 414);
    expect(per100).toBeCloseTo(98.57, 2);
    expect(volumeForGrams(420, per100)).toBeCloseTo(414, 0);
    expect(volumeForGrams(840, per100)).toBeCloseTo(828, 0);
  });

  it("has no volume for food", () => {
    expect(fluidPer100g(100, null)).toBeNull();
    expect(volumeForGrams(100, null)).toBeNull();
    expect(volumeForGrams(null, 100)).toBeNull();
  });
});

describe("volumeAfterAmountChange", () => {
  it.each([
    // The food's own volume is worked out again.
    [{ volumeMl: 38.8, grams: 40 }, 120, 97.09, 116.5],
    // One set by hand grows with the grams, whatever the food says.
    [{ volumeMl: 200, grams: 40 }, 80, 97.09, 400],
    [{ volumeMl: 200, grams: 40 }, 80, null, 400],
    // Not a drink.
    [{ volumeMl: null, grams: 40 }, 80, 97.09, null],
    // The food's own, for an amount too small to give one.
    [{ volumeMl: 38.8, grams: 40 }, 0.04, 97.09, 0],
  ])("%j at %d g", (before, grams, fluid, expected) => {
    expect(volumeAfterAmountChange(before, grams, fluid)).toBe(expected);
  });
});

describe("fluidTotals", () => {
  it("splits water from other drinks", () => {
    expect(
      fluidTotals(
        [{ volumeMl: 354.9 }, { volumeMl: null }, { volumeMl: 414 }],
        [{ volumeMl: 500 }, { volumeMl: 250 }]
      )
    ).toEqual({ waterMl: 750, drinksMl: 768.9, totalMl: 1518.9 });
  });
});
