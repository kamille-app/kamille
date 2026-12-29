import {
  sharedYDomain,
  type YDomain,
} from "@/components/analytics/charts/y-domain";
import { formatWeight, type WeightUnit } from "@/lib/fitness/weight";

export type NutritionWeightPoint = {
  date: string;
  weightKg: number;
  trendKg: number;
};

export type WeightChartRow = {
  x: string;
  y: number;
};

export type WeightYDomain = YDomain;

export type NutritionWeightChart = {
  /** Every weigh-in date, in order: the shared x-axis. */
  dates: string[];
  scale: WeightChartRow[];
  trend: WeightChartRow[];
  yDomain: WeightYDomain | undefined;
};

/**
 * Chart rows for scale and trend weight. Stored samples stay in kilograms;
 * plotted values follow the account's unit, at one decimal place.
 */
export function nutritionWeightChart(
  weights: readonly NutritionWeightPoint[],
  unit: WeightUnit
): NutritionWeightChart {
  const scale = weights.map((point) => ({
    x: axisDate(point.date),
    y: displayWeight(point.weightKg, unit),
  }));
  const trend = weights.map((point) => ({
    x: axisDate(point.date),
    y: displayWeight(point.trendKg, unit),
  }));
  return {
    dates: weights.map((point) => axisDate(point.date)),
    scale,
    trend,
    yDomain: nutritionWeightYDomain([...scale, ...trend]),
  };
}

/**
 * Shared y-axis for the scale and trend charts: the combined data extent,
 * expanded when every value is equal, then rounded to nice ends.
 */
export function nutritionWeightYDomain(
  rows: readonly WeightChartRow[]
): WeightYDomain | undefined {
  return sharedYDomain(rows.map((row) => row.y));
}

function displayWeight(weightKg: number, unit: WeightUnit): number {
  const parsed = Number.parseFloat(formatWeight(weightKg, unit, 1));
  return Number.isFinite(parsed) ? parsed : 0;
}

function axisDate(date: string): string {
  const [, month, day] = date.split("-");
  return `${month}/${day}`;
}
