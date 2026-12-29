import {
  createFileRoute,
  Link,
  useNavigate,
  useRouter,
} from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";
import { LiveWorkout } from "@/components/fitness/LiveWorkout";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  loadLiveWorkoutPage,
  type LivePageLoad,
} from "@/lib/fitness/live-workout-page";
import {
  liveVisitDecision,
  type LiveWorkoutView,
} from "@/lib/fitness/live-workout";

const WORKOUT_ID =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;

export const Route = createFileRoute("/dashboard/fitness/live")({
  validateSearch: (
    search: Record<string, unknown>
  ): { start?: boolean; routine?: string } => {
    const routine =
      typeof search.routine === "string" && WORKOUT_ID.test(search.routine)
        ? search.routine
        : undefined;
    const start =
      search.start === true || search.start === "true" || search.start === "1";
    return {
      ...(start ? { start: true } : {}),
      ...(routine ? { routine } : {}),
    };
  },
  // Search is the address that changes (a routine id, or a fresh start).
  // Without it the loader keeps serving the previous visit's copy.
  loaderDeps: ({ search }) => ({
    routine: search.routine ?? null,
    start: search.start === true,
  }),
  staleTime: 0,
  preloadStaleTime: 0,
  loader: {
    staleReloadMode: "blocking",
    handler: (): Promise<LivePageLoad> => loadLiveWorkoutPage(),
  },
  component: LiveWorkoutPage,
});

function LiveWorkoutPage() {
  const loaded = Route.useLoaderData();
  const search = Route.useSearch();
  const navigate = useNavigate();
  const router = useRouter();
  const [workout, setWorkout] = useState<LiveWorkoutView | null>(
    loaded.state === "ready" ? loaded.workout : null
  );
  const [offerResume, setOfferResume] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const intent = search.routine ?? (search.start ? "empty" : "");
  const handledIntent = useRef<string | null>(null);
  // The workout id from the start request, so a cached loader result of
  // "nothing running" cannot wipe it before the refetch lands.
  const pinnedId = useRef<string | null>(null);

  useEffect(() => {
    if (loaded.state !== "ready") {
      return;
    }
    const incoming = loaded.workout;
    const decision = liveVisitDecision({
      incoming,
      intent,
      pinnedId: pinnedId.current,
    });
    if (intent) {
      const token = `${intent}:${incoming?.id ?? "none"}:${decision.begin}`;
      if (handledIntent.current === token) {
        return;
      }
      handledIntent.current = token;
    }
    if (decision.offerResume && incoming) {
      setWorkout(incoming);
      setOfferResume(true);
      return;
    }
    setOfferResume(false);
    if (decision.begin) {
      void begin(search.routine);
      return;
    }
    if (decision.replace) {
      setWorkout(incoming);
    }
    if (!intent && incoming) {
      // The server has answered since the start: from now on its word counts,
      // also when nothing is running any more.
      pinnedId.current = null;
    }
  }, [loaded, intent, search.routine]);

  async function begin(routineId?: string) {
    try {
      const response = await fetch("/api/fitness/live", {
        method: "POST",
        credentials: "include",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ routineId: routineId ?? null }),
      });
      const body = (await response.json()) as {
        alreadyRunning?: boolean;
        workout?: LiveWorkoutView;
        error?: string;
      };
      if (body.workout) {
        pinnedId.current = body.workout.id;
        setWorkout(body.workout);
      }
      if (body.alreadyRunning || response.status === 409) {
        setOfferResume(true);
      }
      if (!response.ok && !body.workout) {
        setError(body.error ?? "Couldn't start a workout.");
      }
      await router.invalidate();
      await navigate({
        to: "/dashboard/fitness/live",
        search: {},
        replace: true,
      });
    } catch {
      setError("Couldn't start a workout.");
    }
  }

  if (loaded.state === "unavailable") {
    return (
      <div className="mx-auto flex w-full max-w-[820px] flex-col gap-3">
        <h1 className="font-bold text-3xl">Workout isn't available</h1>
        <p className="text-base text-muted-foreground">
          Kamille couldn't load the workout in progress. Try again in a moment.
        </p>
        {/* From lg up the shell's "‹ Fitness" link is above the title. */}
        <Link
          className="font-medium text-primary hover:underline lg:hidden"
          to="/dashboard/fitness"
        >
          Back to fitness
        </Link>
      </div>
    );
  }

  return (
    <>
      <DocumentTitle parts={["Workout"]} />
      {workout ? (
        <LiveWorkout initial={workout} key={workout.id} />
      ) : (
        <div className="mx-auto flex w-full max-w-[820px] flex-col gap-3">
          <h1 className="font-bold text-3xl">No workout in progress</h1>
          <p className="text-base text-muted-foreground">{error}</p>
          <Button
            className="sm:self-start"
            onClick={() => {
              setError(null);
              void begin();
            }}
            type="button"
          >
            Start workout
          </Button>
        </div>
      )}
      <Dialog onOpenChange={setOfferResume} open={offerResume}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>A workout is already in progress</DialogTitle>
            <DialogDescription>
              Resume it. Starting another one won't replace this one.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button
              onClick={() => {
                setOfferResume(false);
                void navigate({
                  to: "/dashboard/fitness/live",
                  search: {},
                  replace: true,
                });
              }}
              type="button"
            >
              Resume
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}
