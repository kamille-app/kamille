/**
 * `recipe` rows belong to a recipe (`external_id` is the recipe id) and are
 * written only by `src/lib/recipes/service.ts`.
 */
export type FoodSource = "usda" | "open_food_facts" | "custom" | "recipe";

export type FoodServing = {
  label: string;
  gramWeight: number;
  isDefault?: boolean;
};

export type FoodDraft = {
  source: FoodSource;
  externalId: string | null;
  barcode: string | null;
  name: string;
  brand: string | null;
  caloriesKcal: number;
  proteinG: number;
  carbsG: number;
  fatG: number;
  fiberG: number;
  servings: FoodServing[];
  extraNutrients: Record<string, number> | null;
  /** Millilitres per 100 g when the food is a drink; null or absent for food. */
  fluidMlPer100g?: number | null;
};

export type MacroSnapshot = {
  gramWeight: number | null;
  caloriesKcal: number;
  proteinG: number;
  carbsG: number;
  fatG: number;
  fiberG: number;
};

const HUNDRED_GRAMS: FoodServing = {
  label: "100 g",
  gramWeight: 100,
  isDefault: true,
};

export function roundMacro(value: number): number {
  if (!Number.isFinite(value)) {
    return 0;
  }
  return Math.round(value * 100) / 100;
}

export function readServings(value: unknown): FoodServing[] {
  if (!Array.isArray(value)) {
    return [HUNDRED_GRAMS];
  }
  const servings: FoodServing[] = [];
  for (const item of value) {
    if (typeof item !== "object" || item === null) {
      continue;
    }
    const row = item as Record<string, unknown>;
    const label = typeof row.label === "string" ? row.label.trim() : "";
    const gramWeight =
      typeof row.gramWeight === "number" ? row.gramWeight : Number.NaN;
    if (!label || !Number.isFinite(gramWeight) || gramWeight <= 0) {
      continue;
    }
    servings.push({
      label,
      gramWeight,
      isDefault: row.isDefault === true,
    });
  }
  if (servings.length === 0) {
    return [HUNDRED_GRAMS];
  }
  if (!servings.some((serving) => serving.isDefault)) {
    const first = servings[0];
    if (first) {
      first.isDefault = true;
    }
  }
  return servings;
}

const isHundredGrams = (serving: FoodServing) =>
  Math.abs(serving.gramWeight - 100) < 0.01;

export function withDefaultServing(
  servings: readonly FoodServing[]
): FoodServing[] {
  const cleaned = readServings(servings);
  if (cleaned.some(isHundredGrams)) {
    return cleaned;
  }
  return [...cleaned, { label: "100 g", gramWeight: 100 }];
}

const HUNDRED_NAMES = new Set(["100 g", "100g"]);

/**
 * The serving with this name, or undefined when the food has none. "100 g" is
 * any serving of that weight: a food whose own serving weighs 100 g gets no
 * second one with that name.
 */
export function servingNamed(
  servings: readonly FoodServing[],
  label: string
): FoodServing | undefined {
  const name = label.trim().toLowerCase();
  const available = readServings(servings);
  return (
    available.find((serving) => serving.label.toLowerCase() === name) ??
    (HUNDRED_NAMES.has(name) ? available.find(isHundredGrams) : undefined)
  );
}

/**
 * The serving with this name, else the default one. That is for offering an
 * amount. What is logged goes through `servingNamed`, as another serving is
 * another amount.
 */
export function findServing(
  servings: readonly FoodServing[],
  label: string | null | undefined
): FoodServing {
  const available = readServings(servings);
  if (label) {
    const match = servingNamed(available, label);
    if (match) {
      return match;
    }
  }
  return (
    available.find((serving) => serving.isDefault) ??
    available[0] ??
    HUNDRED_GRAMS
  );
}

export function macrosForGrams(food: FoodDraft, grams: number): MacroSnapshot {
  const factor = grams / 100;
  return {
    gramWeight: roundMacro(grams),
    caloriesKcal: roundMacro(food.caloriesKcal * factor),
    proteinG: roundMacro(food.proteinG * factor),
    carbsG: roundMacro(food.carbsG * factor),
    fatG: roundMacro(food.fatG * factor),
    fiberG: roundMacro(food.fiberG * factor),
  };
}

export function macrosForServing(
  food: FoodDraft,
  servingLabel: string | null | undefined,
  quantity: number
): { serving: FoodServing; snapshot: MacroSnapshot } {
  const serving = findServing(food.servings, servingLabel);
  const safeQuantity = Number.isFinite(quantity) && quantity > 0 ? quantity : 1;
  return {
    serving,
    snapshot: macrosForGrams(food, serving.gramWeight * safeQuantity),
  };
}

export function scaleSnapshot(
  current: MacroSnapshot,
  nextQuantity: number,
  currentQuantity: number
): MacroSnapshot {
  const ratio =
    currentQuantity > 0 && Number.isFinite(nextQuantity)
      ? nextQuantity / currentQuantity
      : 1;
  return {
    gramWeight:
      current.gramWeight == null
        ? null
        : roundMacro(current.gramWeight * ratio),
    caloriesKcal: roundMacro(current.caloriesKcal * ratio),
    proteinG: roundMacro(current.proteinG * ratio),
    carbsG: roundMacro(current.carbsG * ratio),
    fatG: roundMacro(current.fatG * ratio),
    fiberG: roundMacro(current.fiberG * ratio),
  };
}

export function per100FromAmount(
  amount: MacroSnapshot,
  grams: number
): Pick<FoodDraft, "caloriesKcal" | "proteinG" | "carbsG" | "fatG" | "fiberG"> {
  const factor = grams > 0 ? 100 / grams : 1;
  return {
    caloriesKcal: roundMacro(amount.caloriesKcal * factor),
    proteinG: roundMacro(amount.proteinG * factor),
    carbsG: roundMacro(amount.carbsG * factor),
    fatG: roundMacro(amount.fatG * factor),
    fiberG: roundMacro(amount.fiberG * factor),
  };
}

export function foodKey(
  food: Pick<FoodDraft, "source" | "externalId" | "barcode" | "name">
): string {
  if (food.barcode) {
    return `barcode:${food.barcode}`;
  }
  if (food.externalId) {
    return `${food.source}:${food.externalId}`;
  }
  return `${food.source}:${food.name.toLowerCase()}`;
}
