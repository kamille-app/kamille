import { createFileRoute, Link, redirect } from "@tanstack/react-router";
import {
  LogWorkoutForm,
  type WorkoutPayload,
} from "@/components/fitness/LogWorkoutForm";
import { loadWorkoutData } from "@/lib/fitness/page-data";

type EditLoad =
  { state: "ready"; workout: WorkoutPayload } | { state: "unavailable" };

export const Route = createFileRoute("/dashboard/fitness/log/$id")({
  // Starts with the sets that a live workout on this device never sent.
  validateSearch: (search: Record<string, unknown>): { unsent?: true } =>
    search.unsent === true || search.unsent === "true" ? { unsent: true } : {},
  // Same as a routine edit: hover preload must not leave the form on the
  // version from before the last save.
  staleTime: 0,
  preloadStaleTime: 0,
  loader: {
    staleReloadMode: "blocking",
    handler: async ({ params }): Promise<EditLoad> => {
      const result = await loadWorkoutData(params.id);
      if (result.status === 401) {
        throw redirect({
          to: "/",
          search: { redirect: `/dashboard/fitness/log/${params.id}` },
        });
      }
      if (result.status !== 200 || result.kind !== "json") {
        return { state: "unavailable" };
      }
      return { state: "ready", workout: result.body as WorkoutPayload };
    },
  },
  component: EditWorkoutPage,
});

function EditWorkoutPage() {
  const { id } = Route.useParams();
  const { unsent } = Route.useSearch();
  const loaded = Route.useLoaderData();
  if (loaded.state === "unavailable") {
    return (
      <div className="mx-auto flex w-full max-w-[820px] flex-col gap-3">
        <h1 className="font-bold text-3xl">This workout isn't available</h1>
        <p className="text-base text-muted-foreground">
          It may have been deleted, or it isn't one of yours.
        </p>
        <Link
          className="font-medium text-primary hover:underline"
          search={{ tab: "activities" }}
          to="/dashboard/fitness"
        >
          Back to fitness
        </Link>
      </div>
    );
  }
  return (
    <LogWorkoutForm
      addUnsent={unsent}
      initial={loaded.workout}
      key={id}
      workoutId={id}
    />
  );
}
