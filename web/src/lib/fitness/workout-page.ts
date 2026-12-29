import { notFound, redirect } from "@tanstack/react-router";
import { loadWorkoutData } from "@/lib/fitness/page-data";

export async function loadWorkoutPage(params: { id: string }) {
  const result = await loadWorkoutData(params.id);
  if (result.status === 404) {
    throw notFound();
  }
  if (result.status === 403) {
    throw redirect({
      to: "/dashboard/fitness",
      search: {},
    });
  }
  if (result.status === 401) {
    throw redirect({
      to: "/",
      search: {
        redirect: `/dashboard/fitness/workouts/${params.id}`,
      },
    });
  }
  if (result.status !== 200 || result.kind !== "json") {
    throw new Error(`Failed to fetch workout: ${result.status}`);
  }
  return result.body;
}
