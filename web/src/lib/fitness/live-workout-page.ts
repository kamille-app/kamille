import { redirect } from "@tanstack/react-router";
import { loadLiveWorkoutData } from "@/lib/fitness/page-data";
import type { LiveWorkoutView } from "@/lib/fitness/live-workout";
export type LivePageLoad =
  | { state: "ready"; workout: LiveWorkoutView | null }
  | { state: "unavailable" };

export async function loadLiveWorkoutPage(): Promise<LivePageLoad> {
  const result = await loadLiveWorkoutData();
  if (result.status === 401) {
    throw redirect({
      to: "/",
      search: { redirect: "/dashboard/fitness/live" },
    });
  }
  if (result.status === 404) {
    const { noLiveWorkout } = await import("./live-workout-response");
    if (result.kind !== "json" || !noLiveWorkout.allows(result.body)) {
      return { state: "unavailable" };
    }
    return { state: "ready", workout: null };
  }
  if (result.status !== 200 || result.kind !== "json") {
    return { state: "unavailable" };
  }
  const { readLiveWorkoutResponse } = await import("./live-workout-response");
  const workout = readLiveWorkoutResponse(result.body);
  return workout ? { state: "ready", workout } : { state: "unavailable" };
}
