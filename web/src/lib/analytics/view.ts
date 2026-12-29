/**
 * Which workouts the Analytics page summarises.
 *
 * - `strength`: lifting sessions from Hevy plus strength sessions logged by
 *   hand in Kamille.
 * - `cardio`: Strava activities plus non-strength sessions logged by hand.
 *
 * Manual activities have a NULL `provider_slug`. Before these views existed
 * Analytics filtered on `provider_slug = 'hevy'` or `'strava'` only, so a user
 * who logged workouts by hand saw zeros and no charts.
 */
export const ANALYTICS_VIEWS = ["strength", "cardio"] as const;
export type AnalyticsView = (typeof ANALYTICS_VIEWS)[number];

/** Older links and clients still send the provider name. */
const LEGACY_VIEWS: Record<string, AnalyticsView> = {
  hevy: "strength",
  strava: "cardio",
};

export function normalizeAnalyticsView(
  value: string | null | undefined
): AnalyticsView {
  if (value === "strength" || value === "cardio") {
    return value;
  }
  if (value && Object.hasOwn(LEGACY_VIEWS, value)) {
    return LEGACY_VIEWS[value];
  }
  return "strength";
}
