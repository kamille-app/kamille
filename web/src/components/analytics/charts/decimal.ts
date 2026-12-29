/** Axis and tooltip text with a fixed number of decimal places. */
export function formatChartDecimal(value: number, decimals: number): string {
  return value.toFixed(decimals);
}
