import { useState } from "react";
import { PlanDialog } from "@/components/nutrition/PlanDialog";
import {
  checkInData,
  checkInDay,
  shortDay,
} from "@/components/nutrition/strategy-text";
import type {
  NutritionProgram,
  StrategyResponse,
} from "@/components/nutrition/types";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";

const PROTEIN = {
  low: "low protein",
  moderate: "moderate protein",
  high: "high protein",
  extra_high: "extra high protein",
} as const;
const SPLIT = {
  balanced: null,
  low_fat: "low fat",
  low_carb: "low carb",
  keto: "keto",
} as const;

const TARGETS = [
  ["caloriesKcal", "", "kcal", "--macro-calories"],
  ["proteinG", " g", "protein", "--macro-protein"],
  ["carbsG", " g", "carbs", "--macro-carbs"],
  ["fatG", " g", "fat", "--macro-fat"],
] as const;

/** Protein and split only shape coached targets. */
function programText(program: NutritionProgram, today: string): string {
  return [
    ...(program.mode === "coached"
      ? ["Coached", PROTEIN[program.proteinLevel], SPLIT[program.macroSplit]]
      : ["Manual"]),
    `targets set ${shortDay(program.effectiveFrom, today)}`,
  ]
    .filter(Boolean)
    .join(" · ");
}

export function PlanCard({
  strategy,
  program,
  profile,
  today,
}: {
  strategy: StrategyResponse;
  program: NutritionProgram;
  profile: NonNullable<StrategyResponse["profile"]>;
  today: string;
}) {
  const [changing, setChanging] = useState(false);
  const { nextCheckInOn, expenditure } = strategy;
  return (
    <Card className="gap-4">
      <CardHeader>
        <CardTitle className="text-base">
          <h2>Your plan</h2>
        </CardTitle>
        <CardDescription>{programText(program, today)}</CardDescription>
        <CardAction>
          <Button
            onClick={() => setChanging(true)}
            size="sm"
            type="button"
            variant="outline"
          >
            Change
          </Button>
        </CardAction>
      </CardHeader>
      <CardContent className="space-y-4">
        <ul aria-label="Daily targets" className="grid grid-cols-4 gap-2">
          {TARGETS.map(([key, unit, label, color]) => (
            <li
              className="rounded-xl px-1 py-2.5 text-center"
              key={key}
              style={{
                backgroundColor: `color-mix(in oklab, var(${color}) 10%, transparent)`,
              }}
            >
              <span
                className="metric block font-semibold text-lg leading-tight"
                style={{ color: `var(${color})` }}
              >
                {Math.round(program.targets[key]).toLocaleString("en-US")}
                {unit}
              </span>
              <span className="block text-muted-foreground text-xs">
                {label}
              </span>
            </li>
          ))}
        </ul>
        {nextCheckInOn ? (
          <div className="border-t pt-4 text-sm">
            <p className="font-medium">
              Next check-in: {checkInDay(nextCheckInOn, today)}
            </p>
            {expenditure ? (
              <p className="text-muted-foreground">
                {checkInData(expenditure)}
              </p>
            ) : null}
          </div>
        ) : null}
      </CardContent>
      {changing ? (
        <PlanDialog
          onClose={() => setChanging(false)}
          profile={profile}
          program={program}
          today={today}
        />
      ) : null}
    </Card>
  );
}
