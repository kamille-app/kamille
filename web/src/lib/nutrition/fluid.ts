/**
 * Fluid: how much a person drank in a day. Plain water comes from the
 * quick-add buttons (`nutrition_water_logs`); every other drink is a food
 * entry with a volume. Drinks count at full volume: coffee, tea, milk, juice
 * and soda hydrate about as well as water (Maughan et al., 2016, the
 * beverage hydration index), so there are no per-drink factors.
 */

import type { WeightUnit } from "@/lib/fitness/weight";

export const ML_PER_FL_OZ = 29.5735;

/** A standard 12 fl oz can. */
const CAN_ML = 355;

export type FluidUnit = "fl_oz" | "ml";

/** Shown when the person hasn't set a goal of their own. */
export const DEFAULT_FLUID_GOAL_ML = 2500;
export const MIN_FLUID_GOAL_ML = 500;
export const MAX_FLUID_GOAL_ML = 8000;

/** The largest single drink or water log. */
export const MAX_DRINK_ML = 5000;

/** People who weigh in pounds drink in fluid ounces. */
export function fluidUnitFor(weightUnit: WeightUnit): FluidUnit {
  return weightUnit === "lbs" ? "fl_oz" : "ml";
}

/** The water buttons, in millilitres, for each unit. */
export function waterPresets(unit: FluidUnit): number[] {
  return unit === "fl_oz"
    ? [8, 16, 24].map((ounces) => ounces * ML_PER_FL_OZ)
    : [250, 500, 750];
}

export function mlToUnit(ml: number, unit: FluidUnit): number {
  return unit === "fl_oz" ? ml / ML_PER_FL_OZ : ml;
}

export function unitToMl(amount: number, unit: FluidUnit): number {
  return unit === "fl_oz" ? amount * ML_PER_FL_OZ : amount;
}

/** "16 fl oz", "750 ml", or "1.4 L". */
export function formatFluid(ml: number, unit: FluidUnit): string {
  if (unit === "fl_oz") {
    const ounces = ml / ML_PER_FL_OZ;
    return `${ounces >= 10 ? Math.round(ounces) : Math.round(ounces * 10) / 10} fl oz`;
  }
  if (ml >= 1000) {
    return `${(Math.round(ml / 100) / 10).toFixed(1)} L`;
  }
  return `${Math.round(ml)} ml`;
}

/** A plain number in the unit, for an input box: "12" or "355". */
export function fluidInputValue(ml: number | null, unit: FluidUnit): string {
  if (ml == null) {
    return "";
  }
  const amount = mlToUnit(ml, unit);
  return String(Math.round(amount * 10) / 10);
}

export function roundMl(ml: number): number {
  return Math.round(ml * 10) / 10;
}

/** An entry's volume from its grams and its food's volume per 100 g. */
export function volumeForGrams(
  grams: number | null,
  fluidMlPer100g: number | null | undefined
): number | null {
  if (grams == null || fluidMlPer100g == null || fluidMlPer100g <= 0) {
    return null;
  }
  const ml = roundMl((grams * fluidMlPer100g) / 100);
  return ml > 0 ? ml : null;
}

/**
 * An entry's volume after its amount changed. "Not a drink" stays that. A
 * volume that is its food's own is worked out from the food again, and one
 * set by hand grows or shrinks with the grams. Which of the two it is isn't
 * stored, so it is the food's own when it is what the food gives for the old
 * grams.
 */
export function volumeAfterAmountChange(
  before: { volumeMl: number | null; grams: number },
  grams: number,
  fluidMlPer100g: number | null | undefined
): number | null {
  if (before.volumeMl == null) {
    return null;
  }
  if (volumeForGrams(before.grams, fluidMlPer100g) === before.volumeMl) {
    const own = volumeForGrams(grams, fluidMlPer100g);
    if (own != null) {
      return own;
    }
  }
  return roundMl((before.volumeMl * grams) / before.grams);
}

