/**
 * Ranked Bar chart
 * Horizontal bars for a short list of labels and counts, largest first.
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
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";

type RankedBarProps = {
  title: string;
  description?: string;
  labelName: string;
  valueName: string;
  data: ReadonlyArray<{ label: string; count: number }>;
};

export function RankedBar({
  title,
  description,
  labelName,
  valueName,
  data,
}: RankedBarProps) {
  const rows = useMemo(
    () => data.map((item) => ({ label: item.label, count: item.count })),
    [data]
  );

  const definition = useMemo(
    () =>
      defineChart({
        marks: [
          barX(rows, {
            x: "count",
            y: "label",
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
            axis: { tickLabels: axisTickLabels },
          },
        },
        tooltip: {
          use: tooltip,
          items: [
            { channel: "y", label: labelName },
            { channel: "x", label: valueName },
          ],
        },
      }),
    [labelName, rows, valueName]
  );

  return (
    <Card>
      <CardHeader>
        <CardTitle>{title}</CardTitle>
        {description ? <CardDescription>{description}</CardDescription> : null}
      </CardHeader>
      <CardContent>
        <Chart
          ariaLabel={title}
          className={analyticsChartClassName}
          definition={definition}
          height={chartHeight}
        />
      </CardContent>
    </Card>
  );
}
