import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { LoadFailure } from "@/components/LoadFailure";
import { GoalCard, PastGoals } from "@/components/nutrition/GoalCard";
import { NutritionCharts } from "@/components/nutrition/NutritionCharts";
import { OnboardingCard } from "@/components/nutrition/OnboardingCard";
import { PlanCard } from "@/components/nutrition/PlanCard";
import { shortDay } from "@/components/nutrition/strategy-text";
import { StrategyTiles } from "@/components/nutrition/StrategyTiles";
import {
  nutritionFetch,
  type CheckInView,
  type MacroTotals,
  type ProfileResponse,
  type StrategyResponse,
} from "@/components/nutrition/types";
import { useSavePlan } from "@/components/nutrition/use-save-plan";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";

const RANGES = [
  ["30d", "30 days"],
  ["90d", "90 days"],
  ["all", "All"],
] as const;
type Range = (typeof RANGES)[number][0];
const rangeLabel = (range: Range) =>
  RANGES.find(([value]) => value === range)![1];

export function StrategyView({
  today,
  profile,
}: {
  today: string;
  profile: ProfileResponse | undefined;
}) {
  const [range, setRange] = useState<Range>("30d");
  const strategy = useQuery({
    queryKey: ["nutrition-strategy", today, range],
    enabled: Boolean(profile?.profile),
    queryFn: () =>
      nutritionFetch<StrategyResponse>(
        `/api/nutrition/strategy?today=${today}&range=${range}`
      ),
  });

  // The last range that loaded stays while another one does, or when it can't.
  // The plan above the charts is the same for every range, and taking it away
  // would close what is open there.
  const [shown, setShown] = useState<{
    range: Range;
    data: StrategyResponse;
  } | null>(null);
  if (strategy.data && strategy.data !== shown?.data) {
    setShown({ range, data: strategy.data });
  }

  if (!profile?.profile) {
    return (
      <OnboardingCard
        prefill={
          profile?.prefill ?? {
            weightKg: null,
            heightCm: null,
            weightUnit: "kg",
          }
        }
        today={today}
      />
    );
  }

  const data = strategy.data ?? shown?.data;
  if (!data) {
    return strategy.isError ? (
      <LoadFailure onRetry={strategy.refetch}>
        Couldn't load your strategy.
      </LoadFailure>
    ) : (
      <p className="text-muted-foreground text-sm">Loading strategy...</p>
    );
  }
  const { weightUnit: unit, goal, goalProgress, program } = data;
  return (
    <div className="space-y-4">
      {data.checkIn?.status === "pending" ? (
        <CheckInCard checkIn={data.checkIn} today={today} />
      ) : null}
      <div className="grid gap-4 lg:grid-cols-2">
        {program && data.profile ? (
          <PlanCard
            profile={data.profile}
            program={program}
            strategy={data}
            today={today}
          />
        ) : null}
        {goal && goalProgress ? (
          <GoalCard
            coached={program?.mode === "coached"}
            goal={goal}
            progress={goalProgress}
            today={today}
            unit={unit}
          />
        ) : null}
        {data.expenditure ? (
          <StrategyTiles
            expenditure={data.expenditure}
            trendWeightKg={goalProgress?.trendWeightKg ?? null}
            unit={unit}
          />
        ) : null}
        {goal ? (
          <PastGoals goals={data.pastGoals} today={today} unit={unit} />
        ) : null}
      </div>
      <div className="flex flex-wrap gap-2 pt-2">
        {RANGES.map(([value, label]) => (
          <Button
            key={value}
            onClick={() => setRange(value)}
            size="sm"
            type="button"
            variant={range === value ? "default" : "outline"}
          >
            {label}
          </Button>
        ))}
      </div>
      {strategy.data || !shown ? null : strategy.isError ? (
        <LoadFailure onRetry={strategy.refetch}>
          Couldn't load this range. What you see is for{" "}
          {rangeLabel(shown.range)}.
        </LoadFailure>
      ) : (
        <p className="text-muted-foreground text-sm" role="status">
          Loading {rangeLabel(range)}...
        </p>
      )}
      <NutritionCharts strategy={data} />
      {data.history.length > 0 ? (
        <Card className="gap-3">
          <CardHeader>
            <CardTitle className="text-base">
              <h2>Check-in history</h2>
            </CardTitle>
          </CardHeader>
          <CardContent className="space-y-2 text-sm">
            {data.history.map((item) => (
              <p key={item.id}>
                {shortDay(item.scheduledFor, today)}: {item.status}, expenditure{" "}
                {Math.round(item.newExpenditureKcal).toLocaleString("en-US")}{" "}
                kcal
              </p>
            ))}
          </CardContent>
        </Card>
      ) : null}
    </div>
  );
}

function CheckInCard({
  checkIn,
  today,
}: {
  checkIn: CheckInView;
  today: string;
}) {
  const decide = useSavePlan({
    read: (decision: "accepted" | "kept") => ({
      url: `/api/nutrition/check-ins?today=${today}`,
      method: "POST",
      body: { id: checkIn.id, decision },
    }),
    saved: "Check-in saved",
  });
  return (
    <Card className="gap-4 outline-2 outline-primary">
      <CardHeader>
        <CardTitle className="text-base">
          <h2>Your weekly check-in is ready</h2>
        </CardTitle>
      </CardHeader>
      <CardContent className="space-y-3 text-sm">
        <p>
          {checkIn.adherenceLoggedDays} complete days and{" "}
          {checkIn.adherenceWeighInDays} weigh-ins. Expenditure{" "}
          {Math.round(checkIn.previousExpenditureKcal)} →{" "}
          {Math.round(checkIn.newExpenditureKcal)} kcal.
        </p>
        {checkIn.recommendHold ? (
          <p className="text-muted-foreground">
            Logging is thin this week, so the suggestion is to keep your current
            targets.
          </p>
        ) : null}
        <TargetCompare
          current={checkIn.previousTargets}
          proposed={checkIn.proposedTargets}
        />
        <div className="flex flex-wrap gap-2">
          <Button
            disabled={decide.isPending}
            onClick={() => decide.mutate("accepted")}
            type="button"
          >
            Accept
          </Button>
          <Button
            disabled={decide.isPending}
            onClick={() => decide.mutate("kept")}
            type="button"
            variant="outline"
          >
            Keep current
          </Button>
        </div>
      </CardContent>
    </Card>
  );
}

function TargetCompare({
  current,
  proposed,
}: {
  current: MacroTotals | null;
  proposed: MacroTotals | null;
}) {
  if (!current || !proposed) {
    return null;
  }
  return (
    <p>
      <TargetText macros={current} /> → <TargetText macros={proposed} />
    </p>
  );
}

/** "2050 kcal (140 P / 215 C / 68 F)"; a line break never splits an amount. */
function TargetText({ macros }: { macros: MacroTotals }) {
  return (
    <>
      <span className="whitespace-nowrap">
        {Math.round(macros.caloriesKcal)} kcal
      </span>{" "}
      <span className="whitespace-nowrap">
        ({Math.round(macros.proteinG)} P / {Math.round(macros.carbsG)} C /{" "}
        {Math.round(macros.fatG)} F)
      </span>
    </>
  );
}
