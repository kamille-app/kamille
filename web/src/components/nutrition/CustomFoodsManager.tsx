import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { toast } from "sonner";
import { LoadFailure } from "@/components/LoadFailure";
import { nutritionFetch, type FoodResult } from "@/components/nutrition/types";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { UnitsNotice } from "@/components/fitness/UnitsNotice";
import { useEntryUnits } from "@/lib/fitness/use-fitness-preferences";
import {
  fluidInputValue,
  fluidUnitFor,
  formatFluid,
  unitToMl,
  volumeForGrams,
} from "@/lib/nutrition/fluid";
import { optionalTypedNumber, requiredTypedNumber } from "@/lib/typed-number";

type Draft = {
  name: string;
  brand: string;
  barcode: string;
  basis: "per_100g" | "per_serving";
  servingLabel: string;
  servingGrams: string;
  caloriesKcal: string;
  proteinG: string;
  carbsG: string;
  fatG: string;
  fiberG: string;
  /** One serving's volume for a drink, in the person's unit. */
  volume: string;
};

const EMPTY: Draft = {
  name: "",
  brand: "",
  barcode: "",
  basis: "per_serving",
  servingLabel: "1 serving",
  servingGrams: "100",
  caloriesKcal: "",
  proteinG: "",
  carbsG: "",
  fatG: "",
  fiberG: "0",
  volume: "",
};

