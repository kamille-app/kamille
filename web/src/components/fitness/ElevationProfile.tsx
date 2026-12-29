import { useMemo } from "react";
import { areaY, defineChart, lineY } from "@tanstack/charts";
import { Chart } from "@tanstack/charts/react";
import { scaleLinear } from "@tanstack/charts/scales/linear";
import { tooltip } from "@tanstack/charts/tooltip";
import {
  analyticsChartClassName,
  axisTickLabels,
  monotoneCurve,
} from "@/components/analytics/charts/chart-style";
import { ChartFailureNote } from "@/components/fitness/ChartFailureNote";
import { ErrorBoundary } from "@/components/ErrorBoundary";
import { ClientOnly } from "@/lib/analytics/client-only";
import { convertElevation, type ElevationUnit } from "@/lib/fitness/elevation";
import {
  downsampleElevationSeries,
  type ElevationProfileSeries,
} from "@/lib/geo/elevation-profile";
import { convertDistance, type DistanceUnit } from "@/lib/fitness/distance";
import { useFitnessPreferences } from "@/lib/fitness/use-fitness-preferences";

type ElevationProfileProps = {
  series: ElevationProfileSeries | null | undefined;
  className?: string;
};

const PROFILE_HEIGHT = 140;
const ROUTE_ACCENT = "#fc4c02";

type ChartRow = {
  x: number;
  y: number;
};

/**
 * Chart rows with strictly increasing x. A Strava distance stream repeats the
 * same value for every second spent standing still, and rounding to 0.01 km
 * or mi can merge nearby samples. The area mark keeps one value per x and
 * throws on a repeat, so only the first row at each x is kept.
 */
export function elevationChartRows(
  series: ElevationProfileSeries,
  distanceUnit: DistanceUnit,
  elevationUnit: ElevationUnit,
  maxPoints = 160
): ChartRow[] {
  const rows: ChartRow[] = [];
  for (const sample of downsampleElevationSeries(series, maxPoints).samples) {
    const x = series.hasDistance
      ? Number.parseFloat(
          convertDistance(sample.distanceM, distanceUnit).toFixed(2)
        )
      : sample.distanceM;
    const y = Number.parseFloat(
      convertElevation(sample.elevationM, elevationUnit).toFixed(1)
    );
    if (!Number.isFinite(x) || !Number.isFinite(y)) continue;
    const previous = rows[rows.length - 1];
    if (previous && x <= previous.x) continue;
    rows.push({ x, y });
  }
  return rows;
}

function ElevationProfileInner({ series, className }: ElevationProfileProps) {
  const { data: preferences } = useFitnessPreferences();
  const elevationUnit: ElevationUnit = preferences?.fitnessElevationUnit ?? "m";
  const distanceUnit = preferences?.fitnessDistanceUnit ?? "km";

  const chart = useMemo(() => {
    if (!series || series.samples.length < 2) return null;

    const rows = elevationChartRows(series, distanceUnit, elevationUnit);
    if (rows.length < 2) return null;

    const xLabel = series.hasDistance
      ? distanceUnit === "mi"
        ? "Distance (mi)"
        : "Distance (km)"
      : "Sample";
    const yLabel = elevationUnit === "ft" ? "Elevation (ft)" : "Elevation (m)";

    const definition = defineChart({
      marks: [
        areaY(rows, {
          x: "x",
          y: "y",
          fill: ROUTE_ACCENT,
          fillOpacity: 0.18,
          curve: monotoneCurve,
        }),
        lineY(rows, {
          x: "x",
          y: "y",
          stroke: ROUTE_ACCENT,
          strokeWidth: 2,
          curve: monotoneCurve,
          points: false,
        }),
      ],
      scales: {
        x: {
          scale: scaleLinear,
          nice: true,
          axis: { tickLabels: axisTickLabels },
        },
        y: {
          scale: scaleLinear,
          nice: true,
          grid: true,
          axis: { tickLabels: axisTickLabels },
        },
      },
      focus: "nearest-x",
      maxFocusDistance: Number.POSITIVE_INFINITY,
      tooltip: {
        use: tooltip,
        items: [
          { channel: "x", label: xLabel },
          { channel: "y", label: yLabel },
        ],
      },
    });

    return { definition, xLabel, yLabel };
  }, [distanceUnit, elevationUnit, series]);

  if (!chart) return null;

  return (
    <div className={className}>
      <div className="mb-2 flex items-baseline justify-between gap-2">
        <h3 className="font-medium text-muted-foreground text-xs uppercase tracking-wide">
          Elevation
        </h3>
        <span className="text-muted-foreground text-xs">
          {chart.yLabel} · {chart.xLabel}
        </span>
      </div>
      <Chart
        ariaLabel="Elevation profile along the route"
        className={analyticsChartClassName}
        definition={chart.definition}
        height={PROFILE_HEIGHT}
      />
    </div>
  );
}

/**
 * Elevation-vs-distance chart. Renders nothing when no real altitude stream
 * is available (does not invent data from elevationGain alone). A failure
 * while drawing shows a short note instead of taking down the page.
 */
export function ElevationProfile(props: ElevationProfileProps) {
  if (!props.series || props.series.samples.length < 2) {
    return null;
  }

  return (
    <ErrorBoundary
      fallback={() => (
        <ChartFailureNote className={props.className}>
          Couldn't draw the elevation chart.
        </ChartFailureNote>
      )}
    >
      <ClientOnly>
        <ElevationProfileInner {...props} />
      </ClientOnly>
    </ErrorBoundary>
  );
}
