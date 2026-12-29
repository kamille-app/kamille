/**
 * KPIs and charts for one non-workout area of the Analytics page: nutrition,
 * Whoop recovery, reading, Movies & TV, or tasks.
 */

import { useMemo } from "react";
import { KpiCard } from "@/components/analytics/KpiCard";
import { AnalyticsTimeSeries } from "@/components/analytics/charts/time-series-chart";
import { RankedBar } from "@/components/analytics/charts/RankedBar";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import {
  AREA_DEFINITIONS,
  type AreaAnalytics,
  type AreaChart,
  type AreaPoint,
  type KpiFormat,
} from "@/lib/analytics/areas";
import { ClientOnly } from "@/lib/analytics/client-only";
import { formatAnalyticsBucketLabel } from "@/lib/datetime";

/** How a KPI reads on its card. Missing values show as a dash. */
export function formatAreaKpi(
  value: number | null | undefined,
  format: KpiFormat
): string {
  if (value == null || !Number.isFinite(value)) {
    return "-";
  }
  switch (format) {
    case "count":
      return Math.round(value).toLocaleString();
    case "kcal":
      return `${Math.round(value).toLocaleString()} kcal`;
    case "grams":
      return `${Math.round(value)} g`;
    case "percent":
      return `${Math.round(value)}%`;
    case "hours": {
      const minutes = Math.round(value * 60);
      return `${Math.floor(minutes / 60)}h ${minutes % 60}m`;
    }
    case "ms":
      return `${Math.round(value)} ms`;
    case "bpm":
      return `${Math.round(value)} bpm`;
    case "stars":
      return `${value.toFixed(1)} / 5`;
    case "decimal":
      return value.toFixed(1);
  }
}

export function AreaKpis({ data }: { data: AreaAnalytics }) {
  const kpis = AREA_DEFINITIONS[data.area].kpis;
  return (
    <div className="grid grid-cols-2 gap-4 xl:grid-cols-5">
      {kpis.map((kpi, index) => (
        <KpiCard
          // An odd card count leaves the last card alone on a phone row.
          className={
            index === kpis.length - 1 && kpis.length % 2 === 1
              ? "col-span-2 xl:col-span-1"
              : undefined
          }
          key={kpi.key}
          title={kpi.title}
          value={formatAreaKpi(data.kpis[kpi.key], kpi.format)}
        />
      ))}
    </div>
  );
}

export function AreaCharts({ data }: { data: AreaAnalytics }) {
  const charts = AREA_DEFINITIONS[data.area].charts;
  return (
    <ClientOnly>
      <div className="grid grid-cols-1 gap-4">
        {charts.map((chart) => (
          <AreaChartCard chart={chart} key={chart.key} series={data.series} />
        ))}
        {data.top && data.top.length > 0 ? (
          <RankedBar
            data={data.top}
            description="Where your completed tasks came from"
            labelName="Project"
            title="Top Projects"
            valueName="Tasks"
          />
        ) : null}
      </div>
    </ClientOnly>
  );
}

function AreaChartCard({
  chart,
  series,
}: {
  chart: AreaChart;
  series: readonly AreaPoint[];
}) {
  const rows = useMemo(() => {
    const timestamps = series.map((point) => point.ts);
    return series.flatMap((point) => {
      const value = point.values[chart.key];
      // Averages are null for buckets with nothing logged. Skip them rather
      // than drawing a drop to 0. Counts and sums are zero-filled already.
      if (value == null) {
        return [];
      }
      return [
        { x: formatAnalyticsBucketLabel(point.ts, timestamps), y: value },
      ];
    });
  }, [chart.key, chart.kind, series]);

  // A chart whose metric was never recorded, such as steps from an older
  // Whoop sync, is left off instead of showing an empty frame.
  if (
    rows.length === 0 ||
    (chart.kind !== "average" && rows.every((row) => row.y === 0))
  ) {
    return null;
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle>{chart.title}</CardTitle>
        <CardDescription>{chart.description}</CardDescription>
      </CardHeader>
      <CardContent>
        <AnalyticsTimeSeries
          ariaLabel={chart.title}
          countAxis={chart.kind === "count"}
          rows={rows}
          variant={chart.kind === "average" ? "line" : "area"}
          yDecimals={chart.yDecimals}
          yLabel={chart.yLabel}
        />
      </CardContent>
    </Card>
  );
}
