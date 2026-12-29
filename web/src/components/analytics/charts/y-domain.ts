import { scaleLinear } from "@tanstack/charts/scales/linear";

export type YDomain = readonly [number, number];

/**
 * Matches the y tick target for `chartHeight` 300:
 * clamp(2, floor(height / 48), 7).
 */
export const Y_DOMAIN_NICE_COUNT = 6;

/**
 * Shared y-axis for stacked charts of the same unit: the combined data
 * extent, expanded when every value is equal, then rounded to nice ends.
 */
export function sharedYDomain(values: readonly number[]): YDomain | undefined {
  const finite = values.filter((value) => Number.isFinite(value));
  if (finite.length === 0) {
    return undefined;
  }

  let minimum = Math.min(...finite);
  let maximum = Math.max(...finite);
  if (minimum === maximum) {
    if (minimum === 0) {
      maximum = 1;
    } else {
      const offset = Math.abs(minimum) * 0.05 || 1;
      minimum -= offset;
      maximum += offset;
    }
  }

  const [niceMin, niceMax] = scaleLinear()
    .domain([minimum, maximum])
    .nice(Y_DOMAIN_NICE_COUNT)
    .domain();
  return [niceMin, niceMax];
}
