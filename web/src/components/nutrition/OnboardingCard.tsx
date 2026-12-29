import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  nutritionFetch,
  type ProfileResponse,
} from "@/components/nutrition/types";
import { kgToLbs, lbsToKg } from "@/lib/fitness/weight";
import { optionalTypedNumber, requiredTypedNumber } from "@/lib/typed-number";

const ACTIVITIES = [
  ["sedentary", "Sedentary"],
  ["light", "Light"],
  ["moderate", "Moderate"],
  ["active", "Active"],
  ["very_active", "Very active"],
] as const;

const WEEKDAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

export function OnboardingCard({
  prefill,
  today,
}: {
  prefill: ProfileResponse["prefill"];
  today: string;
}) {
  const queryClient = useQueryClient();
  const unit = prefill.weightUnit;
  const [sex, setSex] = useState<"female" | "male">("female");
  const [birthYear, setBirthYear] = useState("1990");
  const [height, setHeight] = useState(() => {
    if (prefill.heightCm == null) {
      return "";
    }
    return unit === "lbs"
      ? (prefill.heightCm / 2.54).toFixed(1)
      : String(prefill.heightCm);
  });
  const [weight, setWeight] = useState(() => {
    if (prefill.weightKg == null) {
      return "";
    }
    const display =
      unit === "lbs" ? kgToLbs(prefill.weightKg) : prefill.weightKg;
    return display == null ? "" : display.toFixed(1);
  });
  const [activityLevel, setActivityLevel] =
    useState<(typeof ACTIVITIES)[number][0]>("moderate");
  const [initialExpenditure, setInitialExpenditure] = useState("");
  const [goalType, setGoalType] = useState<"lose" | "maintain" | "gain">(
    "maintain"
  );
  const [rate, setRate] = useState("0.5");
  const [mode, setMode] = useState<"coached" | "manual">("coached");
  const [proteinLevel, setProteinLevel] = useState("moderate");
  const [macroSplit, setMacroSplit] = useState("balanced");
  const [calories, setCalories] = useState("2000");
  const [protein, setProtein] = useState("140");
  const [carbs, setCarbs] = useState("200");
  const [fat, setFat] = useState("65");
  const [checkinDay, setCheckinDay] = useState("1");

  const save = useMutation({
    mutationFn: async () => {
      const heightNumber = requiredTypedNumber(height, "your height");
      const weightNumber = requiredTypedNumber(weight, "your weight");
      const heightCm = unit === "lbs" ? heightNumber * 2.54 : heightNumber;
      const weightKg = unit === "lbs" ? lbsToKg(weightNumber) : weightNumber;
      if (!Number.isFinite(heightCm) || heightCm < 50) {
        throw new Error("Enter your height");
      }
      if (weightKg == null || !Number.isFinite(weightKg) || weightKg < 20) {
        throw new Error("Enter your weight");
      }
      return nutritionFetch<ProfileResponse>("/api/nutrition/profile", {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          sex,
          birthYear: requiredTypedNumber(birthYear, "your birth year"),
          heightCm,
          activityLevel,
          initialExpenditureKcal: optionalTypedNumber(
            initialExpenditure,
            "the starting expenditure",
            "amount"
          ),
          checkinDayOfWeek: Number(checkinDay),
          currentWeightKg: weightKg,
          recordedOn: today,
          goal: {
            goalType,
            ratePctPerWeek:
              goalType === "maintain"
                ? 0
                : requiredTypedNumber(rate, "a weekly rate"),
          },
          program: {
            mode,
            proteinLevel,
            macroSplit,
            targets:
              mode === "manual"
                ? {
                    caloriesKcal: requiredTypedNumber(
                      calories,
                      "calories",
                      "amount"
                    ),
                    proteinG: requiredTypedNumber(protein, "protein", "amount"),
                    carbsG: requiredTypedNumber(carbs, "carbs", "amount"),
                    fatG: requiredTypedNumber(fat, "fat", "amount"),
                  }
                : undefined,
          },
        }),
      });
    },
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: ["nutrition-profile"] });
      await queryClient.invalidateQueries({ queryKey: ["nutrition-day"] });
      await queryClient.invalidateQueries({ queryKey: ["nutrition-strategy"] });
      await queryClient.invalidateQueries({ queryKey: ["fitness-progress"] });
      toast.success("Nutrition setup saved");
    },
    onError: (error: Error) => toast.error(error.message),
  });

  return (
    <form
      className="surface-content space-y-4 rounded-2xl p-4"
      onSubmit={(event) => {
        event.preventDefault();
        save.mutate();
      }}
    >
      <div>
        <h2 className="font-semibold text-lg">Set up nutrition</h2>
        <p className="text-muted-foreground text-sm">
          A starting expenditure comes from your body size. It adapts after you
          log food and weigh-ins.
        </p>
      </div>
      <div className="grid gap-3 sm:grid-cols-2">
        <label className="space-y-1 text-sm">
          <span>Sex</span>
          <select
            className="field-control h-9 w-full px-2"
            onChange={(event) =>
              setSex(event.target.value as "female" | "male")
            }
            value={sex}
          >
            <option value="female">Female</option>
            <option value="male">Male</option>
          </select>
        </label>
        <label className="space-y-1 text-sm">
          <span>Birth year</span>
          <Input
            inputMode="numeric"
            onChange={(event) => setBirthYear(event.target.value)}
            value={birthYear}
          />
        </label>
        <label className="space-y-1 text-sm">
          <span>Height ({unit === "lbs" ? "in" : "cm"})</span>
          <Input
            inputMode="decimal"
            onChange={(event) => setHeight(event.target.value)}
            value={height}
          />
        </label>
        <label className="space-y-1 text-sm">
          <span>Weight ({unit})</span>
          <Input
            inputMode="decimal"
            onChange={(event) => setWeight(event.target.value)}
            value={weight}
          />
        </label>
      </div>
      <div className="flex flex-wrap gap-2">
        {ACTIVITIES.map(([value, label]) => (
          <Button
            key={value}
            onClick={() => setActivityLevel(value)}
            size="sm"
            type="button"
            variant={activityLevel === value ? "default" : "outline"}
          >
            {label}
          </Button>
        ))}
      </div>
      <label className="block space-y-1 text-sm">
        <span>Starting expenditure, optional</span>
        <Input
          inputMode="numeric"
          onChange={(event) => setInitialExpenditure(event.target.value)}
          placeholder="Leave blank to estimate"
          value={initialExpenditure}
        />
      </label>
      <div className="flex flex-wrap gap-2">
        {(["lose", "maintain", "gain"] as const).map((value) => (
          <Button
            key={value}
            onClick={() => setGoalType(value)}
            size="sm"
            type="button"
            variant={goalType === value ? "default" : "outline"}
          >
            {value}
          </Button>
        ))}
      </div>
      {goalType !== "maintain" ? (
        <label className="block space-y-1 text-sm">
          <span>Weekly rate (% of body weight)</span>
          <Input
            inputMode="decimal"
            onChange={(event) => setRate(event.target.value)}
            value={rate}
          />
        </label>
      ) : null}
      <div className="flex flex-wrap gap-2">
        <Button
          onClick={() => setMode("coached")}
          size="sm"
          type="button"
          variant={mode === "coached" ? "default" : "outline"}
        >
          Coached
        </Button>
        <Button
          onClick={() => setMode("manual")}
          size="sm"
          type="button"
          variant={mode === "manual" ? "default" : "outline"}
        >
          Manual
        </Button>
      </div>
      <div className="grid gap-3 sm:grid-cols-2">
        <label className="space-y-1 text-sm">
          <span>Protein</span>
          <select
            className="field-control h-9 w-full px-2"
            onChange={(event) => setProteinLevel(event.target.value)}
            value={proteinLevel}
          >
            <option value="low">Low</option>
            <option value="moderate">Moderate</option>
            <option value="high">High</option>
            <option value="extra_high">Extra high</option>
          </select>
        </label>
        <label className="space-y-1 text-sm">
          <span>Macro split</span>
          <select
            className="field-control h-9 w-full px-2"
            onChange={(event) => setMacroSplit(event.target.value)}
            value={macroSplit}
          >
            <option value="balanced">Balanced</option>
            <option value="low_fat">Low fat</option>
            <option value="low_carb">Low carb</option>
            <option value="keto">Keto</option>
          </select>
        </label>
      </div>
      {mode === "manual" ? (
        <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
          <Label className="space-y-1">
            Calories
            <Input
              onChange={(event) => setCalories(event.target.value)}
              value={calories}
            />
          </Label>
          <Label className="space-y-1">
            Protein
            <Input
              onChange={(event) => setProtein(event.target.value)}
              value={protein}
            />
          </Label>
          <Label className="space-y-1">
            Carbs
            <Input
              onChange={(event) => setCarbs(event.target.value)}
              value={carbs}
            />
          </Label>
          <Label className="space-y-1">
            Fat
            <Input
              onChange={(event) => setFat(event.target.value)}
              value={fat}
            />
          </Label>
        </div>
      ) : null}
      <label className="block space-y-1 text-sm">
        <span className="block">Weekly check-in</span>
        <select
          className="field-control h-9 w-full px-2 sm:max-w-xs"
          onChange={(event) => setCheckinDay(event.target.value)}
          value={checkinDay}
        >
          {WEEKDAYS.map((label, index) => (
            <option key={label} value={index}>
              {label}
            </option>
          ))}
        </select>
      </label>
      <Button disabled={save.isPending} type="submit">
        {save.isPending ? "Saving..." : "Start tracking"}
      </Button>
    </form>
  );
}
