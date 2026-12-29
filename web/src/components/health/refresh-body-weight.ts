import type { QueryClient } from "@tanstack/react-query";

/**
 * Everything on screen that reads logged weight: the measurements list, the
 * food day's weigh-in, Strategy's trend weight and expenditure, and the
 * onboarding prefill. Also a workout's Whoop badge, which comes and goes with
 * the same sync and disconnect. Call it after a measurement is saved or deleted, and
 * after a Whoop sync or disconnect, which add or remove Whoop's weight.
 */
export const BODY_WEIGHT_QUERY_KEYS = [
  ["fitness-progress"],
  ["nutrition-day"],
  ["nutrition-strategy"],
  ["nutrition-profile"],
  ["workout-whoop"],
] as const;

export async function refreshBodyWeight(
  queryClient: QueryClient
): Promise<void> {
  await Promise.all(
    BODY_WEIGHT_QUERY_KEYS.map((queryKey) =>
      queryClient.invalidateQueries({ queryKey: [...queryKey] })
    )
  );
}
