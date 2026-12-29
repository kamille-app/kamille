export type DistanceUnit = "km" | "mi";

const METERS_PER_KILOMETER = 1000;
export const METERS_PER_MILE = 1609.344;

export function convertDistance(
  distanceM: number,
  unit: DistanceUnit = "km"
): number {
  if (unit === "mi") {
    return distanceM / METERS_PER_MILE;
  }
  return distanceM / METERS_PER_KILOMETER;
}

export function formatDistance(
  distanceM: number | null | undefined,
  unit: DistanceUnit = "km",
  decimals = 1
): string {
  if (
    distanceM === null ||
    distanceM === undefined ||
    Number.isNaN(distanceM)
  ) {
    return "-";
  }
  return `${convertDistance(distanceM, unit).toFixed(decimals)} ${unit}`;
}

/**
 * Pace for a distance and duration, in the same unit as `formatDistance`.
 * Returns null when either measurement is missing.
 */
export function formatPace(
  distanceM: number | null | undefined,
  durationSec: number | null | undefined,
  unit: DistanceUnit = "km"
): string | null {
  if (
    distanceM === null ||
    distanceM === undefined ||
    durationSec === null ||
    durationSec === undefined ||
    !Number.isFinite(distanceM) ||
    !Number.isFinite(durationSec) ||
    distanceM <= 0 ||
    durationSec <= 0
  ) {
    return null;
  }
  const distance = convertDistance(distanceM, unit);
  if (distance <= 0) {
    return null;
  }
  const totalSeconds = Math.round(durationSec / distance);
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  const suffix = unit === "mi" ? "/mi" : "/km";
  return `${minutes}:${seconds.toString().padStart(2, "0")}${suffix}`;
}
