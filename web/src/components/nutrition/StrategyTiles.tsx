import type { ReactNode } from "react";
import { unitWeight } from "@/components/nutrition/strategy-text";
import type { StrategyResponse } from "@/components/nutrition/types";
import { Card, CardContent } from "@/components/ui/card";

const CONFIDENCE = {
  calibrating: "Still calibrating",
  updating: "Last 7 days",
  holding: "On hold until you log more",
} as const;

/** Expenditure and trend weight at a glance; the charts below have the rest. */
export function StrategyTiles({
  expenditure,
  trendWeightKg,
  unit,
}: {
  expenditure: NonNullable<StrategyResponse["expenditure"]>;
  trendWeightKg: number | null;
  unit: StrategyResponse["weightUnit"];
}) {
  const week = expenditure.points.slice(-7);
  return (
    <div className="grid grid-cols-2 gap-4">
      <Tile
        caption={CONFIDENCE[expenditure.confidence]}
        color="var(--macro-calories)"
        label="Expenditure"
        values={week.map((point) => point.expenditureKcal)}
      >
        {expenditure.caloriesKcal.toLocaleString("en-US")} <Unit>kcal</Unit>
      </Tile>
      <Tile
        caption="Last 7 days"
        color="var(--muted-foreground)"
        label="Trend weight"
        values={week.flatMap((point) => point.trendKg ?? [])}
      >
        {trendWeightKg === null ? (
          <Unit>No weigh-ins yet</Unit>
        ) : (
          <>
            {unitWeight(trendWeightKg, unit).toFixed(1)} <Unit>{unit}</Unit>
          </>
        )}
      </Tile>
    </div>
  );
}

const Unit = ({ children }: { children: ReactNode }) => (
  <span className="font-normal text-muted-foreground text-sm">{children}</span>
);

function Tile({
  label,
  caption,
  values,
  color,
  children,
}: {
  label: string;
  caption: string;
  values: number[];
  color: string;
  children: ReactNode;
}) {
  return (
    <Card className="gap-3 py-4">
      <CardContent className="flex flex-1 flex-col gap-3 px-4">
        <div className="text-sm">
          <h2 className="font-medium">{label}</h2>
          <p className="text-muted-foreground text-xs">{caption}</p>
        </div>
        <Sparkline color={color} values={values} />
        <p className="metric mt-auto font-semibold text-lg">{children}</p>
      </CardContent>
    </Card>
  );
}

function Sparkline({ values, color }: { values: number[]; color: string }) {
  const low = Math.min(...values);
  const range = Math.max(...values) - low;
  const points = values.map((value, index) => {
    const x = (index / (values.length - 1)) * 100;
    // A week without change runs through the middle.
    const y = range > 0 ? 30 - ((value - low) / range) * 28 : 16;
    return `${x},${y}`;
  });
  return (
    <svg
      aria-hidden="true"
      className="h-10 w-full overflow-visible"
      preserveAspectRatio="none"
      viewBox="0 0 100 32"
    >
      {values.length > 1 ? (
        <polyline
          fill="none"
          points={points.join(" ")}
          stroke={color}
          strokeLinecap="round"
          strokeLinejoin="round"
          strokeWidth="2"
          vectorEffect="non-scaling-stroke"
        />
      ) : null}
    </svg>
  );
}
