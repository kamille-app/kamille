import { useState } from "react";
import {
  Choice,
  Field,
  PlanFormDialog,
} from "@/components/nutrition/PlanFormDialog";
import { goalWeight, unitWeight } from "@/components/nutrition/strategy-text";
import type { NutritionGoal } from "@/components/nutrition/types";
import { useSavePlan } from "@/components/nutrition/use-save-plan";
import { Input } from "@/components/ui/input";
import { formatWeight, lbsToKg, type WeightUnit } from "@/lib/fitness/weight";
import {
  boundedWeeklyRate,
  MAX_GAIN_PCT_PER_WEEK,
  MAX_LOSS_PCT_PER_WEEK,
} from "@/lib/nutrition/coaching";
import {
  optionalTypedNumber,
  readTypedNumber,
  requiredTypedNumber,
} from "@/lib/typed-number";

const GOALS = [
  ["lose", "Lose"],
  ["maintain", "Maintain"],
  ["gain", "Gain"],
] as const;
const MAX_RATE = {
  lose: MAX_LOSS_PCT_PER_WEEK,
  maintain: 0,
  gain: MAX_GAIN_PCT_PER_WEEK,
};
/** Where the rate starts for a goal that had none. */
const FIRST_RATE = { lose: "0.5", maintain: "0", gain: "0.25" };

export function GoalDialog({
  goal,
  trendWeightKg,
  unit,
  coached,
  today,
  onClose,
}: {
  goal: NutritionGoal;
  trendWeightKg: number | null;
  unit: WeightUnit;
  coached: boolean;
  today: string;
  onClose: () => void;
}) {
  const storedWeight =
    goal.targetWeightKg === null
      ? ""
      : String(Number(unitWeight(goal.targetWeightKg, unit).toFixed(1)));
  const storedRate = goal.ratePctPerWeek > 0 ? String(goal.ratePctPerWeek) : "";
  const [goalType, setGoalType] = useState(goal.goalType);
  const [weight, setWeight] = useState(storedWeight);
  const [rate, setRate] = useState(storedRate || FIRST_RATE[goal.goalType]);

  // A goal weight and a rate belong to the way they were set for.
  const choose = (next: typeof goalType) => {
    setGoalType(next);
    setWeight(next === goal.goalType ? storedWeight : "");
    setRate(
      next === goal.goalType && storedRate ? storedRate : FIRST_RATE[next]
    );
  };

  const readWeight = (): number | null => {
    if (goalType === goal.goalType && weight === storedWeight) {
      return goal.targetWeightKg;
    }
    const typed = optionalTypedNumber(weight, "a goal weight");
    const kilograms = unit === "lbs" ? lbsToKg(typed) : typed;
    if (kilograms === null) {
      return null;
    }
    if (kilograms < 20 || kilograms > 400) {
      throw new Error(
        `Enter a goal weight from ${goalWeight(20, unit)} to ${goalWeight(400, unit)}`
      );
    }
    if (
      trendWeightKg !== null &&
      (goalType === "lose"
        ? kilograms >= trendWeightKg
        : kilograms <= trendWeightKg)
    ) {
      throw new Error(
        `To ${goalType}, enter a goal weight ${goalType === "lose" ? "below" : "above"} your trend weight of ${formatWeight(trendWeightKg, unit)}`
      );
    }
    return kilograms;
  };

  const save = useSavePlan({
    read: () => {
      const targetWeightKg =
        goalType === "maintain"
          ? goal.goalType === "maintain"
            ? goal.targetWeightKg
            : null
          : readWeight();
      const ratePctPerWeek =
        goalType === "maintain"
          ? 0
          : requiredTypedNumber(rate, "a weekly rate");
      if (goalType !== "maintain" && ratePctPerWeek === 0) {
        throw new Error("Enter a weekly rate above 0");
      }
      if (
        goalType === goal.goalType &&
        ratePctPerWeek === goal.ratePctPerWeek &&
        targetWeightKg === goal.targetWeightKg
      ) {
        return null;
      }
      return {
        url: `/api/nutrition/goals?today=${today}`,
        body: { goalType, ratePctPerWeek, targetWeightKg },
      };
    },
    saved: "Goal saved",
    onDone: onClose,
  });

  const typedRate = readTypedNumber(rate) ?? 0;
  const usedRate = boundedWeeklyRate(goalType, typedRate);
  const newTargets =
    goalType !== goal.goalType ||
    (goalType !== "maintain" && typedRate !== goal.ratePctPerWeek);

  return (
    <PlanFormDialog
      description="What you're working toward, and how fast."
      onClose={onClose}
      onSubmit={() => save.mutate()}
      saving={save.isPending}
      submit="Save goal"
      title="Edit goal"
    >
      <Choice label="Goal" onChange={choose} options={GOALS} value={goalType} />
      {goalType === "maintain" ? null : (
        <div className="grid gap-3 sm:grid-cols-2">
          <Field
            help={
              trendWeightKg === null
                ? "Optional"
                : `Optional. Your trend weight is ${formatWeight(trendWeightKg, unit)}.`
            }
            htmlFor="goal-weight"
            label={`Goal weight (${unit})`}
          >
            <Input
              id="goal-weight"
              inputMode="decimal"
              onChange={(event) => setWeight(event.target.value)}
              value={weight}
            />
          </Field>
          <Field
            help={
              typedRate > MAX_RATE[goalType]
                ? `Kamille uses at most ${MAX_RATE[goalType]}% to ${goalType}.`
                : trendWeightKg !== null && usedRate > 0
                  ? `About ${formatWeight((trendWeightKg * usedRate) / 100, unit)} a week`
                  : `At most ${MAX_RATE[goalType]}%`
            }
            htmlFor="goal-rate"
            label="Weekly rate (% of body weight)"
          >
            <Input
              id="goal-rate"
              inputMode="decimal"
              onChange={(event) => setRate(event.target.value)}
              value={rate}
            />
          </Field>
        </div>
      )}
      {newTargets ? (
        <p className="text-muted-foreground text-sm">
          {coached
            ? "Saving works out new targets from today."
            : "Your manual targets stay as they are. Your next check-in can suggest new ones."}
        </p>
      ) : null}
    </PlanFormDialog>
  );
}
