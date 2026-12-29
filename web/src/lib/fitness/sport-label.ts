const SPORT_LABELS: Record<string, string> = {
  run: "Run",
  ride: "Ride",
  walk: "Walk",
  hike: "Hike",
  swim: "Swim",
  strength: "Lift",
  workout: "Lift",
  weighttraining: "Lift",
};

/** Short display name for an activity's sport, such as "Run" or "Lift". */
export function sportLabel(sport: string): string {
  const key = sport.trim().toLowerCase();
  if (SPORT_LABELS[key]) {
    return SPORT_LABELS[key];
  }
  if (!key) {
    return "Activity";
  }
  return key.charAt(0).toUpperCase() + key.slice(1);
}
