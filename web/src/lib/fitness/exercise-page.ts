import { notFound, redirect } from "@tanstack/react-router";
import { loadExerciseData } from "@/lib/fitness/page-data";

export async function loadExercisePage(params: { name: string }) {
  if (!params.name) {
    throw notFound();
  }

  const result = await loadExerciseData(params.name);

  if (result.status === 404) {
    throw notFound();
  }
  if (result.status === 401) {
    throw redirect({
      to: "/",
      search: {
        redirect: `/dashboard/fitness/exercises/${encodeURIComponent(params.name)}`,
      },
    });
  }
  if (result.status !== 200 || result.kind !== "json") {
    throw new Error(`Failed to fetch exercise: ${result.status}`);
  }
  return result.body;
}
