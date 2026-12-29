/**
 * Duration Over Time chart
 * Line chart showing average workout duration per time bucket
 */

import { useMemo } from "react";
import { AnalyticsTimeSeries } from "@/components/analytics/charts/time-series-chart";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { formatAnalyticsBucketLabel } from "@/lib/datetime";

type DurationOverTimeProps = {
  data: Array<{
    ts: string;
    durationMin: number | null;
    durationDisplay: string;
  }>;
};

export function DurationOverTime({ data }: DurationOverTimeProps) {
  const rows = useMemo(() => {
    const timestamps = data.map((point) => point.ts);
    return data.map((point) => ({
      x: formatAnalyticsBucketLabel(point.ts, timestamps),
      y: point.durationMin ?? 0,
    }));
  }, [data]);

  if (rows.length === 0) {
    return (
      <Card>
        <CardHeader>
          <CardTitle>Duration Over Time</CardTitle>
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
        <CardTitle>Duration Over Time</CardTitle>
      </CardHeader>
      <CardContent>
        <AnalyticsTimeSeries
          ariaLabel="Duration over time"
          rows={rows}
          variant="line"
          yLabel="Duration (min)"
        />
      </CardContent>
    </Card>
  );
}
