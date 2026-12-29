import { Link } from "@tanstack/react-router";
import { ArrowLeft } from "lucide-react";
import { useMemo, useState } from "react";
import { AnalyticsTimeSeries } from "@/components/analytics/charts/time-series-chart";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { ClientOnly } from "@/lib/analytics/client-only";
import { formatAppDate } from "@/lib/datetime";
import type {
  ExerciseDetail,
  ExerciseRecordHit,
} from "@/lib/fitness/exercise-records";
import { useFitnessPreferences } from "@/lib/fitness/use-fitness-preferences";
import {
  formatVolume,
  formatWeight,
  kgToLbs,
  type WeightUnit,
} from "@/lib/fitness/weight";

type ExerciseHistoryProps = {
  exercise: ExerciseDetail;
};

type ChartMetric = "volume" | "oneRepMax" | "heaviest";

const CHART_METRICS: Array<{
  value: ChartMetric;
  label: string;
  title: string;
  yLabel: string;
  empty: string;
}> = [
  {
    value: "volume",
    label: "Set volume",
    title: "Set volume",
    yLabel: "Volume",
    empty: "No weighted volume yet.",
  },
  {
    value: "oneRepMax",
    label: "1RM",
    title: "Estimated 1RM",
    yLabel: "1RM",
    empty: "No estimated 1RM yet.",
  },
  {
    value: "heaviest",
    label: "Heaviest weight",
    title: "Heaviest weight",
    yLabel: "Weight",
    empty: "No weighted sets yet.",
  },
];

