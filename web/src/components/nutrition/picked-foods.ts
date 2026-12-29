import {
  foodEntryBody,
  itemKey,
  itemName,
  macrosOf,
} from "@/components/nutrition/add-food";
import type { AddFoodItem, MacroTotals } from "@/components/nutrition/types";
import { startingAmount } from "@/lib/nutrition/amount";
import { readTypedNumber, requiredTypedNumber } from "@/lib/typed-number";

/** A food or quick add that waits to be logged with others. */
export type PickedFood = {
  key: string;
  /** The entry it becomes, so that a request sent twice logs it once. */
  id: string;
  item: AddFoodItem;
  servingLabel: string;
  /** As typed. A quick add has no amount. */
  quantity: string;
};

/** With its last amount, or the one given. */
export function pickFood(
  item: AddFoodItem,
  amount?: { servingLabel: string; quantity: string }
): PickedFood {
  const start = item.kind === "food" ? startingAmount(item.food) : null;
  return {
    key: itemKey(item),
    id: crypto.randomUUID(),
    item,
    servingLabel: start?.servingLabel ?? "",
    quantity: String(start?.servingQuantity ?? 1),
    ...amount,
  };
}

export function pickedMacros(picked: PickedFood): MacroTotals {
  return picked.item.kind === "food"
    ? macrosOf(picked.item.food, {
        servingLabel: picked.servingLabel,
        servingQuantity: readTypedNumber(picked.quantity) ?? 0,
      })
    : picked.item.quickAdd;
}

export function totalOf(foods: readonly PickedFood[]): MacroTotals {
  const total = {
    caloriesKcal: 0,
    proteinG: 0,
    carbsG: 0,
    fatG: 0,
    fiberG: 0,
  };
  for (const food of foods) {
    const macros = pickedMacros(food);
    for (const key of Object.keys(total) as (keyof MacroTotals)[]) {
      total[key] += macros[key];
    }
  }
  return total;
}

/** Its part of the request. Throws what to tell the person about an amount. */
export function pickedBody({ id, item, servingLabel, quantity }: PickedFood) {
  if (item.kind === "quick_add") {
    const { volumeMl, name, ...macros } = item.quickAdd;
    return {
      id,
      kind: "quick_add",
      name: name.slice(0, 120),
      ...macros,
      ...(volumeMl ? { volumeMl } : {}),
    };
  }
  const what = `a quantity for ${itemName(item)}`;
  const servingQuantity = requiredTypedNumber(quantity, what);
  if (servingQuantity <= 0) {
    throw new Error(`Enter ${what}`);
  }
  return {
    id,
    ...foodEntryBody(item.food, { servingLabel, servingQuantity }),
  };
}
