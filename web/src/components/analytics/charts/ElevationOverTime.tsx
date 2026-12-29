/**
 * Elevation Over Time chart (Strava)
 * Area chart showing elevation gain per time bucket
 */

import { useMemo } from "react";
import { AnalyticsTimeSeries } from "@/components/analytics/charts/time-series-chart";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { convertElevation, type ElevationUnit } from "@/lib/fitness/elevation";
import { formatAnalyticsBucketLabel } from "@/lib/datetime";

type ElevationOverTimeProps = {
  data: Array<{ ts: string; elevation_gain_m: number }>;
  unit?: ElevationUnit;
};

export function ElevationOverTime({
  data,
  unit = "m",
}: ElevationOverTimeProps) {
  const rows = useMemo(() => {
    const timestamps = data.map((point) => point.ts);
    return data.map((point) => ({
      x: formatAnalyticsBucketLabel(point.ts, timestamps),
      y: Number.parseFloat(
        convertElevation(point.elevation_gain_m, unit).toFixed(0)
      ),
    }));
  }, [data, unit]);

  if (rows.length === 0) {
    return (
      <Card>
        <CardHeader>
          <CardTitle>Elevation Gain Over Time</CardTitle>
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
        <CardTitle>Elevation Gain Over Time</CardTitle>
      </CardHeader>
      <CardContent>
        <AnalyticsTimeSeries
          ariaLabel="Elevation gain over time"
          rows={rows}
          variant="area"
          yLabel={unit === "ft" ? "Elevation Gain (ft)" : "Elevation Gain (m)"}
        />
      </CardContent>
    </Card>
  );
}
