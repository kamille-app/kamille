import { scaleLinear } from "@tanstack/charts/scales/linear";
import { axisTickLabels } from "@/components/analytics/charts/chart-style";

function countTickValues(top: number): number[] {
  if (top <= 5) {
    return Array.from({ length: top + 1 }, (_, index) => index);
  }

  const step = Math.ceil(top / 4);
  const values = [0];
  for (let value = step; value < top; value += step) {
    values.push(value);
  }
  values.push(top);
  return values;
}

/** Linear y scale with whole-number ticks and room above the largest value. */
export function countYAxis(values: readonly number[], label?: string) {
  const top = Math.max(1, ...values.map((value) => Math.ceil(value)));
  const headroom = top <= 5 ? 0.35 : top * 0.08;

  return {
    scale: scaleLinear().domain([0, top + headroom]),
    grid: true,
    axis: {
      ...(label ? { label } : {}),
      tickLabels: axisTickLabels,
      ticks: {
        values: countTickValues(top),
        format: (value: number) => String(value),
      },
    },
  };
}
