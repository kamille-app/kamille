/**
 * Moving Time Over Time chart (Strava)
 * Line chart showing average moving time per time bucket
 */

import { useMemo } from "react";
import { AnalyticsTimeSeries } from "@/components/analytics/charts/time-series-chart";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { formatAnalyticsBucketLabel } from "@/lib/datetime";

type MovingTimeOverTimeProps = {
  data: Array<{ ts: string; moving_time_min: number }>;
};

export function MovingTimeOverTime({ data }: MovingTimeOverTimeProps) {
  const rows = useMemo(() => {
    const timestamps = data.map((point) => point.ts);
    return data.map((point) => ({
      x: formatAnalyticsBucketLabel(point.ts, timestamps),
      y: Math.round(point.moving_time_min),
    }));
  }, [data]);

  if (rows.length === 0) {
    return (
      <Card>
        <CardHeader>
          <CardTitle>Moving Time Over Time</CardTitle>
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
        <CardTitle>Moving Time Over Time</CardTitle>
      </CardHeader>
      <CardContent>
        <AnalyticsTimeSeries
          ariaLabel="Moving time over time"
          rows={rows}
          variant="line"
          yLabel="Moving Time (min)"
        />
      </CardContent>
    </Card>
  );
}
