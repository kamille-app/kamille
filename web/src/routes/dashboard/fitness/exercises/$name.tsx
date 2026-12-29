import { createFileRoute } from "@tanstack/react-router";
import { ExerciseHistory } from "@/components/fitness/ExerciseHistory";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { loadExercisePage } from "@/lib/fitness/exercise-page";
import type { ExerciseDetail } from "@/lib/fitness/exercise-records";
import { documentItemName } from "@/lib/document-title";

export const Route = createFileRoute("/dashboard/fitness/exercises/$name")({
  loader: async ({ params }): Promise<ExerciseDetail> =>
    (await loadExercisePage(params)) as ExerciseDetail,
  component: ExerciseHistoryPage,
});

function ExerciseHistoryPage() {
  const { name } = Route.useParams();
  const exercise = Route.useLoaderData();
  const exerciseName =
    exercise.name === name ? documentItemName(exercise.name) : null;
  return (
    <>
      <DocumentTitle
        parts={exerciseName ? [exerciseName, "Fitness"] : ["Fitness"]}
      />
      <ExerciseHistory exercise={exercise} />
    </>
  );
}
