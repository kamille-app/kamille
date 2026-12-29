/** What an amount of a food is called, and which amount to offer first. */
import { roundMl } from "@/lib/nutrition/fluid";
import {
  findServing,
  roundMacro,
  type FoodServing,
} from "@/lib/nutrition/food";

/** How a food was last logged. */
export type LastLogged = {
  servingLabel: string | null;
  servingQuantity: number;
  gramWeight: number | null;
  volumeMl: number | null;
};

export type ServingAmount = { servingLabel: string; servingQuantity: number };

const FRACTIONS: Array<[number, string]> = [
  [0.25, "¼"],
  [0.33, "⅓"],
  [0.5, "½"],
  [0.67, "⅔"],
  [0.75, "¾"],
];
/** "100 g", "1 cup", "2 slices": a number, then words without another one. */
const COUNTED = /^(\d+(?:[.,]\d+)?)\s*([^\d]+)$/;
const EXACT_UNITS = /^(?:g|gram|grams|ml|oz|fl oz)$/i;
const PLURALS =
  /^(?:cup|serving|slice|piece|scoop|egg|can|bottle|bar|bowl|glass|packet|container|tablespoon|teaspoon)$/i;

function count(value: number): string {
  const whole = Math.floor(value);
  const rest = value - whole;
  const fraction = FRACTIONS.find(([part]) => Math.abs(part - rest) < 0.006);
  if (fraction) {
    return `${whole > 0 ? whole : ""}${fraction[1]}`;
  }
  return String(roundMacro(value));
}

/**
 * A serving and how many of it, as people say it: "¾ cup" for 0.75 of
 * "1 cup", "168 g" for 1.68 of "100 g", and "2 × 1 cup (240 g)" where the
 * label holds a second number that would no longer be true.
 */
export function amountLabel(label: string | null, quantity: number): string {
  if (!label) {
    return quantity === 1 ? "" : `× ${roundMacro(quantity)}`;
  }
  if (quantity === 1) {
    return label;
  }
  const [, number, unit = ""] = label.trim().match(COUNTED) ?? [];
  if (number === undefined) {
    return `${count(quantity)} × ${label}`;
  }
  const amount = Number(number.replace(",", ".")) * quantity;
  if (EXACT_UNITS.test(unit)) {
    const shown =
      amount >= 100 ? Math.round(amount) : Math.round(amount * 10) / 10;
    return `${shown} ${unit}`;
  }
  const plural = amount > 1 && PLURALS.test(unit);
  return `${count(amount)} ${unit}${plural ? (/ss$/i.test(unit) ? "es" : "s") : ""}`;
}

/**
 * The amount to offer: the last one logged, else one default serving. A
 * serving the food no longer has is offered as the same grams.
 */
export function startingAmount(food: {
  servings: readonly FoodServing[];
  lastLogged?: LastLogged | null;
}): ServingAmount {
  const last = food.lastLogged;
  const fallback = {
    servingLabel: findServing(food.servings, null).label,
    servingQuantity: 1,
  };
  if (!last || !(last.servingQuantity > 0)) {
    return fallback;
  }
  const same = food.servings.find(
    ({ label }) => label.toLowerCase() === last.servingLabel?.toLowerCase()
  );
  if (same) {
    return {
      servingLabel: same.label,
      servingQuantity: last.servingQuantity,
    };
  }
  const hundred = food.servings.find(
    ({ gramWeight }) => Math.abs(gramWeight - 100) < 0.01
  );
  const quantity = roundMacro((last.gramWeight ?? 0) / 100);
  return hundred && quantity > 0
    ? { servingLabel: hundred.label, servingQuantity: quantity }
    : fallback;
}

/**
 * The volume to log with this many grams when it was set by hand last time,
 * on a food that has none of its own. Undefined leaves it to the food.
 */
export function rememberedVolume(
  food: { fluidMlPer100g?: number | null; lastLogged?: LastLogged | null },
  grams: number
): number | undefined {
  const last = food.lastLogged;
  if (food.fluidMlPer100g != null || !last?.volumeMl || !last.gramWeight) {
    return undefined;
  }
  const ml = roundMl((last.volumeMl * grams) / last.gramWeight);
  return ml > 0 ? ml : undefined;
}
