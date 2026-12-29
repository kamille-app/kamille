/**
 * Length conversion utilities for body measurements.
 * Canonical storage is centimeters.
 */

export type LengthUnit = "cm" | "in";

const CM_PER_INCH = 2.54;

export function cmToIn(cm: number): number {
  return cm / CM_PER_INCH;
}

export function inToCm(inches: number): number {
  return inches * CM_PER_INCH;
}

export function toCanonicalLength(value: number, unit: LengthUnit): number {
  return unit === "in" ? inToCm(value) : value;
}

export function fromCanonicalLength(cm: number, unit: LengthUnit): number {
  return unit === "in" ? cmToIn(cm) : cm;
}

export function formatLength(
  lengthCm: number | string | null,
  unit: LengthUnit = "cm",
  decimals = 1
): string {
  if (lengthCm === null || lengthCm === undefined) {
    return "-";
  }

  const numCm =
    typeof lengthCm === "string" ? Number.parseFloat(lengthCm) : lengthCm;
  if (Number.isNaN(numCm)) {
    return "-";
  }

  const display = fromCanonicalLength(numCm, unit);
  return `${display.toFixed(decimals)} ${unit}`;
}
