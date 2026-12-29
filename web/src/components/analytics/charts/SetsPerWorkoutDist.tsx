/**
 * Sets Per Workout Distribution chart
 * Bar chart showing histogram of sets per workout
 */

import { useMemo } from "react";
import { barY, defineChart } from "@tanstack/charts";
import { Chart } from "@tanstack/charts/react";
import { scaleBand } from "@tanstack/charts/scales/band";
import { tooltip } from "@tanstack/charts/tooltip";
import { countYAxis } from "@/components/analytics/charts/count-axis";
import {
  analyticsChartClassName,
  axisTickLabels,
  chartHeight,
  seriesColor,
} from "@/components/analytics/charts/chart-style";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";

type SetsPerWorkoutDistProps = {
  data: Array<{ bucket: string; count: number }>;
};

export function SetsPerWorkoutDist({ data }: SetsPerWorkoutDistProps) {
  const rows = data ?? [];

  const definition = useMemo(
    () =>
      defineChart({
        marks: [
          barY(rows, {
            x: "bucket",
            y: "count",
            fill: seriesColor,
            radius: { end: 4 },
          }),
        ],
        scales: {
          x: {
            scale: () => scaleBand<string>().padding(0.2),
            axis: {
              label: "Number of Sets",
              tickLabels: axisTickLabels,
            },
          },
          y: countYAxis(
            rows.map((row) => row.count),
            "Workout Count"
          ),
        },
        tooltip: {
          use: tooltip,
          items: [
            { channel: "x", label: "Sets" },
            { channel: "y", label: "Workouts" },
          ],
        },
      }),
    [rows]
  );

  if (rows.length === 0) {
    return (
      <Card>
        <CardHeader>
          <CardTitle>Sets Per Workout Distribution</CardTitle>
        </CardHeader>
        <CardContent>
          <p className="py-8 text-center text-muted-foreground">
            No workout data available
          </p>
        </CardContent>
      </Card>
    );
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle>Sets Per Workout Distribution</CardTitle>
      </CardHeader>
      <CardContent>
        <Chart
          ariaLabel="Bar chart showing distribution of sets per workout"
          className={analyticsChartClassName}
          definition={definition}
          height={chartHeight}
        />
      </CardContent>
    </Card>
  );
}
