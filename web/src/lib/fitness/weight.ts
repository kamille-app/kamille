/**
 * Weight conversion utilities for fitness preferences
 */

export type WeightUnit = "kg" | "lbs";

/**
 * Convert kilograms to pounds
 */
export function kgToLbs(kg: number | string | null): number | null {
  if (kg === null || kg === undefined) {
    return null;
  }
  const numKg = typeof kg === "string" ? Number.parseFloat(kg) : kg;
  if (Number.isNaN(numKg)) {
    return null;
  }
  return numKg * 2.204_62;
}

/**
 * Convert pounds to kilograms
 */
export function lbsToKg(lbs: number | string | null): number | null {
  if (lbs === null || lbs === undefined) {
    return null;
  }
  const numLbs = typeof lbs === "string" ? Number.parseFloat(lbs) : lbs;
  if (Number.isNaN(numLbs)) {
    return null;
  }
  return numLbs / 2.204_62;
}

/**
 * Format weight for display based on unit preference
 */
export function formatWeight(
  weightKg: number | string | null,
  unit: WeightUnit = "kg",
  decimals = 1
): string {
  if (weightKg === null || weightKg === undefined) {
    return "-";
  }

  const numKg =
    typeof weightKg === "string" ? Number.parseFloat(weightKg) : weightKg;
  if (Number.isNaN(numKg)) {
    return "-";
  }

  // Allow zero as a valid weight (e.g., bodyweight exercises)
  if (numKg === 0) {
    return unit === "lbs"
      ? `${numKg.toFixed(decimals)} lbs`
      : `${numKg.toFixed(decimals)} kg`;
  }

  if (unit === "lbs") {
    const lbs = kgToLbs(numKg);
    return lbs !== null ? `${lbs.toFixed(decimals)} lbs` : "-";
  }

  return `${numKg.toFixed(decimals)} kg`;
}

/**
 * Format volume (total weight × reps) for display. It runs into the
 * thousands, so it gets separators: "10,236.5 kg".
 */
export function formatVolume(
  volumeKg: number | string | null,
  unit: WeightUnit = "kg",
  decimals = 1
): string {
  const [amount, label] = formatWeight(volumeKg, unit, decimals).split(" ");
  if (!label) {
    return "-";
  }
  const grouped = Number(amount).toLocaleString("en-US", {
    minimumFractionDigits: decimals,
    maximumFractionDigits: decimals,
  });
  return `${grouped} ${label}`;
}
