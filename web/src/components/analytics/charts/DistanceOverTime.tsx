/**
 * Distance Over Time chart (Strava)
 * Area chart showing distance per time bucket
 */

import { useMemo } from "react";
import { AnalyticsTimeSeries } from "@/components/analytics/charts/time-series-chart";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { convertDistance, type DistanceUnit } from "@/lib/fitness/distance";
import { formatAnalyticsBucketLabel } from "@/lib/datetime";

type DistanceOverTimeProps = {
  data: Array<{ ts: string; distance_m: number }>;
  unit?: DistanceUnit;
};

export function DistanceOverTime({ data, unit = "km" }: DistanceOverTimeProps) {
  const rows = useMemo(() => {
    const timestamps = data.map((point) => point.ts);
    return data.map((point) => ({
      x: formatAnalyticsBucketLabel(point.ts, timestamps),
      y: Number.parseFloat(convertDistance(point.distance_m, unit).toFixed(1)),
    }));
  }, [data, unit]);

  if (rows.length === 0) {
    return (
      <Card>
        <CardHeader>
          <CardTitle>Distance Over Time</CardTitle>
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
        <CardTitle>Distance Over Time</CardTitle>
      </CardHeader>
      <CardContent>
        <AnalyticsTimeSeries
          ariaLabel="Distance over time"
          rows={rows}
          variant="area"
          yLabel={unit === "mi" ? "Distance (mi)" : "Distance (km)"}
        />
      </CardContent>
    </Card>
  );
}
