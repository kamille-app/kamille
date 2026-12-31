import { useMemo } from "react";
import { defineChart, dot, lineY } from "@tanstack/charts";
import { Chart } from "@tanstack/charts/react";
import { scaleLinear } from "@tanstack/charts/scales/linear";
import { tooltip } from "@tanstack/charts/tooltip";
import {
  analyticsChartClassName,
  axisTickLabels,
  seriesColor,
} from "@/components/analytics/charts/chart-style";
import { formatAppChartDay } from "@/lib/datetime";
import type { Split } from "@/lib/insights/compare";
import { axisFor, type Measure, sameScale } from "@/lib/insights/measures";
import type { PairedDay } from "@/lib/insights/series";

/** `day` names the end of an average line when it is not a day. */
type Point = { x: number; y: number; day: string; average?: true };

/**
 * One dot a day, so the spread is as plain to see as the averages. The two
 * lines are the averages of the days left and right of the split.
 */
export function PairDots({
  a,
  b,
  pairs,
  split,
  height,
}: {
  a: Measure;
  b: Measure;
  pairs: readonly PairedDay[];
  split: Split | null;
  height: number;
}) {
  const definition = useMemo(() => {
    const together = sameScale(a, b);
    const both = pairs.flatMap((pair) => [pair.a, pair.b]);
    const xAxis = axisFor(together ? both : pairs.map((pair) => pair.a), a);
    const yAxis = axisFor(together ? both : pairs.map((pair) => pair.b), b);
    // Room for dots that sit on an edge, such as days with no training.
    const pad = (xAxis.domain[1] - xAxis.domain[0]) * 0.04;
    const padY = (yAxis.domain[1] - yAxis.domain[0]) * 0.03;
    const [left, right] = [xAxis.domain[0] - pad, xAxis.domain[1] + pad];
    const dots: Point[] = pairs.map((pair) => ({
      x: pair.a,
      y: pair.b,
      day: pair.day,
    }));
    const level = (from: number, to: number, y: number): Point[] => [
      { x: from, y, day: "from", average: true },
      { x: to, y, day: "to", average: true },
    ];
    const averages = split
      ? [
          level(
            left,
            split.anyOrNone ? xAxis.domain[0] + pad : split.threshold,
            split.lowMean
          ),
          level(
            split.anyOrNone
              ? Math.min(...pairs.flatMap((pair) => (pair.a > 0 ? pair.a : [])))
              : split.threshold,
            right,
            split.highMean
          ),
        ]
      : [];
    return defineChart({
      marks: [
        dot(dots, {
          x: "x",
          y: "y",
          key: "day",
          r: 4,
          fill: seriesColor,
          fillOpacity: 0.38,
        }),
        ...averages.map((rows) =>
          lineY(rows, {
            x: "x",
            y: "y",
            key: "day",
            stroke: "var(--foreground)",
            strokeWidth: 2.5,
          })
        ),
      ],
      scales: {
        x: {
          scale: scaleLinear().domain([left, right]),
          grid: true,
          axis: {
            label: a.name,
            tickLabels: axisTickLabels,
            ticks: { values: xAxis.ticks, format: a.tick },
          },
        },
        y: {
          scale: scaleLinear().domain([
            yAxis.domain[0] - padY,
            yAxis.domain[1] + padY,
          ]),
          grid: true,
          axis: {
            label: b.name,
            tickLabels: axisTickLabels,
            ticks: { values: yAxis.ticks, format: b.tick },
          },
        },
      },
      tooltip: {
        use: tooltip,
        items: [
          {
            channel: "x",
            label: a.name,
            text: (point) => a.format(Number(point.xValue)),
          },
          {
            channel: "y",
            label: b.name,
            text: (point) =>
              `${b.format(Number(point.yValue))}${
                point.datum.average
                  ? " on average"
                  : ` · ${formatAppChartDay(point.datum.day)}`
              }`,
          },
        ],
      },
    });
  }, [a, b, pairs, split]);

  return (
    <Chart
      ariaLabel={`${b.name} against ${a.name.toLowerCase()}, one dot for each of ${pairs.length} days`}
      className={analyticsChartClassName}
      definition={definition}
      height={height}
    />
  );
}
