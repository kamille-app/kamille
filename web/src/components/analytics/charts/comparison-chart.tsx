import { useMemo } from "react";
import {
  areaY,
  colorLegend,
  colorLegendItems,
  defineChart,
  lineY,
} from "@tanstack/charts";
import { Chart } from "@tanstack/charts/react";
import { scaleLinear } from "@tanstack/charts/scales/linear";
import { scaleOrdinal } from "@tanstack/charts/scales/ordinal";
import { scalePoint } from "@tanstack/charts/scales/point";
import { tooltip } from "@tanstack/charts/tooltip";
import {
  analyticsChartClassName,
  axisTickLabels,
  chartHeight,
  monotoneCurve,
  seriesColor,
} from "@/components/analytics/charts/chart-style";
import { formatChartDecimal } from "@/components/analytics/charts/decimal";

/** Paint for the second series, set apart from `seriesColor`. */
export const comparisonColor = "var(--chart-3)";

type ComparisonRow = {
  x: string;
  /** Null leaves a gap in the line. */
  y: number | null;
};

type ComparisonSeries = {
  label: string;
  rows: readonly ComparisonRow[];
};

type AnalyticsComparisonChartProps = {
  ariaLabel: string;
  /**
   * Every x value in order. Both series are placed on this one axis, so a
   * series that starts later or skips days still lines up by date.
   */
  xValues: readonly string[];
  /** The steady series: a line over a soft area. */
  baseline: ComparisonSeries;
  /** The day-to-day series: a line with a dot at each value. */
  overlay: ComparisonSeries;
  xLabel?: string;
  /** Unit after each tooltip value, such as "kcal" or "lbs". */
  unit?: string;
  /** Fixed decimal places for y-axis ticks and the tooltip values. */
  yDecimals?: number;
  /** Shared y-axis domain; the area fills down to its minimum. */
  yDomain?: readonly [number, number];
};

type PlotRow = ComparisonRow & { series: string };

/**
 * Two series of the same unit on one chart with a shared x and y axis.
 * The baseline draws as an area with a line, the overlay as a line with
 * dots, and the tooltip lists both values for the focused date.
 */
export function AnalyticsComparisonChart({
  ariaLabel,
  xValues,
  baseline,
  overlay,
  xLabel = "Date",
  unit,
  yDecimals,
  yDomain,
}: AnalyticsComparisonChartProps) {
  const definition = useMemo(() => {
    const baselineRows: PlotRow[] = baseline.rows.map((row) => ({
      ...row,
      series: baseline.label,
    }));
    const overlayRows: PlotRow[] = overlay.rows.map((row) => ({
      ...row,
      series: overlay.label,
    }));
    const color = scaleOrdinal<string, string>()
      .domain([baseline.label, overlay.label])
      .range([seriesColor, comparisonColor]);
    const formatValue = (value: unknown) => {
      if (typeof value !== "number") {
        return String(value);
      }
      const text =
        yDecimals == null
          ? Math.round(value).toLocaleString()
          : formatChartDecimal(value, yDecimals);
      return unit ? `${text} ${unit}` : text;
    };

    return defineChart({
      marks: [
        areaY(baselineRows, {
          x: "x",
          y: "y",
          ...(yDomain == null ? {} : { y1: yDomain[0] }),
          color: "series",
          fillOpacity: 0.15,
          curve: monotoneCurve,
        }),
        lineY(baselineRows, {
          x: "x",
          y: "y",
          color: "series",
          strokeWidth: 2,
          curve: monotoneCurve,
        }),
        lineY(overlayRows, {
          x: "x",
          y: "y",
          color: "series",
          strokeWidth: 2,
          curve: monotoneCurve,
          points: true,
        }),
      ],
      scales: {
        x: {
          scale: () => scalePoint<string>().domain(xValues).padding(0.2),
          axis: { tickLabels: axisTickLabels },
        },
        y: {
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
      color: {
        scale: color,
        legend: colorLegend({
          placement: "top",
          items: colorLegendItems<string>({
            justify: "start",
            gap: 20,
            indicator: {
              width: 18,
              height: 12,
              gap: 6,
              shape: (series) =>
                series === overlay.label ? "line-dot" : "square",
            },
            label: { fontSize: 12 },
          }),
        }),
      },
      focus: "group-x",
      maxFocusDistance: Number.POSITIVE_INFINITY,
      tooltip: {
        use: tooltip,
        sort: "color-domain",
        items: [
          { channel: "x", label: xLabel },
          {
            channel: "y",
            text: (point) => formatValue(point.yValue),
          },
        ],
      },
    });
  }, [baseline, overlay, unit, xLabel, xValues, yDecimals, yDomain]);

  return (
    <Chart
      ariaLabel={ariaLabel}
      className={analyticsChartClassName}
      definition={definition}
      height={chartHeight}
    />
  );
}
