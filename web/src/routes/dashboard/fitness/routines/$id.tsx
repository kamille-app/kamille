import {
  createFileRoute,
  Link,
  notFound,
  redirect,
} from "@tanstack/react-router";
import {
  EditRoutineForm,
  type RoutinePayload,
} from "@/components/fitness/RoutineForm";
import { loadRoutineData } from "@/lib/fitness/page-data";

type RoutineLoad =
  { state: "ready"; routine: RoutinePayload } | { state: "unavailable" };

export const Route = createFileRoute("/dashboard/fitness/routines/$id")({
  // A link preloads on hover, and the router will show that cached load
  // while it refreshes. Wait for the refresh so the form never starts from
  // a version older than the last save, including after delete.
  staleTime: 0,
  preloadStaleTime: 0,
  loader: {
    staleReloadMode: "blocking",
    handler: async ({ params }): Promise<RoutineLoad> => {
      const result = await loadRoutineData(params.id);
      if (result.status === 401) {
        throw redirect({
          to: "/",
          search: { redirect: `/dashboard/fitness/routines/${params.id}` },
        });
      }
      if (result.status === 404) {
        throw notFound();
      }
      if (result.status !== 200 || result.kind !== "json") {
        return { state: "unavailable" };
      }
      return { state: "ready", routine: result.body as RoutinePayload };
    },
  },
  component: EditRoutinePage,
});

function EditRoutinePage() {
  const { id } = Route.useParams();
  const loaded = Route.useLoaderData();
  if (loaded.state === "unavailable") {
    return (
      <div className="mx-auto flex w-full max-w-[820px] flex-col gap-3">
        <h1 className="font-bold text-3xl">This routine isn't available</h1>
        <p className="text-base text-muted-foreground">
          Something went wrong loading it. Try again in a moment.
        </p>
        <Link
          className="font-medium text-primary hover:underline"
          search={{ tab: "routines" }}
          to="/dashboard/fitness"
        >
          Back to fitness
        </Link>
      </div>
    );
  }
  return <EditRoutineForm id={id} routine={loaded.routine} />;
}
