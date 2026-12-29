/**
 * Volume Over Time chart
 * Area chart showing total volume per time bucket
 */

import { useMemo } from "react";
import { AnalyticsTimeSeries } from "@/components/analytics/charts/time-series-chart";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { formatAnalyticsBucketLabel } from "@/lib/datetime";
import type { WeightUnit } from "@/lib/fitness/weight";

type VolumeOverTimeProps = {
  data: Array<{ ts: string; volume: number | null; volumeDisplay: string }>;
  unit: WeightUnit;
};

export function VolumeOverTime({ data, unit }: VolumeOverTimeProps) {
  const rows = useMemo(() => {
    const timestamps = data.map((point) => point.ts);
    return data.map((point) => ({
      x: formatAnalyticsBucketLabel(point.ts, timestamps),
      y: point.volume ?? 0,
    }));
  }, [data]);

  if (rows.length === 0) {
    return (
      <Card>
        <CardHeader>
          <CardTitle>Volume Over Time</CardTitle>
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
        <CardTitle>Volume Over Time</CardTitle>
      </CardHeader>
      <CardContent>
        <AnalyticsTimeSeries
          ariaLabel="Volume over time"
          rows={rows}
          variant="area"
          yLabel={`Volume (${unit})`}
        />
      </CardContent>
    </Card>
  );
}
