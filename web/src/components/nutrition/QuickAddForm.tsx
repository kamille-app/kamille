import { type ReactNode, useState } from "react";
import { toast } from "sonner";
import type { QuickAddResult } from "@/components/nutrition/types";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  fluidInputValue,
  type FluidUnit,
  roundMl,
  unitToMl,
} from "@/lib/nutrition/fluid";
import { optionalTypedNumber, requiredTypedNumber } from "@/lib/typed-number";

const AMOUNTS = [
  ["calories", "Calories"],
  ["protein", "Protein"],
  ["carbs", "Carbs"],
  ["fat", "Fat"],
  ["fiber", "Fiber"],
] as const;

/** An amount that was none stays empty, as it was typed. */
const typedAmount = (value: number) => (value > 0 ? String(value) : "");

/** Just the numbers. `initial` is an earlier quick add, to log it again. */
export function QuickAddForm({
  initial,
  fluidUnit,
  pending,
  photoField,
  onLog,
  onPick,
}: {
  initial?: QuickAddResult;
  fluidUnit: FluidUnit;
  pending: boolean;
  photoField: ReactNode;
  /**
   * The function throws what to tell the person about a number. Absent while
   * other foods wait to be logged with it.
   */
  onLog?: (readBody: () => Record<string, unknown>) => void;
  /** Sets it aside, to be logged together with others. */
  onPick?: (quickAdd: QuickAddResult) => void;
}) {
  const [quick, setQuick] = useState({
    name:
      initial && initial.name !== "Quick add" ? initial.name.slice(0, 120) : "",
    calories: initial ? String(initial.caloriesKcal) : "",
    protein: typedAmount(initial?.proteinG ?? 0),
    carbs: typedAmount(initial?.carbsG ?? 0),
    fat: typedAmount(initial?.fatG ?? 0),
    fiber: typedAmount(initial?.fiberG ?? 0),
    volume: fluidInputValue(initial?.volumeMl ?? null, fluidUnit),
  });
  const set = (key: keyof typeof quick, value: string) =>
    setQuick((current) => ({ ...current, [key]: value }));

  const readNumbers = () => {
    const macro = (key: "protein" | "carbs" | "fat" | "fiber") =>
      optionalTypedNumber(quick[key], key, "amount") ?? 0;
    const volume = optionalTypedNumber(
      quick.volume,
      "the drink volume",
      "amount"
    );
    return {
      name: quick.name,
      caloriesKcal: requiredTypedNumber(quick.calories, "calories", "amount"),
      proteinG: macro("protein"),
      carbsG: macro("carbs"),
      fatG: macro("fat"),
      fiberG: macro("fiber"),
      volumeMl: volume ? roundMl(unitToMl(volume, fluidUnit)) : null,
    };
  };
  const readBody = () => {
    const { volumeMl, ...rest } = readNumbers();
    return { kind: "quick_add", ...rest, ...(volumeMl ? { volumeMl } : {}) };
  };
  const pick = () => {
    try {
      const { name, ...numbers } = readNumbers();
      onPick?.({ ...numbers, name: name.trim() || "Quick add" });
    } catch (error) {
      toast.error((error as Error).message);
    }
  };

  return (
    <form
      className="grid gap-2"
      onSubmit={(event) => {
        event.preventDefault();
        if (onLog) {
          onLog(readBody);
        } else {
          pick();
        }
      }}
    >
      <Input
        aria-label="Label, optional"
        onChange={(event) => set("name", event.target.value)}
        placeholder="Label, optional"
        value={quick.name}
      />
      <div className="grid grid-cols-2 gap-2">
        {AMOUNTS.map(([key, label]) => (
          <label className="space-y-1 text-sm" key={key}>
            <span className="text-muted-foreground text-xs">
              {label}
              {key === "calories" ? "" : ", g"}
            </span>
            <Input
              aria-label={label}
              inputMode="decimal"
              onChange={(event) => set(key, event.target.value)}
              value={quick[key]}
            />
          </label>
        ))}
        <label className="space-y-1 text-sm">
          <span className="text-muted-foreground text-xs">
            Drink, {fluidUnit === "fl_oz" ? "fl oz" : "ml"}
          </span>
          <Input
            aria-label={`Drink volume in ${fluidUnit === "fl_oz" ? "fl oz" : "ml"}, optional`}
            inputMode="decimal"
            onChange={(event) => set("volume", event.target.value)}
            value={quick.volume}
          />
        </label>
      </div>
      {photoField}
      <Button disabled={pending} type="submit">
        {onLog ? "Log quick add" : "Add to the others"}
      </Button>
      {onLog && onPick ? (
        <Button onClick={pick} type="button" variant="outline">
          Add another food
        </Button>
      ) : null}
    </form>
  );
}
