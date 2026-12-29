/**
 * Recipe nutrition. Pure, so the page, the server and tests share it.
 *
 * - A matched ingredient adds its food's nutrition for its grams.
 * - An unmatched ingredient adds nothing, and the page says so.
 * - Per serving is the sum divided by the servings.
 * - The dish weighs its cooked weight when one is entered, otherwise the
 *   sum of the ingredients whose weight is known, unmatched ones too: they
 *   are on the plate. That is an estimate (water cooks off).
 */
import type { RecipeLogUnit, RecipeMacros } from "@/lib/recipes/types";

export const ZERO_MACROS: RecipeMacros = {
  caloriesKcal: 0,
  proteinG: 0,
  carbsG: 0,
  fatG: 0,
  fiberG: 0,
};

const KEYS = ["caloriesKcal", "proteinG", "carbsG", "fatG", "fiberG"] as const;

export function round2(value: number): number {
  if (!Number.isFinite(value)) {
    return 0;
  }
  return Math.round(value * 100) / 100;
}

function mapMacros(
  macros: RecipeMacros,
  fn: (value: number) => number
): RecipeMacros {
  return {
    caloriesKcal: fn(macros.caloriesKcal),
    proteinG: fn(macros.proteinG),
    carbsG: fn(macros.carbsG),
    fatG: fn(macros.fatG),
    fiberG: fn(macros.fiberG),
  };
}

/** Nutrition of `grams` of a food given per 100 g. */
export function macrosForGrams(
  per100g: RecipeMacros,
  grams: number
): RecipeMacros {
  const factor = Number.isFinite(grams) && grams > 0 ? grams / 100 : 0;
  return mapMacros(per100g, (value) => round2(value * factor));
}

export type IngredientForTotals = {
  matched: boolean;
  grams: number | null;
  macros: RecipeMacros | null;
  gramsSource?: string | null;
  /** Of an unmatched ingredient: the grams its line gives, if any. */
  writtenGrams?: number | null;
};

export type RecipeTotals = {
  totals: RecipeMacros;
  /** Sum of the known grams, matched or not; 0 when nothing is matched. */
  weightG: number;
  unmatchedCount: number;
  estimatedCount: number;
};

/** Sum the matched ingredients; unmatched ones are counted, not added. */
export function sumIngredients(
  ingredients: readonly IngredientForTotals[]
): RecipeTotals {
  const totals = { ...ZERO_MACROS };
  let weightG = 0;
  let uncountedG = 0;
  let unmatchedCount = 0;
  let estimatedCount = 0;
  for (const ingredient of ingredients) {
    if (!ingredient.matched || !ingredient.macros || !ingredient.grams) {
      unmatchedCount += 1;
      uncountedG += ingredient.writtenGrams ?? 0;
      continue;
    }
    for (const key of KEYS) {
      totals[key] += ingredient.macros[key];
    }
    weightG += ingredient.grams;
    if (ingredient.gramsSource === "estimate") {
      estimatedCount += 1;
    }
  }
  return {
    totals: mapMacros(totals, round2),
    weightG: weightG > 0 ? round2(weightG + uncountedG) : 0,
    unmatchedCount,
    estimatedCount,
  };
}

export function perServing(
  totals: RecipeMacros,
  servings: number
): RecipeMacros {
  const count = Number.isFinite(servings) && servings > 0 ? servings : 1;
  return mapMacros(totals, (value) => round2(value / count));
}

export type DishWeight = {
  /** Null when nothing has a weight. */
  grams: number | null;
  isEstimate: boolean;
};

export function dishWeight(
  cookedWeightG: number | null | undefined,
  ingredientsWeightG: number
): DishWeight {
  if (cookedWeightG != null && cookedWeightG > 0) {
    return { grams: round2(cookedWeightG), isEstimate: false };
  }
  if (ingredientsWeightG > 0) {
    return { grams: round2(ingredientsWeightG), isEstimate: true };
  }
  return { grams: null, isEstimate: true };
}

/** Nutrition of 100 g of the dish, or null when it has no weight. */
export function per100Dish(
  totals: RecipeMacros,
  weight: DishWeight
): RecipeMacros | null {
  if (weight.grams == null || weight.grams <= 0) {
    return null;
  }
  const grams = weight.grams;
  return mapMacros(totals, (value) => round2((value * 100) / grams));
}

export function servingGrams(
  weight: DishWeight,
  servings: number
): number | null {
  if (weight.grams == null || !(servings > 0)) {
    return null;
  }
  return round2(weight.grams / servings);
}

export type LoggedAmount = {
  macros: RecipeMacros;
  /** Grams eaten, when the dish has a weight. */
  grams: number | null;
  /** Servings eaten. */
  servings: number;
};

/**
 * What logging `amount` servings, or `amount` grams of the cooked dish,
 * comes to. Grams need a dish weight.
 */
export function loggedAmount(
  recipe: {
    totals: RecipeMacros;
    servings: number;
    cookedWeightG: number | null;
    ingredientsWeightG: number;
  },
  unit: RecipeLogUnit,
  amount: number
): LoggedAmount | null {
  if (!Number.isFinite(amount) || amount <= 0) {
    return null;
  }
  const weight = dishWeight(recipe.cookedWeightG, recipe.ingredientsWeightG);
  const oneServing = perServing(recipe.totals, recipe.servings);
  const grams = servingGrams(weight, recipe.servings);
  if (unit === "servings") {
    return {
      macros: mapMacros(oneServing, (value) => round2(value * amount)),
      grams: grams == null ? null : round2(grams * amount),
      servings: amount,
    };
  }
  if (weight.grams == null) {
    return null;
  }
  const share = amount / weight.grams;
  return {
    macros: mapMacros(recipe.totals, (value) => round2(value * share)),
    grams: round2(amount),
    servings: round2(share * recipe.servings),
  };
}

/** Same numbers to the hundredth. */
export function sameMacros(a: RecipeMacros, b: RecipeMacros): boolean {
  return KEYS.every((key) => Math.abs(a[key] - b[key]) < 0.005);
}
