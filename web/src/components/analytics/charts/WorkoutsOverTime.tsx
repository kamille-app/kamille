/**
 * Workouts Over Time chart
 * Area chart of workout counts grouped by week
 */

import { useMemo } from "react";
import { AnalyticsTimeSeries } from "@/components/analytics/charts/time-series-chart";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import {
  fillWeeklyWorkouts,
  formatWeekRange,
} from "@/lib/analytics/week-series";

type WorkoutsOverTimeProps = {
  data: Array<{ ts: string; workouts: number | string }>;
  from: Date;
  to: Date;
  timeZone: string;
  /** Drop empty weeks before the first workout. Used for All time. */
  startAtFirstPoint?: boolean;
};

export function WorkoutsOverTime({
  data,
  from,
  to,
  timeZone,
  startAtFirstPoint = false,
}: WorkoutsOverTimeProps) {
  const rows = useMemo(() => {
    const points = fillWeeklyWorkouts(
      data,
      { from, to },
      timeZone,
      startAtFirstPoint ? { startAtFirstPoint: true } : undefined
    );
    const spansYears =
      new Set(points.map((point) => point.ts.slice(0, 4))).size > 1;
    return points.map((point) => ({
      x: formatWeekRange(point.ts, spansYears),
      y: point.workouts,
    }));
  }, [data, from, startAtFirstPoint, timeZone, to]);

  if (data.length === 0 || rows.length === 0) {
    return (
      <Card>
        <CardHeader>
          <CardTitle>Workouts Over Time</CardTitle>
          <CardDescription>Counted by week</CardDescription>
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
        <CardTitle>Workouts Over Time</CardTitle>
        <CardDescription>Counted by week</CardDescription>
      </CardHeader>
      <CardContent>
        <AnalyticsTimeSeries
          ariaLabel="Workouts over time, counted by week"
          countAxis
          rows={rows}
          variant="area"
          xLabel="Week"
          yLabel="Workouts"
        />
      </CardContent>
    </Card>
  );
}
