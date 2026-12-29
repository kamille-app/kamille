import {
  sharedYDomain,
  type YDomain,
} from "@/components/analytics/charts/y-domain";

export type KcalChartPoint = {
  date: string;
  intakeKcal: number | null;
  expenditureKcal: number;
};

export type KcalChartRow = {
  x: string;
  y: number;
};

export type NutritionKcalChart = {
  /** Every date in the range, in order: the shared x-axis. */
  dates: string[];
  intake: KcalChartRow[];
  expenditure: KcalChartRow[];
  yDomain: YDomain | undefined;
};

/**
 * Chart rows for daily intake and adaptive expenditure. Days with no
 * intake logged stay out of the intake line; they are not plotted as 0.
 * Both series share one x-axis of every date in the range and one y-axis
 * fitted to the values that are drawn.
 */
export function nutritionKcalChart(
  points: readonly KcalChartPoint[]
): NutritionKcalChart {
  const intake = points
    .filter((point) => point.intakeKcal != null)
    .map((point) => ({
      x: axisDate(point.date),
      y: point.intakeKcal ?? 0,
    }));
  const expenditure = points.map((point) => ({
    x: axisDate(point.date),
    y: point.expenditureKcal,
  }));
  return {
    dates: points.map((point) => axisDate(point.date)),
    intake,
    expenditure,
    yDomain: sharedYDomain([
      ...intake.map((row) => row.y),
      ...expenditure.map((row) => row.y),
    ]),
  };
}

function axisDate(date: string): string {
  const [, month, day] = date.split("-");
  return `${month}/${day}`;
}