export function CustomFoodsManager() {
  const queryClient = useQueryClient();
  const [draft, setDraft] = useState<Draft>(EMPTY);
  const [editing, setEditing] = useState<string | null>(null);
  // No volume is typed or shown until they are known: "12" could be fl oz or
  // ml.
  const { units, lock } = useEntryUnits();
  const unit = fluidUnitFor(units?.weight ?? "kg");
  const unitWord = unit === "fl_oz" ? "fl oz" : "ml";
  const foods = useQuery({
    queryKey: ["nutrition-custom-foods"],
    queryFn: () =>
      nutritionFetch<{ foods: FoodResult[] }>("/api/nutrition/foods/custom"),
  });

  const save = useMutation({
    mutationFn: async () => {
      const macro = (key: "proteinG" | "carbsG" | "fatG" | "fiberG") =>
        optionalTypedNumber(draft[key], key.slice(0, -1), "amount") ?? 0;
      const volume = optionalTypedNumber(
        draft.volume,
        "the drink volume",
        "amount"
      );
      const savedGrams = foods.data?.foods.find((food) => food.id === editing)
        ?.servings[0]?.gramWeight;
      const body = {
        name: draft.name,
        brand: draft.brand,
        barcode: draft.barcode.trim() === "" ? null : draft.barcode.trim(),
        basis: draft.basis,
        servingLabel: draft.servingLabel,
        servingGrams:
          // A stored serving can have three decimals: "28.349" as it was put
          // in the field is clear.
          savedGrams !== undefined && draft.servingGrams === String(savedGrams)
            ? savedGrams
            : requiredTypedNumber(draft.servingGrams, "grams", "amount"),
        caloriesKcal: requiredTypedNumber(
          draft.caloriesKcal,
          "calories",
          "amount"
        ),
        proteinG: macro("proteinG"),
        carbsG: macro("carbsG"),
        fatG: macro("fatG"),
        fiberG: macro("fiberG"),
        servingVolumeMl: volume
          ? Math.round(unitToMl(volume, unit) * 10) / 10
          : null,
      };
      const url = editing
        ? `/api/nutrition/foods/custom/${editing}`
        : "/api/nutrition/foods/custom";
      return nutritionFetch(url, {
        method: editing ? "PATCH" : "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body),
      });
    },
    onSuccess: async () => {
      setDraft(EMPTY);
      setEditing(null);
      await queryClient.invalidateQueries({
        queryKey: ["nutrition-custom-foods"],
      });
      toast.success(editing ? "Food updated" : "Food created");
    },
    onError: (error: Error) => toast.error(error.message),
  });

  const remove = useMutation({
    mutationFn: (id: string) =>
      nutritionFetch(`/api/nutrition/foods/custom/${id}`, { method: "DELETE" }),
    onSuccess: async () => {
      await queryClient.invalidateQueries({
        queryKey: ["nutrition-custom-foods"],
      });
      toast.success("Food deleted");
    },
    onError: (error: Error) => toast.error(error.message),
  });

  return (
    <div className="space-y-4">
      <form
        className="surface-content grid gap-2 rounded-2xl p-4 sm:grid-cols-2"
        onSubmit={(event) => {
          event.preventDefault();
          save.mutate();
        }}
      >
        {(
          [
            ["name", "Name"],
            ["brand", "Brand"],
            ["barcode", "Barcode"],
            ["servingLabel", "Serving label"],
            ["servingGrams", "Grams"],
            ["caloriesKcal", "Calories"],
            ["proteinG", "Protein"],
            ["carbsG", "Carbs"],
            ["fatG", "Fat"],
            ["fiberG", "Fiber"],
          ] as const
        ).map(([key, label]) => (
          <label className="space-y-1 text-sm" key={key}>
            {label}
            <Input
              onChange={(event) =>
                setDraft((current) => ({
                  ...current,
                  [key]: event.target.value,
                }))
              }
              value={draft[key]}
            />
          </label>
        ))}
        <label className="space-y-1 text-sm">
          Basis
          <select
            className="field-control h-9 w-full px-2"
            onChange={(event) =>
              setDraft((current) => ({
                ...current,
                basis: event.target.value as Draft["basis"],
              }))
            }
            value={draft.basis}
          >
            <option value="per_serving">Per serving</option>
            <option value="per_100g">Per 100 g</option>
          </select>
        </label>
        <label className="space-y-1 text-sm">
          Drink volume per serving{units ? ` (${unitWord})` : ""}, for drinks
          <Input
            disabled={!units}
            inputMode="decimal"
            onChange={(event) => {
              lock();
              setDraft((current) => ({
                ...current,
                volume: event.target.value,
              }));
            }}
            placeholder="Leave empty for food"
            value={draft.volume}
          />
        </label>
        {units ? null : (
          <div className="sm:col-span-2">
            <UnitsNotice so=", so drink volumes can't be entered yet" />
          </div>
        )}
        <div className="flex gap-2">
          <Button disabled={save.isPending} type="submit">
            {editing ? "Update food" : "Create food"}
          </Button>
          {editing ? (
            <Button
              onClick={() => {
                setEditing(null);
                setDraft(EMPTY);
              }}
              type="button"
              variant="outline"
            >
              Cancel
            </Button>
          ) : null}
        </div>
      </form>
      {foods.isError && !foods.data ? (
        <LoadFailure onRetry={foods.refetch}>
          Couldn't load your foods.
        </LoadFailure>
      ) : null}
      <ul className="space-y-2">
        {foods.data?.foods.map((food) => (
          <li
            className="surface-content flex items-center justify-between gap-3 rounded-2xl px-3 py-2"
            key={food.id}
          >
            <div>
              <p className="font-medium">{food.name}</p>
              <p className="text-muted-foreground text-sm">
                {Math.round(food.caloriesKcal)} kcal / 100 g
                {units && servingVolume(food) != null
                  ? ` · ${formatFluid(servingVolume(food) ?? 0, unit)} per ${food.servings[0]?.label ?? "serving"}`
                  : ""}
              </p>
            </div>
            <div className="flex gap-2">
              <Button
                // Its volume would be shown empty, and saved so.
                disabled={!units && servingVolume(food) != null}
                onClick={() => {
                  if (!food.id) {
                    return;
                  }
                  lock();
                  setEditing(food.id);
                  const serving = food.servings[0];
                  setDraft({
                    name: food.name,
                    brand: food.brand ?? "",
                    barcode: food.barcode ?? "",
                    basis: "per_100g",
                    servingLabel: serving?.label ?? "100 g",
                    servingGrams: String(serving?.gramWeight ?? 100),
                    caloriesKcal: String(food.caloriesKcal),
                    proteinG: String(food.proteinG),
                    carbsG: String(food.carbsG),
                    fatG: String(food.fatG),
                    fiberG: String(food.fiberG),
                    volume: fluidInputValue(servingVolume(food), unit),
                  });
                }}
                size="sm"
                type="button"
                variant="outline"
              >
                Edit
              </Button>
              <Button
                onClick={() => {
                  if (food.id) {
                    remove.mutate(food.id);
                  }
                }}
                size="sm"
                type="button"
                variant="ghost"
              >
                Delete
              </Button>
            </div>
          </li>
        ))}
      </ul>
    </div>
  );
}

/** One default serving's volume, for a drink. */
function servingVolume(food: FoodResult): number | null {
  return volumeForGrams(
    food.servings[0]?.gramWeight ?? null,
    food.fluidMlPer100g
  );
}
