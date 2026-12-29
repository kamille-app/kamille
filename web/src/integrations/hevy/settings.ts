/** Missing or any value other than false means finished workouts are sent. */
export function sendWorkoutsEnabled(settings: unknown): boolean {
  if (!settings || typeof settings !== "object" || Array.isArray(settings)) {
    return true;
  }
  return (settings as { sendWorkouts?: unknown }).sendWorkouts !== false;
}

export const HEVY_EXPORT_SPORTS = [
  "strength",
  "run",
  "ride",
  "walk",
  "hike",
] as const;

export type HevyExportSport = (typeof HEVY_EXPORT_SPORTS)[number];

export function isHevyExportSport(sport: string): sport is HevyExportSport {
  return (HEVY_EXPORT_SPORTS as readonly string[]).includes(sport);
}
