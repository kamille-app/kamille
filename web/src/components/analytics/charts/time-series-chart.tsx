import { useMemo } from "react";
import { areaY, defineChart, lineY, ruleX } from "@tanstack/charts";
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
  /** Null leaves a gap in the line. */
  y: number | null;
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
  /** Exact y-axis ticks and their text, for units such as hours or a clock. */
  yTicks?: {
    values: readonly number[];
    format: (value: number) => string;
  };
  height?: number;
  color?: string;
  /** Fixed room at both sides, so charts in a column line up by date. */
  axisWidth?: number;
  /** Hides the dates when a chart below on the same axis shows them. */
  hideXLabels?: boolean;
  /**
   * One pointer over several charts: marks this date, and `onFocusX` hears of
   * the date under the pointer.
   */
  focusX?: string | null;
  onFocusX?: (x: string | null) => void;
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
  yTicks,
  height = chartHeight,
  color = seriesColor,
  axisWidth,
  hideXLabels = false,
  focusX,
  onFocusX,
}: AnalyticsTimeSeriesProps) {
  const definition = useMemo(() => {
    const line = lineY(rows, {
      x: "x",
      y: "y",
      stroke: color,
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
              fill: color,
              fillOpacity: 0.2,
              curve: monotoneCurve,
            }),
            line,
          ]
        : [line];

    const formatValue = (value: number) =>
      yTicks ? yTicks.format(value) : formatChartDecimal(value, yDecimals ?? 0);
    const guide =
      focusX == null
        ? []
        : [ruleX([focusX], { stroke: "currentColor", strokeOpacity: 0.45 })];

    return defineChart({
      marks: [...marks, ...guide],
      ...(axisWidth == null ? {} : { margin: { left: axisWidth, right: 20 } }),
      scales: {
        x: {
          scale: () => scalePoint<string>().padding(0.2),
          axis: {
            tickLabels: axisTickLabels,
            ...(hideXLabels ? { ticks: { values: [] } } : {}),
          },
        },
        y: countAxis
          ? countYAxis(rows.map((row) => row.y ?? 0))
          : {
              scale:
                yDomain == null
                  ? scaleLinear
                  : scaleLinear().domain([yDomain[0], yDomain[1]]),
              nice: yTicks == null,
              grid: true,
              axis: {
                tickLabels: axisTickLabels,
                ...(yTicks == null ? {} : { ticks: yTicks }),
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
          yDecimals == null && yTicks == null
            ? { channel: "y", label: yLabel }
            : {
                channel: "y",
                label: yLabel,
                text: (point) =>
                  typeof point.yValue === "number"
                    ? formatValue(point.yValue)
                    : String(point.yValue),
              },
        ],
      },
    });
  }, [
    axisWidth,
    color,
    countAxis,
    focusX,
    hideXLabels,
    rows,
    variant,
    xLabel,
    yDecimals,
    yDomain,
    yLabel,
    yTicks,
  ]);

  return (
    <Chart
      ariaLabel={ariaLabel}
      className={analyticsChartClassName}
      definition={definition}
      height={height}
      onFocusChange={(point) => onFocusX?.(point ? point.xValue : null)}
    />
  );
}
