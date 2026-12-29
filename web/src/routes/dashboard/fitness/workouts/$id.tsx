import { createFileRoute, useRouter } from "@tanstack/react-router";
import { ElevationProfile } from "@/components/fitness/ElevationProfile";
import { RouteMap } from "@/components/fitness/RouteMap";
import { Badge } from "@/components/ui/badge";
import { formatAppDateTime } from "@/lib/datetime";
import { Button } from "@/components/ui/button";
import { Link } from "@tanstack/react-router";
import { ArrowLeft, RefreshCw } from "lucide-react";
import type { ElevationProfileSeries } from "@/lib/geo/elevation-profile";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { Fragment } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { WhoopDayBadge } from "@/components/health/WhoopDayBadge";
import { formatDistance, type DistanceUnit } from "@/lib/fitness/distance";
import { formatLoggedSetDistance } from "@/lib/fitness/display-units";
import { formatElevation } from "@/lib/fitness/elevation";
import { useFitnessPreferences } from "@/lib/fitness/use-fitness-preferences";
import { loadWorkoutPage } from "@/lib/fitness/workout-page";
import { formatWeight, formatVolume } from "@/lib/fitness/weight";
import { readBrowserTimeZone } from "@/lib/training-week/assemble";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { documentItemName } from "@/lib/document-title";
import { toast } from "sonner";
import { SaveAsRoutineButton } from "@/components/fitness/SaveAsRoutineButton";
import { UnsentSets } from "@/components/fitness/UnsentSets";
import { WorkoutActions } from "@/components/fitness/WorkoutActions";
import {
  HevyExportLine,
  type HevyExportState,
} from "@/components/fitness/HevyExportLine";
import { displayedSetNumber } from "@/lib/fitness/set-kind";
import { cn } from "@/lib/utils";

type WorkoutSet = {
  exerciseId: string | null;
  exerciseName: string;
  setType: string | null;
  trackingType?: string | null;
  reps: number | null;
  weightKg: number | string | null;
  durationSec: number | null;
  distanceM: number | null;
  notes: string | null;
  orderIndex: number;
};

type Activity = {
  id: string;
  source?: string | null;
  title: string | null;
  notes: string | null;
  providerSlug: string | null;
  sport: string;
  startTime: string | null;
  endTime: string | null;
  durationSec: number | null;
  distanceM: number | null;
  elevationGainM: number | null;
  caloriesKcal: number | null;
  avgHr: number | null;
  maxHr: number | null;
  visibility: string;
  routePolyline: string | null;
  /** Preferred map polyline (detail when available, else summary). */
  routeMapPolyline: string | null;
  /** Real altitude stream when available; null when only elevationGain exists. */
  elevationProfile: ElevationProfileSeries | null;
  createdAt: string;
};

type LoaderData = {
  activity: Activity;
  sets: WorkoutSet[];
  setsCount: number;
  volumeKg: number;
  whoop?: {
    recoveryScore: number | null;
    strain: number | null;
  } | null;
  strava?: {
    photos?: Array<{
      id: string;
      url: string;
      width: number | null;
      height: number | null;
      isPrimary: boolean;
      orderIndex: number;
    }>;
    comments?: Array<{
      id: string;
      text: string;
      authorId: string | null;
      authorName: string | null;
      createdAt: string | null;
    }>;
    kudos?: Array<{
      id: string;
      athleteId: string | null;
      athleteName: string | null;
    }>;
    providerActivityId?: string;
  } | null;
  hevy?: HevyExportState | null;
};

export const Route = createFileRoute("/dashboard/fitness/workouts/$id")({
  loader: async ({ params }): Promise<LoaderData> =>
    (await loadWorkoutPage(params)) as LoaderData,
  component: WorkoutDetailPage,
});

