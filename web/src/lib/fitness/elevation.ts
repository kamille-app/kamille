export type ElevationUnit = "m" | "ft";

/** Exact feet-per-meter conversion factor. */
const FEET_PER_METER = 3.280_839_895;

export function convertElevation(
  elevationGainM: number,
  unit: ElevationUnit = "m"
): number {
  if (unit === "ft") {
    return elevationGainM * FEET_PER_METER;
  }
  return elevationGainM;
}

export function formatElevation(
  elevationGainM: number | null | undefined,
  unit: ElevationUnit = "m",
  decimals = 0
): string {
  if (
    elevationGainM === null ||
    elevationGainM === undefined ||
    Number.isNaN(elevationGainM)
  ) {
    return "-";
  }
  return `${convertElevation(elevationGainM, unit).toFixed(decimals)} ${unit}`;
}