/** A food's volume per 100 g from one serving's grams and millilitres. */
export function fluidPer100g(
  servingGrams: number,
  servingMl: number | null | undefined
): number | null {
  if (servingMl == null || servingMl <= 0 || servingGrams <= 0) {
    return null;
  }
  return Math.round((servingMl / servingGrams) * 100 * 100) / 100;
}

export type FluidTotals = {
  waterMl: number;
  drinksMl: number;
  totalMl: number;
};

export function fluidTotals(
  entries: readonly { volumeMl: number | null }[],
  water: readonly { volumeMl: number }[]
): FluidTotals {
  const waterMl = roundMl(water.reduce((sum, log) => sum + log.volumeMl, 0));
  const drinksMl = roundMl(
    entries.reduce((sum, entry) => sum + (entry.volumeMl ?? 0), 0)
  );
  return { waterMl, drinksMl, totalMl: roundMl(waterMl + drinksMl) };
}

/**
 * Words that make a name a drink. Plain "oz" and "can" count as a volume
 * only in a name that has one, because "8 oz turkey" and "1 can tuna" are
 * weights.
 */
const DRINK_WORDS =
  /\b(water|seltzer|sparkling|soda|cola|coke|pepsi|sprite|juice|lemonade|milk|latte|cappuccino|macchiato|americano|espresso|coffee|cold brew|tea|matcha|chai|kombucha|smoothie|shake|drink|beverage|celsius|red bull|monster|energy|gatorade|powerade|electrolyte|lager|beer|ale|ipa|wine|cider|core power|fairlife|izze|la ?croix|kefir|nog)\b/i;

const NUMBER = String.raw`(\d+(?:\.\d+)?|\d+\/\d+)`;

function readNumber(text: string): number {
  if (text.includes("/")) {
    const [top, bottom] = text.split("/").map(Number);
    return top && bottom ? top / bottom : Number.NaN;
  }
  return Number(text);
}

function single(name: string, pattern: RegExp): number | null {
  const matches = [...name.matchAll(pattern)];
  if (matches.length !== 1) {
    return null;
  }
  const value = readNumber(matches[0]?.[1] ?? "");
  return Number.isFinite(value) && value > 0 ? value : null;
}

/**
 * A drink's volume read from its name, for back-filling entries logged
 * before volumes existed: "Skim latte (12 oz)", "Core Power (14 fl oz)",
 * "IZZE Sparkling Juice (1 can)", "Water, 500 ml". Null when the name gives
 * no clear volume, or gives more than one.
 */
export function volumeFromName(name: string): number | null {
  const text = name.replace(/\s+/g, " ").trim();
  if (!text) {
    return null;
  }
  const flOz = single(
    text,
    new RegExp(String.raw`${NUMBER}\s*-?\s*fl\.?\s*oz\b`, "gi")
  );
  if (flOz != null) {
    return checked(flOz * ML_PER_FL_OZ);
  }
  const ml = single(
    text,
    new RegExp(String.raw`${NUMBER}\s*(?:ml|millilit(?:er|re)s?)\b`, "gi")
  );
  if (ml != null) {
    return checked(ml);
  }
  const liters = single(
    text,
    new RegExp(String.raw`${NUMBER}\s*(?:l|lit(?:er|re)s?)\b`, "gi")
  );
  if (liters != null) {
    return checked(liters * 1000);
  }
  if (!DRINK_WORDS.test(text)) {
    return null;
  }
  // "(12 oz)": the whole bracket is the size, as on "Skim latte (12 oz)".
  // An ounce inside a list of ingredients is a weight and doesn't count.
  const bracketOz = single(
    text,
    new RegExp(String.raw`\(\s*${NUMBER}\s*oz\.?\s*\)`, "gi")
  );
  if (bracketOz != null) {
    return checked(bracketOz * ML_PER_FL_OZ);
  }
  const cans = single(text, new RegExp(String.raw`${NUMBER}\s*cans?\b`, "gi"));
  if (cans != null) {
    return checked(cans * CAN_ML);
  }
  return null;
}

function checked(ml: number): number | null {
  return ml > 0 && ml <= MAX_DRINK_ML ? roundMl(ml) : null;
}
