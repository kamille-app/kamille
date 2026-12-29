import type {
  AddFoodItem,
  FoodResult,
  MacroTotals,
} from "@/components/nutrition/types";
import {
  amountLabel,
  rememberedVolume,
  startingAmount,
  type ServingAmount,
} from "@/lib/nutrition/amount";
import { findServing } from "@/lib/nutrition/food";

export function itemName(item: AddFoodItem): string {
  return item.kind === "food" ? item.food.name : item.quickAdd.name;
}

/** The same for the same food, wherever it is listed. */
export function itemKey(item: AddFoodItem): string {
  if (item.kind === "quick_add") {
    const { name, caloriesKcal, proteinG, carbsG, fatG } = item.quickAdd;
    return `quick:${[name.toLowerCase(), caloriesKcal, proteinG, carbsG, fatG].join(":")}`;
  }
  const { id, source, externalId, name } = item.food;
  return id ?? `${source}:${externalId ?? name}`;
}

export const asItem = (food: FoodResult): AddFoodItem => ({
  kind: "food",
  food,
});

export function macrosOf(
  food: FoodResult,
  { servingLabel, servingQuantity }: ServingAmount
): MacroTotals {
  const factor =
    (findServing(food.servings, servingLabel).gramWeight * servingQuantity) /
    100;
  return {
    caloriesKcal: food.caloriesKcal * factor,
    proteinG: food.proteinG * factor,
    carbsG: food.carbsG * factor,
    fatG: food.fatG * factor,
    fiberG: food.fiberG * factor,
  };
}

/** "¾ cup · 227 kcal · P 8": what a tap on the row offers to log. */
export function itemDetail(item: AddFoodItem): string {
  const amount = item.kind === "food" ? startingAmount(item.food) : null;
  const macros =
    item.kind === "food" && amount ? macrosOf(item.food, amount) : null;
  const { caloriesKcal, proteinG } =
    macros ?? (item as Extract<AddFoodItem, { kind: "quick_add" }>).quickAdd;
  return [
    item.kind === "food" ? item.food.brand : null,
    amount
      ? amountLabel(amount.servingLabel, amount.servingQuantity)
      : "Quick add",
    `${Math.round(caloriesKcal)} kcal`,
    `P ${Math.round(proteinG)}`,
  ]
    .filter(Boolean)
    .join(" · ");
}

/** Every word typed is in the name or the brand. */
export function matchesQuery(item: AddFoodItem, query: string): boolean {
  const text =
    `${itemName(item)} ${item.kind === "food" ? (item.food.brand ?? "") : ""}`.toLowerCase();
  return query
    .toLowerCase()
    .split(/\s+/)
    .every((word) => text.includes(word));
}

/** What `POST /api/nutrition/entries` needs to log this much of a food. */
export function foodEntryBody(
  food: FoodResult,
  amount: ServingAmount
): Record<string, unknown> {
  const grams =
    findServing(food.servings, amount.servingLabel).gramWeight *
    amount.servingQuantity;
  const volumeMl = rememberedVolume(food, grams);
  return {
    kind: "food",
    foodId: food.id ?? undefined,
    external: food.id
      ? undefined
      : {
          source: food.source,
          externalId: food.externalId,
          barcode: food.barcode ?? undefined,
          name: food.name,
          brand: food.brand ?? undefined,
          caloriesKcal: food.caloriesKcal,
          proteinG: food.proteinG,
          carbsG: food.carbsG,
          fatG: food.fatG,
          fiberG: food.fiberG,
          servings: food.servings,
        },
    ...amount,
    ...(volumeMl === undefined ? {} : { volumeMl }),
  };
}