export function ExerciseHistory({ exercise }: ExerciseHistoryProps) {
  const { data: preferences } = useFitnessPreferences();
  const weightUnit = preferences?.fitnessWeightUnit ?? "kg";
  const [metric, setMetric] = useState<ChartMetric>("volume");
  const selected =
    CHART_METRICS.find((option) => option.value === metric) ?? CHART_METRICS[0];
  const chartRows = useMemo(
    () =>
      chartRowsFor(
        exercise.volumeSeries.flatMap((point) => {
          const valueKg = metricValueKg(point, metric);
          if (valueKg == null) {
            return [];
          }
          return [
            {
              performedAt: point.performedAt,
              valueKg: displayVolume(valueKg, weightUnit),
            },
          ];
        })
      ),
    [exercise.volumeSeries, metric, weightUnit]
  );
  const hasChartData =
    metric === "volume"
      ? exercise.volumeSeries.some((point) => point.volumeKg > 0)
      : chartRows.length > 0;

  return (
    <div className="flex min-w-0 flex-1 flex-col gap-6">
      <div className="grid grid-cols-[auto_minmax(0,1fr)] items-center gap-3 lg:grid-cols-1">
        <Link
          aria-label="Back to exercises"
          className="flex size-10 shrink-0 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-muted hover:text-foreground lg:hidden"
          search={{ tab: "exercises" }}
          to="/dashboard/fitness"
        >
          <ArrowLeft className="h-5 w-5" />
        </Link>
        <h1 className="break-words font-bold text-2xl">{exercise.name}</h1>
      </div>

      <div className="grid gap-3 sm:grid-cols-3">
        <RecordCard
          hit={exercise.estimatedOneRepMax}
          label="Estimated 1RM"
          unit={weightUnit}
          value={formatWeight(
            exercise.estimatedOneRepMax?.valueKg ?? null,
            weightUnit
          )}
        />
        <RecordCard
          hit={exercise.heaviestWeight}
          label="Heaviest weight"
          unit={weightUnit}
          value={formatWeight(
            exercise.heaviestWeight?.valueKg ?? null,
            weightUnit
          )}
        />
        <RecordCard
          hit={exercise.bestSetVolume}
          label="Best set volume"
          unit={weightUnit}
          value={formatVolume(
            exercise.bestSetVolume?.valueKg ?? null,
            weightUnit
          )}
        />
      </div>

      <Card>
        <CardHeader className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
          <CardTitle>{selected.title}</CardTitle>
          <ToggleGroup
            aria-label="Chart metric"
            className="w-full sm:w-auto"
            onValueChange={(value) => {
              if (isChartMetric(value)) {
                setMetric(value);
              }
            }}
            type="single"
            value={metric}
            variant="outline"
          >
            {CHART_METRICS.map((option) => (
              <ToggleGroupItem
                className="min-h-11 flex-auto px-2 sm:flex-none sm:px-3"
                key={option.value}
                value={option.value}
              >
                {option.label}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
        </CardHeader>
        <CardContent>
          {hasChartData ? (
            <div className="min-h-[300px]">
              <ClientOnly>
                <AnalyticsTimeSeries
                  ariaLabel={`${selected.title} for ${exercise.name}`}
                  key={metric}
                  rows={chartRows}
                  variant="area"
                  yLabel={`${selected.yLabel} (${weightUnit})`}
                />
              </ClientOnly>
            </div>
          ) : (
            <p className="text-muted-foreground text-sm">{selected.empty}</p>
          )}
        </CardContent>
      </Card>

      <section className="min-w-0 space-y-3">
        <h2 className="font-semibold text-lg">Recent workouts</h2>
        <ul className="table-surface divide-y">
          {exercise.workouts.map((workout) => (
            <li key={workout.id}>
              <Link
                className="flex flex-col gap-1 px-4 py-3 -outline-offset-2 transition-colors hover:bg-muted/40 sm:flex-row sm:items-center sm:justify-between"
                params={{ id: workout.id }}
                to="/dashboard/fitness/workouts/$id"
              >
                <span className="min-w-0">
                  <span className="block truncate font-medium">
                    {workout.title || "Workout"}
                  </span>
                  <span className="block text-muted-foreground text-sm">
                    {formatAppDate(workout.performedAt) ?? "Unknown date"}
                  </span>
                </span>
                <span className="text-sm tabular-nums">
                  {formatVolume(workout.volumeKg, weightUnit)} ·{" "}
                  {workout.setCount} {workout.setCount === 1 ? "set" : "sets"}
                </span>
              </Link>
            </li>
          ))}
        </ul>
      </section>
    </div>
  );
}

function RecordCard({
  label,
  hit,
  unit,
  value,
}: {
  label: string;
  hit: ExerciseRecordHit | null;
  unit: WeightUnit;
  value: string;
}) {
  const card = (
    <Card className="h-full gap-3 py-4">
      <CardHeader className="px-4">
        <CardTitle className="font-medium text-muted-foreground text-sm">
          {label}
        </CardTitle>
      </CardHeader>
      <CardContent className="px-4">
        <p className="font-semibold text-2xl tabular-nums">{value}</p>
        <p className="mt-1 text-muted-foreground text-sm">
          {hit ? recordSetLabel(hit, unit) : "No set yet"}
        </p>
      </CardContent>
    </Card>
  );

  if (!hit) {
    return card;
  }

  return (
    <Link
      className="block rounded-xl focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
      params={{ id: hit.activityId }}
      to="/dashboard/fitness/workouts/$id"
    >
      {card}
    </Link>
  );
}

function recordSetLabel(hit: ExerciseRecordHit, unit: WeightUnit): string {
  const date = formatAppDate(hit.performedAt) ?? "Unknown date";
  if (hit.reps == null) {
    return date;
  }
  return `${formatWeight(hit.weightKg, unit)} × ${hit.reps} · ${date}`;
}

function isChartMetric(value: string): value is ChartMetric {
  return CHART_METRICS.some((option) => option.value === value);
}

function metricValueKg(
  point: ExerciseDetail["volumeSeries"][number],
  metric: ChartMetric
): number | null {
  if (metric === "oneRepMax") {
    return point.estimatedOneRepMaxKg;
  }
  if (metric === "heaviest") {
    return point.heaviestWeightKg;
  }
  return point.volumeKg;
}

function displayVolume(volumeKg: number, unit: WeightUnit): number {
  const converted = unit === "lbs" ? (kgToLbs(volumeKg) ?? volumeKg) : volumeKg;
  return Math.round(converted * 10) / 10;
}

function chartRowsFor(
  points: Array<{ performedAt: string | null; valueKg: number }>
): Array<{ x: string; y: number }> {
  const seen = new Map<string, number>();
  return points.map((point) => {
    const base = point.performedAt
      ? (formatAppDate(point.performedAt) ?? "Workout")
      : "Unknown date";
    const count = (seen.get(base) ?? 0) + 1;
    seen.set(base, count);
    return {
      x: count === 1 ? base : `${base} · ${count}`,
      y: point.valueKg,
    };
  });
}
