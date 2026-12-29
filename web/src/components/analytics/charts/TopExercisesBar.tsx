/**
 * Top Exercises Bar chart
 * Horizontal bar chart showing top exercises by volume
 */

import { useMemo } from "react";
import { barX, defineChart } from "@tanstack/charts";
import { Chart } from "@tanstack/charts/react";
import { scaleBand } from "@tanstack/charts/scales/band";
import { scaleLinear } from "@tanstack/charts/scales/linear";
import { tooltip } from "@tanstack/charts/tooltip";
import {
  analyticsChartClassName,
  axisTickLabels,
  chartHeight,
  seriesColor,
} from "@/components/analytics/charts/chart-style";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { useIsMobile } from "@/hooks/use-mobile";
import type { WeightUnit } from "@/lib/fitness/weight";

type TopExercisesBarProps = {
  data: Array<{
    exercise: string;
    volume: number | null;
    volumeDisplay: string;
  }>;
  unit: WeightUnit;
};

const SHORT_NAME = 16;

/** Leaves the bars room on a phone. The tooltip has the whole name. */
function shortName(name: string): string {
  return name.length > SHORT_NAME
    ? `${name.slice(0, SHORT_NAME - 1).trimEnd()}…`
    : name;
}

export function TopExercisesBar({ data, unit }: TopExercisesBarProps) {
  const isMobile = useIsMobile();
  const rows = useMemo(
    () =>
      data.map((item) => ({
        exercise: item.exercise,
        volume: item.volume ?? 0,
      })),
    [data]
  );

  const definition = useMemo(
    () =>
      defineChart({
        marks: [
          barX(rows, {
            x: "volume",
            y: "exercise",
            fill: seriesColor,
            radius: { end: 4 },
          }),
        ],
        scales: {
          x: {
            scale: scaleLinear,
            nice: true,
            grid: true,
            axis: { tickLabels: axisTickLabels },
          },
          y: {
            scale: () => scaleBand<string>().padding(0.2),
            axis: {
              ticks: { format: isMobile ? shortName : (name: string) => name },
              tickLabels: axisTickLabels,
            },
          },
        },
        tooltip: {
          use: tooltip,
          items: [
            { channel: "y", label: "Exercise" },
            { channel: "x", label: `Volume (${unit})` },
          ],
        },
      }),
    [isMobile, rows, unit]
  );

  if (rows.length === 0) {
    return (
      <Card>
        <CardHeader>
          <CardTitle>Top Exercises by Volume</CardTitle>
        </CardHeader>
        <CardContent>
          <p className="text-muted-foreground text-sm">No data available</p>
        </CardContent>
      </Card>
    );
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle>Top Exercises by Volume</CardTitle>
      </CardHeader>
      <CardContent>
        <Chart
          ariaLabel="Top exercises by volume"
          className={analyticsChartClassName}
          definition={definition}
          height={chartHeight}
        />
      </CardContent>
    </Card>
  );
}