function WorkoutDetailPage() {
  const { id } = Route.useParams();
  const { activity, sets, setsCount, volumeKg, strava, hevy } =
    Route.useLoaderData();
  const workoutTitle =
    activity.id === id ? documentItemName(activity.title) : null;
  const queryClient = useQueryClient();
  const router = useRouter();
  const timeZone = readBrowserTimeZone();
  const whoopQuery = useQuery({
    queryKey: ["workout-whoop", activity.id, timeZone],
    enabled: typeof window !== "undefined",
    queryFn: async () => {
      const response = await fetch(
        `/api/fitness/workouts/${activity.id}?tz=${encodeURIComponent(timeZone)}`,
        { credentials: "include" }
      );
      if (!response.ok) {
        return null;
      }
      const body = (await response.json()) as {
        whoop?: {
          recoveryScore: number | null;
          strain: number | null;
        } | null;
      };
      return body.whoop ?? null;
    },
    // This asks for the whole workout again, for one badge. A Whoop sync or
    // disconnect in this tab refreshes it (`refreshBodyWeight`). It does not
    // start from the loader's answer: that may have been read on hovering a
    // link, before such a change. No badge is never kept: the request failed,
    // or Whoop's numbers for that day are still on their way.
    staleTime: (query) => (query.state.data ? 5 * 60_000 : 0),
  });

  // Refresh mutation
  const refreshMutation = useMutation({
    mutationFn: async () => {
      const response = await fetch(
        `/api/fitness/workouts/${activity.id}/refresh`,
        {
          method: "POST",
          credentials: "include",
        }
      );
      if (!response.ok) {
        const error = await response.json();
        throw new Error(error.error || "Failed to refresh activity");
      }
      return response.json() as Promise<{
        photosImported?: number;
        photosFailed?: number;
      }>;
    },
    onSuccess: async (data) => {
      // Invalidate queries
      queryClient.invalidateQueries({ queryKey: ["workout", activity.id] });
      queryClient.invalidateQueries({
        queryKey: ["workout-whoop", activity.id],
      });
      queryClient.invalidateQueries({ queryKey: ["fitness", "summary"] });
      // Reload the route data
      await router.invalidate();
      const failed = data.photosFailed ?? 0;
      if (failed > 0) {
        const saved = data.photosImported ?? 0;
        toast.error("Photo import incomplete", {
          description: `Saved ${saved} of ${saved + failed} photos.`,
        });
        return;
      }
      toast.success("Activity refreshed", {
        description: "Activity data has been updated from Strava.",
      });
    },
    onError: (error) => {
      toast.error("Refresh failed", {
        description:
          error instanceof Error ? error.message : "Failed to refresh activity",
      });
    },
  });

  // Group sets by exercise name
  const groupedSets = sets.reduce(
    (acc: Record<string, WorkoutSet[]>, set: WorkoutSet) => {
      const exerciseName = set.exerciseName || "Unknown Exercise";
      if (!acc[exerciseName]) {
        acc[exerciseName] = [];
      }
      acc[exerciseName].push(set);
      return acc;
    },
    {} as Record<string, WorkoutSet[]>
  );
  const groupedEntries = Object.entries(groupedSets) as [
    string,
    WorkoutSet[],
  ][];
  const showSetDistance = sets.some((set) => set.distanceM != null);
  const setColumnCount = showSetDistance ? 6 : 5;
  // A phone has no room for a column of dashes.
  const durationClass = sets.some((set) => set.durationSec)
    ? undefined
    : "max-sm:hidden";
  const notesClass = sets.some((set) => set.notes)
    ? undefined
    : "max-sm:hidden";

  const formatDuration = (durationSec: number | null) => {
    if (!durationSec) {
      return "-";
    }
    const hours = Math.floor(durationSec / 3600);
    const minutes = Math.floor((durationSec % 3600) / 60);
    const seconds = durationSec % 60;
    if (hours > 0) {
      return `${hours}h ${minutes}m`;
    }
    if (minutes > 0) {
      return `${minutes}m ${seconds}s`;
    }
    return `${seconds}s`;
  };

  const { data: preferences } = useFitnessPreferences();
  const weightUnit = preferences?.fitnessWeightUnit || "kg";
  const distanceUnit = preferences?.fitnessDistanceUnit || "km";
  const elevationUnit = preferences?.fitnessElevationUnit || "m";

  const formatSetDuration = (durationSec: number | null) => {
    if (!durationSec) {
      return "-";
    }
    const minutes = Math.floor(durationSec / 60);
    const seconds = durationSec % 60;
    if (minutes > 0) {
      return `${minutes}m ${seconds}s`;
    }
    return `${seconds}s`;
  };

  return (
    <div className="flex min-w-0 flex-1 flex-col gap-6">
      <DocumentTitle
        parts={workoutTitle ? [workoutTitle, "Fitness"] : ["Fitness"]}
      />
      {/* Header */}
      <div className="grid grid-cols-[auto_minmax(0,1fr)] items-start gap-3 sm:flex sm:items-center">
        <Link
          aria-label="Back to fitness"
          className="flex size-10 shrink-0 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-muted hover:text-foreground lg:hidden"
          to="/dashboard/fitness"
        >
          <ArrowLeft className="h-5 w-5" />
        </Link>
        <div className="min-w-0 flex-1">
          <h1 className="break-words font-bold text-2xl">
            {activity.title ||
              (activity.sport === "strength" ? "Workout" : "Activity")}
          </h1>
          <div className="mt-2 flex flex-wrap items-center gap-3 text-muted-foreground text-sm">
            {activity.providerSlug && (
              <Badge variant="secondary">{activity.providerSlug}</Badge>
            )}
            {activity.startTime && (
              <span>{formatAppDateTime(activity.startTime)}</span>
            )}
            {whoopQuery.data ? (
              <WhoopDayBadge
                recoveryScore={whoopQuery.data.recoveryScore}
                strain={whoopQuery.data.strain}
              />
            ) : null}
            <HevyExportLine activityId={activity.id} hevy={hevy ?? null} />
          </div>
        </div>
        <div className="col-start-2 flex flex-wrap gap-2 sm:w-auto">
          <WorkoutActions
            activityId={activity.id}
            editable={activity.source === "manual" && !activity.providerSlug}
            hevyCopy={hevy?.hevyCopy === true}
          />
          <SaveAsRoutineButton
            activityId={activity.id}
            key={activity.id}
            sport={activity.sport}
          />
          {activity.providerSlug === "strava" ? (
            <Button
              className="col-start-2 w-full sm:w-auto"
              disabled={refreshMutation.isPending}
              onClick={() => refreshMutation.mutate()}
              size="sm"
              variant="outline"
            >
              <RefreshCw
                className={`mr-2 h-4 w-4 ${refreshMutation.isPending ? "animate-spin" : ""}`}
              />
              Refresh
            </Button>
          ) : null}
        </div>
      </div>

      <UnsentSets activityId={activity.id} sets={sets} />

      {/* Metric chips */}
      <div className="flex flex-wrap gap-3">
        <div className="rounded-lg border bg-card px-4 py-2">
          <div className="text-muted-foreground text-sm">Duration</div>
          <div className="font-semibold text-lg">
            {formatDuration(activity.durationSec)}
          </div>
        </div>
        {/* Show strength-specific metrics for strength workouts */}
        {activity.sport === "strength" ? (
          <>
            <div className="rounded-lg border bg-card px-4 py-2">
              <div className="text-muted-foreground text-sm">Volume</div>
              <div className="font-semibold text-lg">
                {formatVolume(volumeKg, weightUnit)}
              </div>
            </div>
            <div className="rounded-lg border bg-card px-4 py-2">
              <div className="text-muted-foreground text-sm">Sets</div>
              <div className="font-semibold text-lg">{setsCount}</div>
            </div>
          </>
        ) : (
          <>
            {/* Show cardio-specific metrics for other activities */}
            {activity.distanceM !== null && (
              <div className="rounded-lg border bg-card px-4 py-2">
                <div className="text-muted-foreground text-sm">Distance</div>
                <div className="font-semibold text-lg">
                  {formatDistance(activity.distanceM, distanceUnit, 2)}
                </div>
              </div>
            )}
            {activity.elevationGainM !== null && (
              <div className="rounded-lg border bg-card px-4 py-2">
                <div className="text-muted-foreground text-sm">Elevation</div>
                <div className="font-semibold text-lg">
                  {formatElevation(activity.elevationGainM, elevationUnit)}
                </div>
              </div>
            )}
            {activity.avgHr !== null && (
              <div className="rounded-lg border bg-card px-4 py-2">
                <div className="text-muted-foreground text-sm">Avg HR</div>
                <div className="font-semibold text-lg">
                  {activity.avgHr} bpm
                </div>
              </div>
            )}
            {activity.maxHr !== null && (
              <div className="rounded-lg border bg-card px-4 py-2">
                <div className="text-muted-foreground text-sm">Max HR</div>
                <div className="font-semibold text-lg">
                  {activity.maxHr} bpm
                </div>
              </div>
            )}
          </>
        )}
        {activity.caloriesKcal && (
          <div className="rounded-lg border bg-card px-4 py-2">
            <div className="text-muted-foreground text-sm">Calories</div>
            <div className="font-semibold text-lg">
              {activity.caloriesKcal} kcal
            </div>
          </div>
        )}
      </div>

      {strava?.photos && strava.photos.length > 0 && (
        <div className="rounded-lg border bg-card p-4">
          <h2 className="mb-4 font-semibold text-sm">Photos</h2>
          <div className="grid grid-cols-2 gap-4 md:grid-cols-3 lg:grid-cols-4">
            {strava.photos.map((photo: (typeof strava.photos)[number]) => (
              <div
                className="relative aspect-square overflow-hidden rounded-lg bg-muted"
                key={photo.id}
              >
                <img
                  alt={activity.title || "Activity"}
                  className="h-full w-full object-cover"
                  height={photo.height ?? 600}
                  referrerPolicy="no-referrer"
                  src={photo.url}
                  width={photo.width ?? 600}
                />
              </div>
            ))}
          </div>
        </div>
      )}

      {/* Notes */}
      {activity.notes && (
        <div className="rounded-lg border bg-card p-4">
          <h2 className="mb-2 font-semibold text-sm">Notes</h2>
          <p className="whitespace-pre-wrap text-muted-foreground text-sm">
            {activity.notes}
          </p>
        </div>
      )}

      {/* Sets table - only show for strength workouts */}
      {activity.sport === "strength" && (
        <div className="min-w-0">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Set #</TableHead>
                <TableHead>Reps</TableHead>
                <TableHead>
                  Weight ({weightUnit === "lbs" ? "lbs" : "kg"})
                </TableHead>
                <TableHead className={durationClass}>Duration</TableHead>
                {showSetDistance ? <TableHead>Distance</TableHead> : null}
                <TableHead className={notesClass}>Notes</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {sets.length === 0 ? (
                <TableRow>
                  <TableCell
                    className="text-center text-muted-foreground"
                    colSpan={setColumnCount}
                  >
                    No sets recorded
                  </TableCell>
                </TableRow>
              ) : (
                groupedEntries.map(([exerciseName, exerciseSets]) => (
                  <Fragment key={exerciseName}>
                    {/* Exercise header row */}
                    <TableRow className="bg-muted/50">
                      <TableCell
                        className="sticky top-0 bg-muted font-semibold max-sm:whitespace-normal"
                        colSpan={setColumnCount}
                      >
                        {exerciseSets.some((set) => set.exerciseName) ? (
                          <Link
                            className="inline-flex min-h-11 items-center hover:underline"
                            params={{ name: exerciseName }}
                            to="/dashboard/fitness/exercises/$name"
                          >
                            {exerciseName}
                          </Link>
                        ) : (
                          exerciseName
                        )}
                      </TableCell>
                    </TableRow>
                    {/* Sets for this exercise */}
                    {exerciseSets.map((set, idx) => (
                      <TableRow key={set.orderIndex}>
                        <TableCell>
                          {displayedSetNumber(exerciseSets, idx) === "W"
                            ? "W · Warm-up"
                            : displayedSetNumber(exerciseSets, idx)}
                        </TableCell>
                        <TableCell>{set.reps ?? "-"}</TableCell>
                        <TableCell>
                          {formatWeight(set.weightKg, weightUnit)}
                        </TableCell>
                        <TableCell className={durationClass}>
                          {formatSetDuration(set.durationSec)}
                        </TableCell>
                        {showSetDistance ? (
                          <TableCell>
                            {formatLoggedSetDistance(
                              set.distanceM ?? null,
                              set.trackingType,
                              distanceUnit as DistanceUnit
                            )}
                          </TableCell>
                        ) : null}
                        <TableCell
                          className={cn(
                            "text-muted-foreground text-sm",
                            notesClass
                          )}
                        >
                          {set.notes || "-"}
                        </TableCell>
                      </TableRow>
                    ))}
                  </Fragment>
                ))
              )}
            </TableBody>
          </Table>
        </div>
      )}

      {/* Strava-specific sections */}
      {strava && (
        <>
          {(activity.routeMapPolyline || activity.routePolyline) && (
            <div
              // A new workout starts with fresh map and chart error boundaries.
              key={activity.id}
              className="rounded-lg border bg-card p-4"
            >
              <h2 className="mb-4 font-semibold text-sm">Route</h2>
              <div className="flex w-full flex-col gap-4">
                <RouteMap
                  polyline={
                    activity.routeMapPolyline || activity.routePolyline || ""
                  }
                />
                <ElevationProfile series={activity.elevationProfile} />
              </div>
            </div>
          )}

          {/* Kudos */}
          {strava.kudos && strava.kudos.length > 0 && (
            <div className="rounded-lg border bg-card p-4">
              <h2 className="mb-4 font-semibold text-sm">
                Kudos ({strava.kudos.length})
              </h2>
              <div className="flex flex-wrap gap-2">
                {strava.kudos.map((kudo: (typeof strava.kudos)[number]) => (
                  <Badge key={kudo.id} variant="secondary">
                    {kudo.athleteName || "Anonymous"}
                  </Badge>
                ))}
              </div>
            </div>
          )}

          {/* Comments */}
          {strava.comments && strava.comments.length > 0 && (
            <div className="rounded-lg border bg-card p-4">
              <h2 className="mb-4 font-semibold text-sm">
                Comments ({strava.comments.length})
              </h2>
              <div className="space-y-4">
                {strava.comments.map(
                  (comment: (typeof strava.comments)[number]) => (
                    <div
                      className="border-b pb-4 last:border-0"
                      key={comment.id}
                    >
                      <div className="mb-2 flex items-center gap-2">
                        <span className="font-medium text-sm">
                          {comment.authorName || "Anonymous"}
                        </span>
                        {comment.createdAt && (
                          <span className="text-muted-foreground text-xs">
                            {formatAppDateTime(comment.createdAt)}
                          </span>
                        )}
                      </div>
                      <p className="whitespace-pre-wrap text-sm">
                        {comment.text}
                      </p>
                    </div>
                  )
                )}
              </div>
            </div>
          )}
        </>
      )}
    </div>
  );
}
