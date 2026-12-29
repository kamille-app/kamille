export type TemperatureUnit = "c" | "f";

export function isTemperatureUnit(value: unknown): value is TemperatureUnit {
  return value === "c" || value === "f";
}

/** Whole degrees in the chosen unit, from Celsius. */
export function displayTemperature(
  celsius: number | null | undefined,
  unit: TemperatureUnit
): number | null {
  if (celsius == null || !Number.isFinite(celsius)) {
    return null;
  }
  const value = unit === "f" ? (celsius * 9) / 5 + 32 : celsius;
  // Math.round(-0.4) is -0; show it as 0.
  return Math.round(value) || 0;
}
