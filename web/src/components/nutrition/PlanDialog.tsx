import { useState } from "react";
import {
  Choice,
  Field,
  PlanFormDialog,
} from "@/components/nutrition/PlanFormDialog";
import type {
  NutritionProfile,
  NutritionProgram,
} from "@/components/nutrition/types";
import { useSavePlan } from "@/components/nutrition/use-save-plan";
import { Input } from "@/components/ui/input";
import { requiredTypedNumber } from "@/lib/typed-number";

const MODES = [
  ["coached", "Coached"],
  ["manual", "Manual"],
] as const;
const WEEKDAYS = [
  "Sunday",
  "Monday",
  "Tuesday",
  "Wednesday",
  "Thursday",
  "Friday",
  "Saturday",
];
const AMOUNTS = [
  ["caloriesKcal", "Calories (kcal)", "calories"],
  ["proteinG", "Protein (g)", "protein"],
  ["carbsG", "Carbs (g)", "carbs"],
  ["fatG", "Fat (g)", "fat"],
] as const;
type Amount = (typeof AMOUNTS)[number][0];

export function PlanDialog({
  profile,
  program,
  today,
  onClose,
}: {
  profile: NutritionProfile;
  program: NutritionProgram;
  today: string;
  onClose: () => void;
}) {
  const [mode, setMode] = useState(program.mode);
  const [proteinLevel, setProteinLevel] = useState(program.proteinLevel);
  const [macroSplit, setMacroSplit] = useState(program.macroSplit);
  const [checkinDay, setCheckinDay] = useState(profile.checkinDayOfWeek);
  const [amounts, setAmounts] = useState(
    () =>
      Object.fromEntries(
        AMOUNTS.map(([key]) => [key, String(program.targets[key])])
      ) as Record<Amount, string>
  );

  const save = useSavePlan({
    read: () => {
      const targets =
        mode === "manual"
          ? (Object.fromEntries(
              AMOUNTS.map(([key, , what]) => [
                key,
                requiredTypedNumber(amounts[key], what, "amount"),
              ])
            ) as Record<Amount, number>)
          : undefined;
      // A program that is sent starts today, so only one that is different is.
      const changed =
        mode !== program.mode ||
        (targets
          ? AMOUNTS.some(([key]) => targets[key] !== program.targets[key])
          : proteinLevel !== program.proteinLevel ||
            macroSplit !== program.macroSplit);
      if (!changed && checkinDay === profile.checkinDayOfWeek) {
        return null;
      }
      return {
        url: "/api/nutrition/profile",
        body: {
          ...profile,
          checkinDayOfWeek: checkinDay,
          recordedOn: today,
          program: changed
            ? { mode, proteinLevel, macroSplit, targets }
            : undefined,
        },
      };
    },
    saved: "Plan updated",
    onDone: onClose,
  });

  return (
    <PlanFormDialog
      description={
        mode === "coached"
          ? "Kamille works out your targets from what you log and weigh."
          : "You set the targets, and each check-in can suggest a change."
      }
      onClose={onClose}
      onSubmit={() => save.mutate()}
      saving={save.isPending}
      submit="Save plan"
      title="Change plan"
    >
      <Choice
        label="Who sets the targets"
        onChange={setMode}
        options={MODES}
        value={mode}
      />
      {mode === "coached" ? (
        <div className="grid gap-3 sm:grid-cols-2">
          <Field htmlFor="plan-protein" label="Protein">
            <select
              className="field-control h-9 w-full px-2"
              id="plan-protein"
              onChange={(event) =>
                setProteinLevel(event.target.value as typeof proteinLevel)
              }
              value={proteinLevel}
            >
              <option value="low">Low</option>
              <option value="moderate">Moderate</option>
              <option value="high">High</option>
              <option value="extra_high">Extra high</option>
            </select>
          </Field>
          <Field htmlFor="plan-split" label="Macro split">
            <select
              className="field-control h-9 w-full px-2"
              id="plan-split"
              onChange={(event) =>
                setMacroSplit(event.target.value as typeof macroSplit)
              }
              value={macroSplit}
            >
              <option value="balanced">Balanced</option>
              <option value="low_fat">Low fat</option>
              <option value="low_carb">Low carb</option>
              <option value="keto">Keto</option>
            </select>
          </Field>
        </div>
      ) : (
        <div className="grid grid-cols-2 gap-3">
          {AMOUNTS.map(([key, label]) => (
            <Field htmlFor={`plan-${key}`} key={key} label={label}>
              <Input
                id={`plan-${key}`}
                inputMode="decimal"
                onChange={(event) =>
                  setAmounts({ ...amounts, [key]: event.target.value })
                }
                value={amounts[key]}
              />
            </Field>
          ))}
        </div>
      )}
      <Field htmlFor="plan-check-in" label="Weekly check-in">
        <select
          className="field-control h-9 w-full px-2"
          id="plan-check-in"
          onChange={(event) => setCheckinDay(Number(event.target.value))}
          value={checkinDay}
        >
          {WEEKDAYS.map((label, index) => (
            <option key={label} value={index}>
              {label}
            </option>
          ))}
        </select>
      </Field>
    </PlanFormDialog>
  );
}
