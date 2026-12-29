/**
 * Unit conversion and resolution for analytics
 * Respects user preferences (metric/imperial) for display
 * All DB storage remains in SI units
 */

import { kgToLbs, formatVolume, type WeightUnit } from "@/lib/fitness/weight";

/**
 * Convert volume from kg to display unit
 */
export function convertVolume(
  volumeKg: number | string | null,
  unit: WeightUnit
): number | null {
  if (volumeKg === null || volumeKg === undefined) {
    return null;
  }
  const numKg =
    typeof volumeKg === "string" ? Number.parseFloat(volumeKg) : volumeKg;
  if (Number.isNaN(numKg)) {
    return null;
  }
  return unit === "lbs" ? kgToLbs(numKg) : numKg;
}

/**
 * Format volume for display
 */
export function formatVolumeForDisplay(
  volumeKg: number | string | null,
  unit: WeightUnit,
  decimals = 1
): string {
  return formatVolume(volumeKg, unit, decimals);
}

/**
 * Format duration from seconds to minutes
 */
export function formatDurationMinutes(
  durationSec: number | null
): number | null {
  if (durationSec === null || durationSec === undefined) {
    return null;
  }
  return durationSec / 60;
}

/**
 * Format duration for display (e.g., "45 min", "1h 30m")
 */
export function formatDurationDisplay(durationMin: number | null): string {
  if (durationMin === null || durationMin === undefined) {
    return "-";
  }
  // Round to nearest minute for display
  const totalMinutes = Math.round(durationMin);
  const hours = Math.floor(totalMinutes / 60);
  const minutes = totalMinutes % 60;

  if (hours > 0) {
    return `${hours}h ${minutes}m`;
  }
  return `${minutes} min`;
}
