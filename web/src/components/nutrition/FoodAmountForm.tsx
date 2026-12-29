import { type ReactNode, useId, useState } from "react";
import { foodEntryBody, macrosOf } from "@/components/nutrition/add-food";
import { roundGrams, type FoodResult } from "@/components/nutrition/types";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { startingAmount } from "@/lib/nutrition/amount";
import { readTypedNumber, requiredTypedNumber } from "@/lib/typed-number";

/** The serving and how many of it, starting from the last time. */
export function FoodAmountForm({
  food,
  initial,
  pending,
  photoField,
  onLog,
  onPick,
}: {
  food: FoodResult;
  /** The amount it is picked with. Else it starts from the last time. */
  initial?: { servingLabel: string; quantity: string };
  pending: boolean;
  photoField: ReactNode;
  /**
   * The function throws what to tell the person about a number. Absent while
   * other foods wait to be logged with it.
   */
  onLog?: (readBody: () => Record<string, unknown>) => void;
  /** Sets it aside with this amount, to be logged together with others. */
  onPick?: (amount: { servingLabel: string; quantity: string }) => void;
}) {
  const [start] = useState(() => startingAmount(food));
  const [servingLabel, setServingLabel] = useState(
    initial?.servingLabel ?? start.servingLabel
  );
  const [quantity, setQuantity] = useState(
    initial?.quantity ?? String(start.servingQuantity)
  );
  const servingId = useId();
  const quantityId = useId();
  const preview = macrosOf(food, {
    servingLabel,
    servingQuantity: readTypedNumber(quantity) ?? 0,
  });
  return (
    <form
      className="space-y-3"
      onSubmit={(event) => {
        event.preventDefault();
        if (!onLog) {
          onPick?.({ servingLabel, quantity });
          return;
        }
        onLog(() =>
          foodEntryBody(food, {
            servingLabel,
            servingQuantity: requiredTypedNumber(quantity, "a quantity"),
          })
        );
      }}
    >
      <div className="grid grid-cols-[1fr_7rem] gap-2">
        <label className="block space-y-1 text-sm" htmlFor={servingId}>
          <span className="text-muted-foreground text-xs">Serving</span>
          <select
            className="field-control h-9 w-full min-w-0 px-2"
            id={servingId}
            onChange={(event) => setServingLabel(event.target.value)}
            value={servingLabel}
          >
            {food.servings.map((serving) => (
              <option key={serving.label} value={serving.label}>
                {serving.label} ({roundGrams(serving.gramWeight)} g)
              </option>
            ))}
          </select>
        </label>
        <label className="block space-y-1 text-sm" htmlFor={quantityId}>
          <span className="text-muted-foreground text-xs">Quantity</span>
          <Input
            id={quantityId}
            inputMode="decimal"
            onChange={(event) => setQuantity(event.target.value)}
            value={quantity}
          />
        </label>
      </div>
      <p className="metric text-muted-foreground text-sm">
        {Math.round(preview.caloriesKcal)} kcal · P{" "}
        {roundGrams(preview.proteinG)} · C {roundGrams(preview.carbsG)} · F{" "}
        {roundGrams(preview.fatG)} · Fiber {roundGrams(preview.fiberG)}
      </p>
      {photoField}
      <Button className="w-full" disabled={pending} type="submit">
        {onLog ? "Log food" : initial ? "Save amount" : "Add to the others"}
      </Button>
      {onLog && onPick ? (
        <Button
          className="w-full"
          onClick={() => onPick({ servingLabel, quantity })}
          type="button"
          variant="outline"
        >
          Add another food
        </Button>
      ) : null}
    </form>
  );
}
