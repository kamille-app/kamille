import { METERS_PER_MILE, type DistanceUnit } from "@/lib/fitness/distance";
import { kgToLbs, lbsToKg, type WeightUnit } from "@/lib/fitness/weight";
import { readTypedNumber } from "@/lib/typed-number";

const METERS_PER_KILOMETER = 1000;
const METERS_PER_YARD = 0.9144;

/**
 * Kilograms stored for a weight the person typed. Two decimal places match
 * activity_sets.weight_kg. Null when the field is empty or not a number.
 */
export function kgStringForEnteredWeight(
  display: string,
  unit: WeightUnit
): string | null {
  const trimmed = display.trim();
  if (!trimmed) {
    return null;
  }
  const value = readTypedNumber(trimmed);
  if (value == null) {
    return null;
  }
  const kg = unit === "lbs" ? lbsToKg(value) : value;
  if (kg == null || !Number.isFinite(kg)) {
    return null;
  }
  return kg.toFixed(2);
}

/**
 * The number to show for a stored kilogram value. Picks the shortest decimal
 * that converts back to the same stored kilograms, so 22.5 lbs stays 22.5.
 */
export function displayWeightFromKg(
  weightKg: string | number,
  unit: WeightUnit
): string {
  const stored = Number(weightKg).toFixed(2);
  const kg = Number(stored);
  if (!Number.isFinite(kg)) {
    return "";
  }
  if (unit === "kg") {
    return trimZeros(stored);
  }
  const lbs = kgToLbs(kg);
  if (lbs == null) {
    return "";
  }
  for (const decimals of [1, 2, 3, 4]) {
    const shown = lbs.toFixed(decimals);
    const back = lbsToKg(Number(shown));
    if (back != null && back.toFixed(2) === stored) {
      return trimZeros(shown);
    }
  }
  return trimZeros(lbs.toFixed(2));
}

/**
 * When the field still shows the value we displayed for the stored kilograms,
 * return those kilograms. A typed change converts from the account's unit.
 */
export function canonicalWeightKg(input: {
  display: string;
  originalDisplay: string | null;
  originalKg: string | null;
  unit: WeightUnit;
}): string | null {
  const trimmed = input.display.trim();
  if (!trimmed) {
    return null;
  }
  if (
    input.originalKg != null &&
    input.originalDisplay != null &&
    trimmed === input.originalDisplay
  ) {
    return Number(input.originalKg).toFixed(2);
  }
  return kgStringForEnteredWeight(trimmed, input.unit);
}

export function metersForEnteredDistance(
  display: string,
  unit: DistanceUnit
): number | null {
  const trimmed = display.trim();
  if (!trimmed) {
    return null;
  }
  const value = readTypedNumber(trimmed);
  if (value == null) {
    return null;
  }
  const meters =
    unit === "mi" ? value * METERS_PER_MILE : value * METERS_PER_KILOMETER;
  return Math.round(meters);
}

export function displayDistanceFromMeters(
  meters: number,
  unit: DistanceUnit
): string {
  if (!Number.isFinite(meters)) {
    return "";
  }
  const value =
    unit === "mi" ? meters / METERS_PER_MILE : meters / METERS_PER_KILOMETER;
  for (const decimals of [2, 3, 4]) {
    const shown = value.toFixed(decimals);
    const back = metersForEnteredDistance(shown, unit);
    if (back === meters) {
      return trimZeros(shown);
    }
  }
  return trimZeros(value.toFixed(2));
}

export function canonicalDistanceM(input: {
  display: string;
  originalDisplay: string | null;
  originalMeters: number | null;
  unit: DistanceUnit;
}): number | null {
  const trimmed = input.display.trim();
  if (!trimmed) {
    return null;
  }
  if (
    input.originalMeters != null &&
    input.originalDisplay != null &&
    trimmed === input.originalDisplay
  ) {
    return input.originalMeters;
  }
  return metersForEnteredDistance(trimmed, input.unit);
}

/**
 * A farmer's-carry distance. Kilometre accounts type metres and mile accounts
 * type yards. Storage stays metres.
 */
export function metersForCarryDistance(
  display: string,
  unit: DistanceUnit
): number | null {
  const trimmed = display.trim();
  if (!trimmed) {
    return null;
  }
  const value = readTypedNumber(trimmed);
  if (value == null) {
    return null;
  }
  const meters = unit === "mi" ? value * METERS_PER_YARD : value;
  return Math.round(meters);
}

export function displayCarryDistance(
  meters: number,
  unit: DistanceUnit
): string {
  if (!Number.isFinite(meters)) {
    return "";
  }
  const value = unit === "mi" ? meters / METERS_PER_YARD : meters;
  for (const decimals of [0, 1, 2]) {
    const shown = value.toFixed(decimals);
    const back = metersForCarryDistance(shown, unit);
    if (back === Math.round(meters)) {
      return trimZeros(shown);
    }
  }
  return trimZeros(value.toFixed(1));
}

export function canonicalCarryDistanceM(input: {
  display: string;
  originalDisplay: string | null;
  originalMeters: number | null;
  unit: DistanceUnit;
}): number | null {
  const trimmed = input.display.trim();
  if (!trimmed) {
    return null;
  }
  if (
    input.originalMeters != null &&
    input.originalDisplay != null &&
    trimmed === input.originalDisplay
  ) {
    return input.originalMeters;
  }
  return metersForCarryDistance(trimmed, input.unit);
}

export function formatLoggedSetDistance(
  meters: number | null,
  trackingType: string | null | undefined,
  unit: DistanceUnit
): string {
  if (meters == null) {
    return "-";
  }
  if (trackingType === "short_distance_weight") {
    const shown = displayCarryDistance(meters, unit);
    return unit === "mi" ? `${shown} yd` : `${shown} m`;
  }
  const long =
    unit === "mi" ? meters / METERS_PER_MILE : meters / METERS_PER_KILOMETER;
  return `${trimZeros(long.toFixed(2))} ${unit}`;
}

function trimZeros(value: string): string {
  if (!value.includes(".")) {
    return value;
  }
  return value.replace(/\.?0+$/, "");
}
