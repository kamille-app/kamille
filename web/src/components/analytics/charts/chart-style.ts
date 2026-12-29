import { d3Curve } from "@tanstack/charts/d3/shape";
import { curveMonotoneX } from "d3-shape";

/** Monotone curve matching the previous analytics area and line charts. */
export const monotoneCurve = d3Curve(curveMonotoneX);

export const seriesColor = "var(--primary)";

export const axisTickLabels = { fontSize: 12 } as const;

export const analyticsChartClassName = "analytics-chart w-full";

export const chartHeight = 300;
