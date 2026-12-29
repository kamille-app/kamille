import { Check } from "lucide-react";
import { type ReactNode, useState } from "react";
import { GoalDialog } from "@/components/nutrition/GoalDialog";
import {
  estimatedDay,
  goalName,
  noEstimateText,
  shortDay,
  unitWeight,
  weightChange,
} from "@/components/nutrition/strategy-text";
import type {
  GoalProgress,
  NutritionGoal,
  PastGoal,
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
import { formatWeight, type WeightUnit } from "@/lib/fitness/weight";
import { daysBetween } from "@/lib/nutrition/calendar";

export function GoalCard({
  goal,
  progress,
  unit,
  coached,
  today,
}: {
  goal: NutritionGoal;
  progress: GoalProgress;
  unit: WeightUnit;
  coached: boolean;
  today: string;
}) {
  const [editing, setEditing] = useState(false);
  const note = noEstimateText(progress, goal.goalType, unit);
  return (
    <Card className="gap-4">
      <CardHeader>
        <CardTitle className="text-base">
          <h2>{goalName(goal.goalType, goal.targetWeightKg, unit)}</h2>
        </CardTitle>
        <CardDescription>
          Since {shortDay(progress.startedOn, today)}
        </CardDescription>
        <CardAction>
          <Button
            onClick={() => setEditing(true)}
            size="sm"
            type="button"
            variant="outline"
          >
            Edit goal
          </Button>
        </CardAction>
      </CardHeader>
      <CardContent className="space-y-4 text-sm">
        <Weights goal={goal} progress={progress} today={today} unit={unit} />
        {goal.goalType === "maintain" ? null : (
          <div className="grid grid-cols-2 gap-4">
            <Fact
              value={
                progress.weeklyChangeKg
                  ? `${weightChange(progress.weeklyChangeKg, unit)} / week`
                  : `${progress.ratePctPerWeek}% / week`
              }
            >
              planned rate
              {progress.weeklyChangeKg ? `, ${progress.ratePctPerWeek}%` : ""}
            </Fact>
            {progress.estimatedOn ? (
              <Fact
                value={`About ${estimatedDay(progress.estimatedOn, today)}`}
              >
                estimate, at the planned rate
              </Fact>
            ) : null}
          </div>
        )}
        {note ? <p className="text-muted-foreground">{note}</p> : null}
      </CardContent>
      {editing ? (
        <GoalDialog
          coached={coached}
          goal={goal}
          onClose={() => setEditing(false)}
          today={today}
          trendWeightKg={progress.trendWeightKg}
          unit={unit}
        />
      ) : null}
    </Card>
  );
}

function Fact({ value, children }: { value: string; children: ReactNode }) {
  return (
    <div>
      <p className="metric font-medium">{value}</p>
      <p className="text-muted-foreground">{children}</p>
    </div>
  );
}

/** Start, now and goal weight, over a bar when all three are there. */
function Weights({
  goal,
  progress,
  unit,
  today,
}: {
  goal: NutritionGoal;
  progress: GoalProgress;
  unit: WeightUnit;
  today: string;
}) {
  const { startWeightKg: start, trendWeightKg: now, trendOn } = progress;
  const target = goal.targetWeightKg;
  if (now === null || trendOn === null) {
    return (
      <p className="text-muted-foreground">
        Log a weigh-in to see your trend weight here.
      </p>
    );
  }
  const show = (weightKg: number) => unitWeight(weightKg, unit).toFixed(1);
  const recent = daysBetween(trendOn, today) <= 14;
  const way = goal.goalType === "lose" ? -1 : 1;
  const done =
    goal.goalType !== "maintain" &&
    start !== null &&
    target !== null &&
    (target - start) * way > 0
      ? Math.min(Math.max((now - start) / (target - start), 0), 1)
      : null;
  return (
    <div className="space-y-2">
      <div className="metric flex justify-between gap-2 text-muted-foreground">
        {start === null ? null : <span>{show(start)} start</span>}
        <span className="font-semibold text-foreground">
          {show(now)}
          {target === null ? ` ${unit}` : ""}{" "}
          {recent ? "now" : `on ${shortDay(trendOn, today)}`}
        </span>
        {target === null ? null : <span>{show(target)} goal</span>}
      </div>
      {done === null ? null : (
        <div
          aria-label="Way to your goal weight"
          aria-valuemax={100}
          aria-valuemin={0}
          aria-valuenow={Math.round(done * 100)}
          className="h-2 overflow-hidden rounded-full bg-foreground/10"
          role="progressbar"
        >
          <div
            className="h-full rounded-full bg-primary"
            style={{ width: `${done * 100}%` }}
          />
        </div>
      )}
    </div>
  );
}

function pastWeights(past: PastGoal, unit: WeightUnit): string {
  const { startWeightKg: start, endWeightKg: end } = past;
  if (start !== null && end !== null) {
    return `${formatWeight(start, unit)} to ${formatWeight(end, unit)}`;
  }
  return start === null
    ? "No weigh-ins near the start"
    : `${formatWeight(start, unit)} at the start`;
}

export function PastGoals({
  goals,
  unit,
  today,
}: {
  goals: PastGoal[];
  unit: WeightUnit;
  today: string;
}) {
  return (
    <Card className="gap-3">
      <CardHeader>
        <CardTitle className="text-base">
          <h2>Past goals</h2>
        </CardTitle>
      </CardHeader>
      <CardContent className="text-sm">
        {goals.length === 0 ? (
          <p className="text-muted-foreground">
            None yet. A goal moves here when you switch to a new one.
          </p>
        ) : (
          <ul className="divide-y">
            {goals.map((past) => (
              <li
                className="flex items-center justify-between gap-4 py-2.5 first:pt-0 last:pb-0"
                key={`${past.startedOn} ${past.endedOn}`}
              >
                <div>
                  <p>
                    {shortDay(past.startedOn, today)} to{" "}
                    {shortDay(past.endedOn, today)}
                  </p>
                  <p className="metric text-muted-foreground">
                    {pastWeights(past, unit)}
                  </p>
                </div>
                <p className="flex shrink-0 items-center gap-1.5 text-muted-foreground">
                  {goalName(past.goalType, past.targetWeightKg, unit)}
                  {past.reached ? (
                    <Check
                      aria-label="Reached"
                      className="size-4 text-primary"
                      role="img"
                    />
                  ) : null}
                </p>
              </li>
            ))}
          </ul>
        )}
      </CardContent>
    </Card>
  );
}
