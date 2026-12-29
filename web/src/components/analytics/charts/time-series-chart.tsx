import { useMemo } from "react";
import { areaY, defineChart, lineY } from "@tanstack/charts";
import { Chart } from "@tanstack/charts/react";
import { scaleLinear } from "@tanstack/charts/scales/linear";
import { scalePoint } from "@tanstack/charts/scales/point";
import { tooltip } from "@tanstack/charts/tooltip";
import {
  analyticsChartClassName,
  axisTickLabels,
  chartHeight,
  monotoneCurve,
  seriesColor,
} from "@/components/analytics/charts/chart-style";
import { countYAxis } from "@/components/analytics/charts/count-axis";
import { formatChartDecimal } from "@/components/analytics/charts/decimal";

type TimeSeriesRow = {
  x: string;
  y: number;
};

type AnalyticsTimeSeriesProps = {
  rows: readonly TimeSeriesRow[];
  yLabel: string;
  variant: "area" | "line";
  ariaLabel: string;
  /** Whole-number ticks from zero. Used for workout counts. */
  countAxis?: boolean;
  xLabel?: string;
  /** Fixed decimal places for y-axis ticks and the tooltip value. */
  yDecimals?: number;
  /**
   * Fixed y-axis domain. When set, the scale uses these ends and an area
   * fills down to the domain minimum instead of zero.
   */
  yDomain?: readonly [number, number];
};

export function AnalyticsTimeSeries({
  rows,
  yLabel,
  variant,
  ariaLabel,
  countAxis = false,
  xLabel = "Date",
  yDecimals,
  yDomain,
}: AnalyticsTimeSeriesProps) {
  const definition = useMemo(() => {
    const line = lineY(rows, {
      x: "x",
      y: "y",
      stroke: seriesColor,
      strokeWidth: 2,
      curve: monotoneCurve,
      points: variant === "line",
    });
    const marks =
      variant === "area"
        ? [
            areaY(rows, {
              x: "x",
              y: "y",
              ...(yDomain == null ? {} : { y1: yDomain[0] }),
              fill: seriesColor,
              fillOpacity: 0.2,
              curve: monotoneCurve,
            }),
            line,
          ]
        : [line];

    return defineChart({
      marks,
      scales: {
        x: {
          scale: () => scalePoint<string>().padding(0.2),
          axis: { tickLabels: axisTickLabels },
        },
        y: countAxis
          ? countYAxis(rows.map((row) => row.y))
          : {
              scale:
                yDomain == null
                  ? scaleLinear
                  : scaleLinear().domain([yDomain[0], yDomain[1]]),
              nice: true,
              grid: true,
              axis: {
                tickLabels: axisTickLabels,
                ...(yDecimals == null
                  ? {}
                  : {
                      ticks: {
                        format: (value: number) =>
                          formatChartDecimal(value, yDecimals),
                      },
                    }),
              },
            },
      },
      focus: "nearest-x",
      maxFocusDistance: Number.POSITIVE_INFINITY,
      tooltip: {
        use: tooltip,
        items: [
          { channel: "x", label: xLabel },
          yDecimals == null
            ? { channel: "y", label: yLabel }
            : {
                channel: "y",
                label: yLabel,
                text: (point) =>
                  typeof point.yValue === "number"
                    ? formatChartDecimal(point.yValue, yDecimals)
                    : String(point.yValue),
              },
        ],
      },
    });
  }, [countAxis, rows, variant, xLabel, yDecimals, yDomain, yLabel]);

  return (
    <Chart
      ariaLabel={ariaLabel}
      className={analyticsChartClassName}
      definition={definition}
      height={chartHeight}
    />
  );
}
